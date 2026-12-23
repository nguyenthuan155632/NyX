//! GPU rendering. The public items below are the contract `main.rs` relies on;
//! keep their signatures.
//!
//! The framebuffer always holds premultiplied color and every pipeline blends
//! with `PREMULTIPLIED_ALPHA_BLENDING`, so coverage accumulates correctly in
//! the alpha channel that the compositor reads. Text uses its own small glyph
//! pipeline rather than glyphon's renderer: glyphon's pipeline blends alpha
//! with `SrcAlpha`, which stores coverage² and lets the desktop show through
//! glyph edges. Layout and rasterization still come from cosmic-text/swash.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use glyphon::cosmic_text::{FeatureTag, FontFeatures};
use glyphon::fontdb::Query;
use glyphon::{
    Attrs, Buffer, CacheKey, Color, Family, FontSystem, Metrics, Shaping, Stretch, Style,
    SwashCache, SwashContent, Weight, Wrap,
};
use nyx_images::{Draw as ImageDraw, Frame as ImageFrame, Layer as ImageLayer, PLACEHOLDER};
use nyx_vt::{CursorShape, Damage, Flags, Point, Row, Terminal, UnderlineStyle};
use winit::event_loop::OwnedDisplayHandle;
use winit::window::Window;

use crate::config::{Rgb, Theme};
use crate::emoji::{self, Presentation};
use crate::scene::{Font, FrameStats, Label, Measure, PaneView, Prim, Quad, Rgba, Scene, Watermark};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;

/// Instance sizes in bytes: four vec4 for a quad, three for a glyph.
const QUAD_BYTES: usize = 64;
const GLYPH_BYTES: usize = 48;

const QUAD_SHADER: &str = r#"
struct Screen { size: vec2<f32>, pad: vec2<f32> }
@group(0) @binding(0) var<uniform> screen: Screen;

struct In {
    @builtin(vertex_index) vi: u32,
    @location(0) rect: vec4<f32>,
    @location(1) fill: vec4<f32>,
    @location(2) border: vec4<f32>,
    @location(3) shape: vec4<f32>,
}
struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) p: vec2<f32>,
    @location(1) @interpolate(flat) half: vec2<f32>,
    @location(2) @interpolate(flat) fill: vec4<f32>,
    @location(3) @interpolate(flat) border: vec4<f32>,
    @location(4) @interpolate(flat) shape: vec2<f32>,
    @location(5) @interpolate(flat) kind: f32,
}

@vertex fn vs(v: In) -> Out {
    let corner = vec2<f32>(f32(v.vi & 1u), f32(v.vi >> 1u));
    // One pixel of margin for the anti-aliased edge.
    let p = v.rect.xy - 1.0 + corner * (v.rect.zw + 2.0);
    let half = v.rect.zw * 0.5;
    var o: Out;
    o.pos = vec4<f32>(p.x / screen.size.x * 2.0 - 1.0, 1.0 - p.y / screen.size.y * 2.0, 0.0, 1.0);
    o.p = p - v.rect.xy - half;
    o.half = half;
    o.fill = v.fill;
    o.border = v.border;
    o.shape = vec2<f32>(min(v.shape.x, min(half.x, half.y)), v.shape.y);
    o.kind = v.shape.z;
    return o;
}

fn rounded_box(p: vec2<f32>, half: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - half + r;
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

// Signed distance to the triangle a, b, c.
fn triangle(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>, c: vec2<f32>) -> f32 {
    let e0 = b - a;
    let e1 = c - b;
    let e2 = a - c;
    let v0 = p - a;
    let v1 = p - b;
    let v2 = p - c;
    let q0 = v0 - e0 * clamp(dot(v0, e0) / dot(e0, e0), 0.0, 1.0);
    let q1 = v1 - e1 * clamp(dot(v1, e1) / dot(e1, e1), 0.0, 1.0);
    let q2 = v2 - e2 * clamp(dot(v2, e2) / dot(e2, e2), 0.0, 1.0);
    let s = sign(e0.x * e2.y - e0.y * e2.x);
    let d = min(min(vec2<f32>(dot(q0, q0), s * (v0.x * e0.y - v0.y * e0.x)),
                    vec2<f32>(dot(q1, q1), s * (v1.x * e1.y - v1.y * e1.x))),
                    vec2<f32>(dot(q2, q2), s * (v2.x * e2.y - v2.y * e2.x)));
    return -sqrt(d.x) * sign(d.y);
}

// Distance to the segment a, b.
fn segment(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let pa = p - a;
    let ba = b - a;
    return length(pa - ba * clamp(dot(pa, ba) / dot(ba, ba), 0.0, 1.0));
}

// Approximate signed distance to the ellipse centred at 0 with radii r.
fn ellipse(p: vec2<f32>, r: vec2<f32>) -> f32 {
    let k0 = length(p / r);
    let k1 = length(p / (r * r));
    if k1 < 1e-6 {
        return -min(r.x, r.y);
    }
    return k0 * (k0 - 1.0) / k1;
}

// Powerline separators pointing right, filling the box (half size h);
// t is the stroke width of the thin ones. 6: chevron, 8: half disc, 10: arc.
fn powerline(p: vec2<f32>, h: vec2<f32>, t: f32, k: i32) -> f32 {
    var d: f32;
    if k == 6 {
        let tip = vec2<f32>(h.x - 0.5 * t, 0.0);
        d = min(segment(p, vec2<f32>(-h.x, -h.y), tip), segment(p, tip, vec2<f32>(-h.x, h.y))) - 0.5 * t;
    } else {
        // Centred on the flat side, as wide and as tall as the cell.
        let c = p - vec2<f32>(-h.x, 0.0);
        let r = vec2<f32>(2.0 * h.x, h.y);
        if k == 8 {
            d = ellipse(c, r);
        } else {
            d = abs(ellipse(c, r - 0.5 * t)) - 0.5 * t;
        }
    }
    // Nothing outside the cell.
    return max(d, rounded_box(p, h, 0.0));
}

// Kind 0: rounded box; 2-5: triangle pointing right, left, up, down;
// 6-11: powerline separators (see powerline), odd kinds mirrored to point left.
fn shape_distance(i: Out) -> f32 {
    let h = i.half;
    let k = i32(round(i.kind));
    if k >= 6 {
        let left = (k & 1) == 1;
        let p = select(i.p, vec2<f32>(-i.p.x, i.p.y), left);
        return powerline(p, h, i.shape.x, k & ~1);
    }
    if k == 2 {
        return triangle(i.p, vec2<f32>(-h.x, -h.y), vec2<f32>(h.x, 0.0), vec2<f32>(-h.x, h.y));
    } else if k == 3 {
        return triangle(i.p, vec2<f32>(h.x, -h.y), vec2<f32>(h.x, h.y), vec2<f32>(-h.x, 0.0));
    } else if k == 4 {
        return triangle(i.p, vec2<f32>(-h.x, h.y), vec2<f32>(0.0, -h.y), vec2<f32>(h.x, h.y));
    } else if k == 5 {
        return triangle(i.p, vec2<f32>(-h.x, -h.y), vec2<f32>(h.x, -h.y), vec2<f32>(0.0, h.y));
    }
    return rounded_box(i.p, h, i.shape.x);
}

@fragment fn fs(i: Out) -> @location(0) vec4<f32> {
    let d = shape_distance(i);
    let outer = clamp(0.5 - d, 0.0, 1.0);
    let ring = outer - clamp(0.5 - d - i.shape.y, 0.0, 1.0);
    // The fill runs under the border, as CSS backgrounds do.
    let fill = vec4<f32>(i.fill.rgb * i.fill.a, i.fill.a) * outer;
    let border = vec4<f32>(i.border.rgb * i.border.a, i.border.a) * ring;
    return border + fill * (1.0 - border.a);
}
"#;

const GLYPH_SHADER: &str = r#"
struct Screen { size: vec2<f32>, pad: vec2<f32> }
@group(0) @binding(0) var<uniform> screen: Screen;
@group(1) @binding(0) var mask_atlas: texture_2d<f32>;
@group(1) @binding(1) var color_atlas: texture_2d<f32>;

struct In {
    @builtin(vertex_index) vi: u32,
    @location(0) rect: vec4<f32>,
    @location(1) uv: vec4<f32>,
    @location(2) color: vec4<f32>,
}
struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) kind: f32,
    @location(2) @interpolate(flat) color: vec4<f32>,
}

@vertex fn vs(v: In) -> Out {
    let corner = vec2<f32>(f32(v.vi & 1u), f32(v.vi >> 1u));
    let p = v.rect.xy + corner * v.rect.zw;
    var o: Out;
    o.pos = vec4<f32>(p.x / screen.size.x * 2.0 - 1.0, 1.0 - p.y / screen.size.y * 2.0, 0.0, 1.0);
    o.uv = v.uv.xy + corner * v.rect.zw;
    o.kind = v.uv.z;
    o.color = v.color;
    return o;
}

@fragment fn fs(i: Out) -> @location(0) vec4<f32> {
    let t = vec2<i32>(floor(i.uv));
    if i.kind < 0.5 {
        let a = textureLoad(mask_atlas, t, 0).r * i.color.a;
        return vec4<f32>(i.color.rgb * a, a);
    }
    let c = textureLoad(color_atlas, t, 0);
    let a = c.a * i.color.a;
    return vec4<f32>(c.rgb * a, a);
}
"#;

/// Inline images: one textured quad per placement. Textures hold premultiplied
/// RGBA, so the sample is already what the premultiplied target wants.
const IMAGE_SHADER: &str = r#"
struct Screen { size: vec2<f32>, pad: vec2<f32> }
@group(0) @binding(0) var<uniform> screen: Screen;
@group(1) @binding(0) var image: texture_2d<f32>;
@group(1) @binding(1) var linear: sampler;

struct In {
    @builtin(vertex_index) vi: u32,
    @location(0) rect: vec4<f32>,
    @location(1) uv: vec4<f32>,
}
struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex fn vs(v: In) -> Out {
    let corner = vec2<f32>(f32(v.vi & 1u), f32(v.vi >> 1u));
    let p = v.rect.xy + corner * v.rect.zw;
    var o: Out;
    o.pos = vec4<f32>(p.x / screen.size.x * 2.0 - 1.0, 1.0 - p.y / screen.size.y * 2.0, 0.0, 1.0);
    o.uv = mix(v.uv.xy, v.uv.zw, corner);
    return o;
}

@fragment fn fs(i: Out) -> @location(0) vec4<f32> {
    return textureSample(image, linear, i.uv);
}
"#;

/// Bytes per image instance: rect and uv rect.
const IMAGE_BYTES: usize = 32;
/// GPU memory for image textures per pane before unused ones are dropped.
const TEXTURE_BUDGET: usize = 512 << 20;

/// State shared by every window: device, queue, fonts, glyph atlas, pipelines.
pub struct Gpu {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    font_system: FontSystem,
    swash: SwashCache,
    atlas: Atlas,
    screen_layout: wgpu::BindGroupLayout,
    quad_pipeline: wgpu::RenderPipeline,
    glyph_pipeline: wgpu::RenderPipeline,
    images: ImagePipeline,
    ui_family: Option<String>,
    mono_family: Option<String>,
    /// `text_width` results by `text_key`.
    widths: HashMap<u64, f32>,
}

/// The window-independent GPU half of `Gpu`. It needs neither the event loop
/// nor fonts, so it can be built on another thread while those start up.
pub struct GpuCore {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    atlas: Atlas,
    screen_layout: wgpu::BindGroupLayout,
    quad_pipeline: wgpu::RenderPipeline,
    glyph_pipeline: wgpu::RenderPipeline,
    images: ImagePipeline,
}

/// Pipeline, bind group layout and sampler for inline images.
struct ImagePipeline {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
}

impl ImagePipeline {
    fn new(device: &wgpu::Device, screen_layout: &wgpu::BindGroupLayout) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("image"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pipeline = pipeline(
            device,
            "image",
            IMAGE_SHADER,
            &[Some(screen_layout), Some(&layout)],
            IMAGE_BYTES,
            &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4],
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("image"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self { pipeline, layout, sampler }
    }
}

impl GpuCore {
    /// `display` may be `None` on Metal, which does not use it.
    pub fn new(display: Option<OwnedDisplayHandle>) -> Self {
        let mut desc = match display {
            Some(display) => wgpu::InstanceDescriptor::new_with_display_handle(Box::new(display)),
            None => wgpu::InstanceDescriptor::new_without_display_handle(),
        };
        // Probing Vulkan (MoltenVK) and GL on macOS only costs time.
        if cfg!(target_os = "macos") {
            desc.backends = wgpu::Backends::METAL;
        }
        let instance = wgpu::Instance::new(desc);
        crate::startup::mark("gpu instance");
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
                .expect("nyx: no GPU adapter");
        crate::startup::mark("gpu adapter");
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                .expect("nyx: cannot open GPU device");
        crate::startup::mark("gpu device");

        let screen_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("screen"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let atlas_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("atlas"),
            entries: &[texture(0), texture(1)],
        });
        let quad_pipeline = pipeline(
            &device,
            "quad",
            QUAD_SHADER,
            &[Some(&screen_layout)],
            QUAD_BYTES,
            &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4],
        );
        let glyph_pipeline = pipeline(
            &device,
            "glyph",
            GLYPH_SHADER,
            &[Some(&screen_layout), Some(&atlas_layout)],
            GLYPH_BYTES,
            &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4],
        );
        let atlas = Atlas::new(&device, atlas_layout);
        let images = ImagePipeline::new(&device, &screen_layout);
        crate::startup::mark("pipelines created");
        Self {
            instance,
            adapter,
            device,
            queue,
            atlas,
            screen_layout,
            quad_pipeline,
            glyph_pipeline,
            images,
        }
    }
}

impl Gpu {
    pub fn new(display: OwnedDisplayHandle) -> Self {
        Self::assemble(GpuCore::new(Some(display)), crate::startup::load_fonts())
    }

    /// Joins a `GpuCore` with a loaded font system.
    pub fn assemble(core: GpuCore, font_system: FontSystem) -> Self {
        let ui_family = ["Inter", ".SF NS", "System Font", "Helvetica Neue"]
            .iter()
            .find_map(|name| resolve_family(&font_system, name));
        crate::startup::mark("ui family resolved");
        let GpuCore {
            instance,
            adapter,
            device,
            queue,
            atlas,
            screen_layout,
            quad_pipeline,
            glyph_pipeline,
            images,
        } = core;
        Self {
            instance,
            adapter,
            device,
            queue,
            font_system,
            swash: SwashCache::new(),
            atlas,
            screen_layout,
            quad_pipeline,
            glyph_pipeline,
            images,
            ui_family,
            mono_family: None,
            widths: HashMap::new(),
        }
    }

    fn set_mono_family(&mut self, family: &Option<String>) {
        if self.mono_family != *family {
            self.mono_family = family.clone();
            self.widths.clear();
        }
    }
}

impl Measure for Gpu {
    fn text_width(&mut self, text: &str, font: Font, size: f32) -> f32 {
        let key = text_key(text, font, size);
        if let Some(w) = self.widths.get(&key) {
            return *w;
        }
        if self.widths.len() > 4096 {
            self.widths.clear();
        }
        let buf = label_buffer(
            &mut self.font_system,
            self.ui_family.as_deref(),
            self.mono_family.as_deref(),
            text,
            font,
            size,
        );
        let w = line_width(&buf);
        self.widths.insert(key, w);
        w
    }
}

fn pipeline(
    device: &wgpu::Device,
    label: &str,
    source: &str,
    layouts: &[Option<&wgpu::BindGroupLayout>],
    stride: usize,
    attributes: &[wgpu::VertexAttribute],
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: layouts,
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: stride as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes,
            })],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: FORMAT,
                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

/// One atlas texture packed in shelves.
struct Page {
    view: wgpu::TextureView,
    texture: wgpu::Texture,
    format: wgpu::TextureFormat,
    size: u32,
    shelves: Vec<Shelf>,
    bottom: u32,
}

struct Shelf {
    y: u32,
    h: u32,
    x: u32,
}

impl Page {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat, size: u32) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("glyph atlas"),
            size: wgpu::Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        Self {
            view: texture.create_view(&Default::default()),
            texture,
            format,
            size,
            shelves: Vec::new(),
            bottom: 0,
        }
    }

    fn alloc(&mut self, w: u32, h: u32) -> Option<(u32, u32)> {
        let size = self.size;
        let shelf = self
            .shelves
            .iter_mut()
            .filter(|s| s.h >= h && s.h <= h + h / 2 + 2 && s.x + w <= size)
            .min_by_key(|s| s.h);
        if let Some(s) = shelf {
            s.x += w;
            return Some((s.x - w, s.y));
        }
        if w > size || self.bottom + h > size {
            return None;
        }
        let y = self.bottom;
        self.shelves.push(Shelf { y, h, x: w });
        self.bottom += h;
        Some((0, y))
    }
}

#[derive(Clone, Copy)]
struct Slot {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    left: f32,
    top: f32,
    color: bool,
}

/// The atlas ran out of room; `color` says which page.
struct Full {
    color: bool,
}

struct Atlas {
    mask: Page,
    color: Page,
    glyphs: HashMap<CacheKey, Option<Slot>>,
    layout: wgpu::BindGroupLayout,
    bind_group: wgpu::BindGroup,
    /// Bumped whenever cached slots become invalid.
    epoch: u64,
}

impl Atlas {
    fn new(device: &wgpu::Device, layout: wgpu::BindGroupLayout) -> Self {
        let mask = Page::new(device, wgpu::TextureFormat::R8Unorm, 1024);
        let color = Page::new(device, wgpu::TextureFormat::Rgba8Unorm, 512);
        let bind_group = atlas_bind_group(device, &layout, &mask, &color);
        Self {
            mask,
            color,
            glyphs: HashMap::new(),
            layout,
            bind_group,
            epoch: 0,
        }
    }

    fn get(
        &mut self,
        key: CacheKey,
        fs: &mut FontSystem,
        swash: &mut SwashCache,
        queue: &wgpu::Queue,
    ) -> Result<Option<Slot>, Full> {
        if let Some(slot) = self.glyphs.get(&key) {
            return Ok(*slot);
        }
        let image = swash.get_image_uncached(fs, key);
        let Some(image) = image.filter(|i| i.placement.width > 0 && i.placement.height > 0) else {
            self.glyphs.insert(key, None);
            return Ok(None);
        };
        let color = image.content == SwashContent::Color;
        let (w, h) = (image.placement.width, image.placement.height);
        let bpp = if color { 4 } else { 1 };
        if image.data.len() != (w * h * bpp) as usize {
            // Subpixel masks; cosmic-text does not request them.
            self.glyphs.insert(key, None);
            return Ok(None);
        }
        let page = if color { &mut self.color } else { &mut self.mask };
        let (x, y) = page.alloc(w, h).ok_or(Full { color })?;
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &page.texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x, y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            &image.data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * bpp),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        let slot = Slot {
            x: x as f32,
            y: y as f32,
            w: w as f32,
            h: h as f32,
            left: image.placement.left as f32,
            top: image.placement.top as f32,
            color,
        };
        self.glyphs.insert(key, Some(slot));
        Ok(Some(slot))
    }

    /// Empties the atlas, doubling the page that ran out of room if possible.
    fn reset(&mut self, device: &wgpu::Device, full: Full) {
        let page = if full.color { &mut self.color } else { &mut self.mask };
        let max = device.limits().max_texture_dimension_2d;
        if page.size < max {
            *page = Page::new(device, page.format, (page.size * 2).min(max));
            self.bind_group = atlas_bind_group(device, &self.layout, &self.mask, &self.color);
        }
        for page in [&mut self.mask, &mut self.color] {
            page.shelves.clear();
            page.bottom = 0;
        }
        self.glyphs.clear();
        self.epoch += 1;
    }
}

fn atlas_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    mask: &Page,
    color: &Page,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("atlas"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&mask.view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&color.view),
            },
        ],
    })
}

/// Cell geometry in physical pixels.
#[derive(Clone, Copy, PartialEq)]
pub struct CellMetrics {
    pub font_px: f32,
    pub cell_w: f32,
    pub cell_h: f32,
}

impl CellMetrics {
    /// `font_size` is in points; `scale` is the window scale factor.
    pub fn new(gpu: &mut Gpu, font_family: &str, font_size: f32, scale: f64) -> Self {
        let font_px = font_size * scale as f32;
        let family = resolve_family(&gpu.font_system, font_family);
        gpu.set_mono_family(&family);
        let cell_h = natural_height(&mut gpu.font_system, family.as_deref(), font_px);
        let m = shape_probe(&mut gpu.font_system, family.as_deref(), font_px, cell_h);
        Self {
            font_px,
            cell_w: m.0.round().max(1.0),
            cell_h,
        }
    }

    /// Grid size (columns, lines) that fits an area of the given physical size.
    /// Never returns less than 2x1.
    pub fn grid(&self, width: f32, height: f32) -> (usize, usize) {
        let cols = (width / self.cell_w) as usize;
        let lines = (height / self.cell_h) as usize;
        (cols.max(2), lines.max(1))
    }
}

/// Returns the exact installed family name matching `name`.
fn resolve_family(fs: &FontSystem, name: &str) -> Option<String> {
    fs.db().faces().find_map(|face| {
        face.families
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(n, _)| n.clone())
    })
}

fn family(name: Option<&str>) -> Family<'_> {
    name.map_or(Family::Monospace, Family::Name)
}

/// Line height the font itself asks for; powerline glyphs are drawn to fill it.
fn natural_height(fs: &mut FontSystem, fam: Option<&str>, font_px: f32) -> f32 {
    let fallback = (font_px * 1.2).ceil();
    let mut buf = Buffer::new_empty(Metrics::new(font_px, fallback));
    buf.set_text("M", &Attrs::new().family(family(fam)), Shaping::Advanced, None);
    buf.shape_until_scroll(fs, false);
    let glyph = buf
        .layout_runs()
        .find_map(|run| run.glyphs.first().map(|g| (g.font_id, g.font_weight)));
    let Some(font) = glyph.and_then(|(id, weight)| fs.get_font(id, weight)) else {
        return fallback;
    };
    let m = font.metrics();
    let em = (m.ascent - m.descent + m.leading) / m.units_per_em as f32;
    if em.is_finite() && em > 0.5 { (font_px * em).round() } else { fallback }
}

/// Shapes "M" and returns (advance, baseline offset from the line top).
fn shape_probe(fs: &mut FontSystem, fam: Option<&str>, font_px: f32, cell_h: f32) -> (f32, f32) {
    let mut buf = Buffer::new_empty(Metrics::new(font_px, cell_h));
    buf.set_text("M", &Attrs::new().family(family(fam)), Shaping::Advanced, None);
    buf.shape_until_scroll(fs, false);
    buf.layout_runs()
        .find_map(|run| run.glyphs.first().map(|g| (g.w, run.line_y - run.line_top)))
        .unwrap_or((font_px * 0.6, font_px))
}

fn text_key(text: &str, font: Font, size: f32) -> u64 {
    let mut h = DefaultHasher::new();
    (text, font, size.to_bits()).hash(&mut h);
    h.finish()
}

fn label_line(size: f32) -> f32 {
    (size * 1.3).ceil()
}

fn label_buffer(
    fs: &mut FontSystem,
    ui: Option<&str>,
    mono: Option<&str>,
    text: &str,
    font: Font,
    size: f32,
) -> Buffer {
    let ui = Attrs::new().family(ui.map_or(Family::SansSerif, Family::Name));
    let attrs = match font {
        Font::Ui => ui,
        Font::UiMedium => ui.weight(Weight::MEDIUM),
        Font::UiBold => ui.weight(Weight::BOLD),
        Font::Mono => Attrs::new().family(family(mono)),
        Font::MonoBold => Attrs::new().family(family(mono)).weight(Weight::BOLD),
    };
    let mut buf = Buffer::new_empty(Metrics::new(size, label_line(size)));
    buf.set_wrap(Wrap::None);
    let mut spans = Vec::new();
    presentation_spans(fs, text, &attrs, &mut spans);
    buf.set_rich_text(spans, &attrs, Shaping::Advanced, None);
    buf.shape_until_scroll(fs, false);
    buf
}

/// Fonts tried in order for a symbol drawn as text that the main font lacks.
/// Font fallback would otherwise reach the colour emoji font first.
const SYMBOL_FAMILIES: [&str; 5] =
    ["Menlo", "Apple Symbols", "Zapf Dingbats", "STIXGeneral", "Arial Unicode MS"];
const EMOJI_FAMILY: &str = "Apple Color Emoji";

/// Whether the face `family` would use at `weight` has a glyph for `c`.
fn covers(fs: &mut FontSystem, family: Family, weight: Weight, c: char) -> bool {
    let query = Query {
        families: &[family],
        weight,
        stretch: Stretch::Normal,
        style: Style::Normal,
    };
    let Some(id) = fs.db().query(&query) else {
        return false;
    };
    fs.get_font(id, weight)
        .is_some_and(|font| font.as_swash().charmap().map(c) != 0)
}

/// Appends `text` as spans whose fonts draw emoji in colour and emoji-capable
/// symbols (✳, ❤, ☀ …) as monochrome text, as their default presentation asks.
/// Private-use icons the main font lacks come from an installed Nerd Font.
fn presentation_spans<'a>(
    fs: &mut FontSystem,
    text: &'a str,
    attrs: &Attrs<'a>,
    out: &mut Vec<(&'a str, Attrs<'a>)>,
) {
    emoji::runs(text, |range, kind| match kind {
        Presentation::Default if !text[range.clone()].chars().any(private_use) => {
            out.push((&text[range], attrs.clone()))
        }
        Presentation::Default => split_fonts(fs, text, range, attrs, out, |fs, c| {
            if !private_use(c) || covers(fs, attrs.family, attrs.weight, c) {
                return None;
            }
            nerd_family(fs).filter(|f| covers(fs, Family::Name(f), Weight::NORMAL, c))
        }),
        Presentation::Emoji => {
            let emoji = attrs
                .clone()
                .family(Family::Name(EMOJI_FAMILY))
                .weight(Weight::NORMAL)
                .style(Style::Normal);
            out.push((&text[range], emoji));
        }
        // The main font if it has the glyph, else the first symbol font
        // that does.
        Presentation::Text => split_fonts(fs, text, range, attrs, out, |fs, c| {
            if covers(fs, attrs.family, attrs.weight, c) {
                return None;
            }
            SYMBOL_FAMILIES
                .into_iter()
                .find(|f| covers(fs, Family::Name(f), Weight::NORMAL, c))
        }),
    });
}

/// Appends `text[range]` as spans in the family `pick` chooses per character
/// (`None`: the one in `attrs`). Variation selectors follow along.
fn split_fonts<'a>(
    fs: &mut FontSystem,
    text: &'a str,
    range: Range<usize>,
    attrs: &Attrs<'a>,
    out: &mut Vec<(&'a str, Attrs<'a>)>,
    mut pick: impl FnMut(&mut FontSystem, char) -> Option<&'static str>,
) {
    let mut start = range.start;
    let mut current: Option<Option<&'static str>> = None;
    for (i, c) in text[range.clone()].char_indices() {
        let i = range.start + i;
        let family = if c == '\u{FE0E}' || c == '\u{FE0F}' {
            current.flatten()
        } else {
            pick(fs, c)
        };
        if current.is_some_and(|cur| cur != family) {
            out.push((&text[start..i], symbol_attrs(attrs, current.flatten())));
            start = i;
        }
        current = Some(family);
    }
    out.push((&text[start..range.end], symbol_attrs(attrs, current.flatten())));
}

/// Private-use code points, where Powerline and Nerd Font icons live.
fn private_use(c: char) -> bool {
    matches!(c as u32, 0xE000..=0xF8FF | 0xF0000..=0xFFFFD | 0x100000..=0x10FFFD)
}

/// An installed Nerd Font family, for icons the main font lacks: the
/// symbols-only font if there is one, else a monospaced build, else any.
fn nerd_family(fs: &FontSystem) -> Option<&'static str> {
    static FAMILY: OnceLock<Option<String>> = OnceLock::new();
    FAMILY
        .get_or_init(|| {
            let rank = |name: &str| match name {
                "Symbols Nerd Font Mono" => Some(0),
                "Symbols Nerd Font" => Some(1),
                n if n.ends_with("Nerd Font Mono") => Some(2),
                n if n.contains("Nerd Font") => Some(3),
                _ => None,
            };
            fs.db()
                .faces()
                .flat_map(|face| face.families.iter())
                .filter_map(|(name, _)| Some((rank(name)?, name)))
                .min()
                .map(|(_, name)| name.clone())
        })
        .as_deref()
}

fn symbol_attrs<'a>(attrs: &Attrs<'a>, family: Option<&'static str>) -> Attrs<'a> {
    match family {
        Some(f) => attrs.clone().family(Family::Name(f)).weight(Weight::NORMAL),
        None => attrs.clone(),
    }
}

fn line_width(buf: &Buffer) -> f32 {
    buf.layout_runs().map(|r| r.line_w).fold(0.0, f32::max)
}

/// The interface's text measured as the app measures it (`Gpu`), with the
/// same fonts, without a GPU (tests of what fits).
#[cfg(test)]
pub struct RealMeasure {
    fs: FontSystem,
    ui: Option<String>,
}

#[cfg(test)]
impl RealMeasure {
    pub fn new() -> RealMeasure {
        let fs = crate::startup::load_fonts();
        let ui = ["Inter", ".SF NS", "System Font", "Helvetica Neue"].iter().find_map(|name| resolve_family(&fs, name));
        RealMeasure { fs, ui }
    }
}

#[cfg(test)]
impl Measure for RealMeasure {
    fn text_width(&mut self, text: &str, font: Font, size: f32) -> f32 {
        let buf = label_buffer(&mut self.fs, self.ui.as_deref(), None, text, font, size);
        line_width(&buf)
    }
}

fn row_buffer(m: CellMetrics) -> Buffer {
    let mut buf = Buffer::new_empty(Metrics::new(m.font_px, m.cell_h));
    buf.set_wrap(Wrap::None);
    buf.set_monospace_width(Some(m.cell_w));
    buf.set_size(None, Some(m.cell_h));
    buf
}

/// A terminal row's text shaped in one line, glyphs not yet on their cells.
fn shape_row(fs: &mut FontSystem, row: &RowSnap, m: CellMetrics, default: &Attrs) -> Buffer {
    let mut buf = row_buffer(m);
    let mut runs = Vec::with_capacity(row.spans.len());
    for s in &row.spans {
        let attrs = span_attrs(s, default);
        presentation_spans(fs, &row.text[s.start..s.end], &attrs, &mut runs);
    }
    buf.set_rich_text(runs, default, Shaping::Advanced, None);
    buf.shape_until_scroll(fs, false);
    buf
}

/// A glyph placed relative to its buffer's top-left corner.
struct GlyphQuad {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    u: f32,
    v: f32,
    kind: f32,
    color: Option<Rgba>,
}

/// A shaped buffer and its glyphs in the atlas, valid while `epoch` matches.
struct Shaped {
    buf: Buffer,
    width: f32,
    glyphs: Vec<GlyphQuad>,
    epoch: u64,
    /// For a terminal row: the cell column of each byte of the text, and the
    /// cell width. Glyphs are then placed at their cells instead of where the
    /// shaper's advances put them.
    cells: Option<(Vec<u16>, f32)>,
}

impl Shaped {
    fn new(buf: Buffer) -> Self {
        Self {
            width: line_width(&buf),
            buf,
            glyphs: Vec::new(),
            epoch: u64::MAX,
            cells: None,
        }
    }

    /// A terminal row; `cols` holds the column of each byte of its text.
    fn row(buf: Buffer, cols: Vec<u16>, cell_w: f32) -> Self {
        Self {
            cells: Some((cols, cell_w)),
            ..Self::new(buf)
        }
    }

    fn rasterize(&mut self, gpu: &mut Gpu) -> Result<(), Full> {
        self.glyphs.clear();
        for run in self.buf.layout_runs() {
            let line_y = run.line_y.round();
            let mut snap = CellSnap::default();
            for g in run.glyphs {
                let dx = self
                    .cells
                    .as_ref()
                    .map_or(0.0, |(cols, cell_w)| snap.shift(cols, *cell_w, g.start, g.x));
                // Buffers are always placed at whole pixels, so subpixel bins
                // computed at the origin stay valid.
                let p = g.physical((dx, 0.0), 1.0);
                let slot = gpu
                    .atlas
                    .get(p.cache_key, &mut gpu.font_system, &mut gpu.swash, &gpu.queue)?;
                let Some(s) = slot else { continue };
                self.glyphs.push(GlyphQuad {
                    x: p.x as f32 + s.left,
                    y: line_y + p.y as f32 - s.top,
                    w: s.w,
                    h: s.h,
                    u: s.x,
                    v: s.y,
                    kind: if s.color { 1.0 } else { 0.0 },
                    color: g.color_opt.map(color_unit),
                });
            }
        }
        self.epoch = gpu.atlas.epoch;
        Ok(())
    }

    fn emit(&self, out: &mut Vec<u8>, item: &TextItem) {
        let [cx0, cy0, cx1, cy1] = item.clip;
        for g in &self.glyphs {
            let (mut x0, mut y0) = (item.left + g.x, item.top + g.y);
            let (x1, y1) = ((x0 + g.w).min(cx1), (y0 + g.h).min(cy1));
            let (mut u, mut v) = (g.u, g.v);
            if x0 < cx0 {
                u += cx0 - x0;
                x0 = cx0;
            }
            if y0 < cy0 {
                v += cy0 - y0;
                y0 = cy0;
            }
            if x1 <= x0 || y1 <= y0 {
                continue;
            }
            let c = g.color.unwrap_or(item.color);
            put(out, &[x0, y0, x1 - x0, y1 - y0, u, v, g.kind, 0.0, c[0], c[1], c[2], c[3]]);
        }
    }
}

/// Moves glyphs onto the cell grid. The shaper lays a row out with the font's
/// own advance, which is rarely a whole number of pixels while cells are: at
/// some font sizes the text drifts by a fraction of a pixel per column, several
/// cells over a wide window, and wide or fallback glyphs shift what follows.
/// Each cluster is shifted to start at its cell; glyphs within a cluster (marks)
/// keep their offsets from its first glyph.
#[derive(Default)]
struct CellSnap {
    start: Option<usize>,
    shift: f32,
}

impl CellSnap {
    /// Shift for a glyph of the cluster at byte `start`, laid out at `x`.
    fn shift(&mut self, cols: &[u16], cell_w: f32, start: usize, x: f32) -> f32 {
        if self.start != Some(start) {
            self.start = Some(start);
            self.shift = cols.get(start).map_or(0.0, |&col| f32::from(col) * cell_w - x);
        }
        self.shift
    }
}

#[derive(Clone, Copy)]
enum Src {
    /// Pane id, row content hash.
    Row(u64, u64),
    Preedit(u64),
    Label(u64),
}

struct TextItem {
    src: Src,
    left: f32,
    top: f32,
    /// x0, y0, x1, y1 in whole pixels.
    clip: [f32; 4],
    color: Rgba,
}

#[derive(Default)]
struct PaneCache {
    /// The pane's visible grid as last copied out of its terminal.
    snap: PaneSnap,
    /// Shaped rows by content hash; `spare` is last frame's map, kept for its capacity.
    rows: HashMap<u64, Shaped>,
    spare: HashMap<u64, Shaped>,
    preedit: Option<Shaped>,
    preedit_text: String,
    /// Image textures by image uid.
    textures: HashMap<u64, ImageTexture>,
    /// The terminal's image removal count when textures were last checked.
    images_removed: u64,
}

struct ImageTexture {
    bind_group: wgpu::BindGroup,
    bytes: usize,
    /// Frame that last drew it.
    used: u64,
}

impl ImageTexture {
    fn new(gpu: &Gpu, draw: &ImageDraw) -> Option<Self> {
        let p = &draw.pixels;
        if p.width == 0 || p.height == 0 || p.rgba.len() < p.width as usize * p.height as usize * 4 {
            return None;
        }
        // Larger than the GPU takes: upload a reduced copy. Texture
        // coordinates are fractions of the image, so drawing is unchanged.
        let max = gpu.device.limits().max_texture_dimension_2d;
        let reduced = (p.width > max || p.height > max).then(|| shrink(p, max));
        let (width, height, rgba) = match &reduced {
            Some((w, h, rgba)) => (*w, *h, rgba.as_slice()),
            None => (p.width, p.height, p.rgba.as_slice()),
        };
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("image"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: None,
            },
            size,
        );
        let view = texture.create_view(&Default::default());
        let bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("image"),
            layout: &gpu.images.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&gpu.images.sampler),
                },
            ],
        });
        Some(Self {
            bind_group,
            bytes: rgba.len(),
            used: 0,
        })
    }
}

/// Averages `factor` x `factor` blocks of `p` (premultiplied RGBA, so plain
/// averages are right) into an image whose sides are at most `max`.
fn shrink(p: &nyx_images::Pixels, max: u32) -> (u32, u32, Vec<u8>) {
    let factor = p.width.max(p.height).div_ceil(max.max(1));
    let (w, h) = (p.width.div_ceil(factor), p.height.div_ceil(factor));
    let (sw, sh, f) = (p.width as usize, p.height as usize, factor as usize);
    let mut out = vec![0u8; w as usize * h as usize * 4];
    let mut sum = vec![0u32; w as usize * 4];
    for y in 0..h as usize {
        sum.fill(0);
        let rows = (y * f)..((y + 1) * f).min(sh);
        let count_y = rows.len();
        for sy in rows {
            let src = &p.rgba[sy * sw * 4..(sy + 1) * sw * 4];
            for (sx, px) in src.as_chunks::<4>().0.iter().enumerate() {
                let o = sx / f * 4;
                for c in 0..4 {
                    sum[o + c] += u32::from(px[c]);
                }
            }
        }
        let dst = &mut out[y * w as usize * 4..(y + 1) * w as usize * 4];
        for x in 0..w as usize {
            let count = (count_y * (((x + 1) * f).min(sw) - x * f)) as u32;
            for c in 0..4 {
                dst[x * 4 + c] = ((sum[x * 4 + c] + count / 2) / count) as u8;
            }
        }
    }
    (w, h, out)
}

/// The watermark drawn once into a texture: the letters pressed into the
/// surface, drawn pixel for pixel with the image pipeline.
struct MarkPicture {
    text: &'static str,
    size: f32,
    /// `None` when the letters have no ink.
    texture: Option<MarkTexture>,
}

struct MarkTexture {
    bind_group: wgpu::BindGroup,
    w: u32,
    h: u32,
    /// Centre of the letters' ink in the picture.
    ink: [f32; 2],
    /// One image instance: where the picture is drawn, and the whole texture.
    instance: wgpu::Buffer,
    /// The rect last written to `instance`.
    placed: Option<[f32; 4]>,
}

impl MarkPicture {
    fn new(gpu: &mut Gpu, text: &'static str, size: f32) -> Self {
        let texture = mark_mask(gpu, text, size).map(|(w, h, mask, ink)| {
            let rgba = crate::watermark::deboss(&mask, w as usize, h as usize, size);
            let extent = wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 };
            let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("watermark"),
                size: extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            gpu.queue.write_texture(
                texture.as_image_copy(),
                &rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(w * 4),
                    rows_per_image: None,
                },
                extent,
            );
            let view = texture.create_view(&Default::default());
            let bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("watermark"),
                layout: &gpu.images.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&gpu.images.sampler),
                    },
                ],
            });
            let instance = gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("watermark"),
                size: IMAGE_BYTES as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            MarkTexture { bind_group, w, h, ink, instance, placed: None }
        });
        Self { text, size, texture }
    }

    /// Moves the picture to `rect`; writes to the GPU only when it moved.
    fn place(&mut self, gpu: &Gpu, rect: [f32; 4]) {
        let Some(tex) = &mut self.texture else { return };
        if tex.placed != Some(rect) {
            let mut data = Vec::with_capacity(IMAGE_BYTES);
            put(&mut data, &rect);
            put(&mut data, &[0.0, 0.0, 1.0, 1.0]);
            gpu.queue.write_buffer(&tex.instance, 0, &data);
            tex.placed = Some(rect);
        }
    }

    fn draw(&self, pass: &mut wgpu::RenderPass, gpu: &Gpu) {
        let Some(tex) = &self.texture else { return };
        if tex.placed.is_none() {
            return;
        }
        pass.set_pipeline(&gpu.images.pipeline);
        pass.set_vertex_buffer(0, tex.instance.slice(..));
        pass.set_bind_group(1, &tex.bind_group, &[]);
        pass.draw(0..4, 0..1);
    }
}

/// The coverage of `text` in the bold interface font at `size`, with room
/// around it for the pressed-in look: width, height, one byte a pixel, and
/// the centre of the ink. `None` when the text has no ink.
fn mark_mask(gpu: &mut Gpu, text: &str, size: f32) -> Option<(u32, u32, Vec<u8>, [f32; 2])> {
    let ui = gpu.ui_family.as_deref();
    let buf = label_buffer(&mut gpu.font_system, ui, None, text, Font::UiBold, size);
    let mut glyphs = Vec::new();
    for run in buf.layout_runs() {
        let line_y = run.line_y.round() as i32;
        for g in run.glyphs {
            let p = g.physical((0.0, 0.0), 1.0);
            let Some(image) = gpu.swash.get_image_uncached(&mut gpu.font_system, p.cache_key) else {
                continue;
            };
            let (w, h) = (image.placement.width as i32, image.placement.height as i32);
            if image.content != SwashContent::Mask || w == 0 || h == 0 || image.data.len() != (w * h) as usize {
                continue;
            }
            let (x, y) = (p.x + image.placement.left, line_y + p.y - image.placement.top);
            glyphs.push((x, y, w, h, image.data));
        }
    }
    let x0 = glyphs.iter().map(|g| g.0).min()?;
    let y0 = glyphs.iter().map(|g| g.1).min()?;
    let x1 = glyphs.iter().map(|g| g.0 + g.2).max()?;
    let y1 = glyphs.iter().map(|g| g.1 + g.3).max()?;
    let pad = crate::watermark::margin(size) as i32;
    let (w, h) = (x1 - x0 + 2 * pad, y1 - y0 + 2 * pad);
    let mut mask = vec![0u8; (w * h) as usize];
    for (gx, gy, gw, gh, data) in &glyphs {
        for row in 0..*gh {
            let dst = ((gy - y0 + pad + row) * w + gx - x0 + pad) as usize;
            let src = &data[(row * gw) as usize..][..*gw as usize];
            for (d, s) in mask[dst..dst + *gw as usize].iter_mut().zip(src) {
                *d = (*d).max(*s);
            }
        }
    }
    let ink = [pad as f32 + (x1 - x0) as f32 / 2.0, pad as f32 + (y1 - y0) as f32 / 2.0];
    Some((w as u32, h as u32, mask, ink))
}

/// One image instance of the frame: its texture is `(pane, uid)`.
struct ImageItem {
    layer: ImageLayer,
    pane: u64,
    uid: u64,
}

struct LabelEntry {
    shaped: Shaped,
    used: u64,
}

fn shaped<'a>(
    panes: &'a HashMap<u64, PaneCache>,
    labels: &'a HashMap<u64, LabelEntry>,
    src: Src,
) -> Option<&'a Shaped> {
    match src {
        Src::Row(id, hash) => panes.get(&id)?.rows.get(&hash),
        Src::Preedit(id) => panes.get(&id)?.preedit.as_ref(),
        Src::Label(key) => labels.get(&key).map(|l| &l.shaped),
    }
}

fn shaped_mut<'a>(
    panes: &'a mut HashMap<u64, PaneCache>,
    labels: &'a mut HashMap<u64, LabelEntry>,
    src: Src,
) -> Option<&'a mut Shaped> {
    match src {
        Src::Row(id, hash) => panes.get_mut(&id)?.rows.get_mut(&hash),
        Src::Preedit(id) => panes.get_mut(&id)?.preedit.as_mut(),
        Src::Label(key) => labels.get_mut(&key).map(|l| &mut l.shaped),
    }
}

/// Per-window surface, instance buffers and text caches.
pub struct Surface {
    /// `None` for an offscreen surface in tests.
    surface: Option<wgpu::Surface<'static>>,
    config: wgpu::SurfaceConfiguration,
    /// The compositor blends the (premultiplied) framebuffer over the desktop.
    translucent: bool,
    screen: wgpu::Buffer,
    screen_group: wgpu::BindGroup,
    quad_buf: Option<wgpu::Buffer>,
    glyph_buf: Option<wgpu::Buffer>,
    image_buf: Option<wgpu::Buffer>,
    // Reused every frame.
    quads: Vec<u8>,
    /// Pane backdrops, moved to the end of `quads` once the frame is built.
    backdrops: Vec<u8>,
    glyphs: Vec<u8>,
    items: Vec<TextItem>,
    images: Vec<u8>,
    image_items: Vec<ImageItem>,
    /// The watermark's picture, kept until its text or size changes.
    mark: Option<MarkPicture>,
    /// Where this frame draws the watermark; `None` when it draws none.
    mark_rect: Option<[f32; 4]>,
    panes: HashMap<u64, PaneCache>,
    labels: HashMap<u64, LabelEntry>,
    frame: u64,
    key: Option<(CellMetrics, String, bool)>,
    family: Option<String>,
    /// Font features for terminal text (ligatures on or off).
    features: FontFeatures,
    baseline: f32,
    /// Time the current frame spent blocked on the surface (acquire, present).
    waited: Duration,
    /// A frame has been presented on this surface.
    shown: bool,
    /// Earliest end of a synchronized update that held back a pane this frame.
    sync_deadline: Option<Instant>,
    // Dropped last: the wgpu surface must not outlive its window.
    window: Option<Arc<Window>>,
}

/// Picks a compositing mode for the premultiplied framebuffer; true if translucent.
fn alpha_mode(modes: &[wgpu::CompositeAlphaMode]) -> (wgpu::CompositeAlphaMode, bool) {
    use wgpu::CompositeAlphaMode::*;
    // On Metal, PostMultiplied is a non-opaque CAMetalLayer, which Core Animation
    // composites as premultiplied. Elsewhere it means straight alpha, which a
    // single blended pass cannot produce.
    let premultiplied =
        |m: &&wgpu::CompositeAlphaMode| **m == PreMultiplied || cfg!(target_vendor = "apple");
    match [PostMultiplied, PreMultiplied]
        .iter()
        .filter(premultiplied)
        .find(|m| modes.contains(m))
    {
        Some(&m) => (m, true),
        None if modes.contains(&Opaque) => (Opaque, false),
        None => (Auto, false),
    }
}

impl Surface {
    pub fn new(gpu: &Gpu, window: Arc<Window>) -> Self {
        let size = window.inner_size();
        let surface = gpu
            .instance
            .create_surface(window.clone())
            .expect("nyx: cannot create surface");
        let caps = surface.get_capabilities(&gpu.adapter);
        let (alpha_mode, translucent) = alpha_mode(&caps.alpha_modes);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: FORMAT,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
            color_space: wgpu::SurfaceColorSpace::Auto,
        };
        Self::build(gpu, Some(surface), Some(window), config, translucent)
    }

    fn build(
        gpu: &Gpu,
        surface: Option<wgpu::Surface<'static>>,
        window: Option<Arc<Window>>,
        config: wgpu::SurfaceConfiguration,
        translucent: bool,
    ) -> Self {
        let screen = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("screen"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let screen_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("screen"),
            layout: &gpu.screen_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: screen.as_entire_binding(),
            }],
        });
        let mut this = Self {
            surface,
            config,
            translucent,
            screen,
            screen_group,
            quad_buf: None,
            glyph_buf: None,
            image_buf: None,
            quads: Vec::new(),
            backdrops: Vec::new(),
            glyphs: Vec::new(),
            items: Vec::new(),
            images: Vec::new(),
            image_items: Vec::new(),
            mark: None,
            mark_rect: None,
            panes: HashMap::new(),
            labels: HashMap::new(),
            frame: 0,
            key: None,
            family: None,
            features: FontFeatures::new(),
            baseline: 0.0,
            waited: Duration::ZERO,
            shown: false,
            sync_deadline: None,
            window,
        };
        this.configure(gpu);
        this
    }

    fn configure(&mut self, gpu: &Gpu) {
        if let Some(surface) = &self.surface {
            surface.configure(&gpu.device, &self.config);
        }
        let mut size = Vec::with_capacity(16);
        put(&mut size, &[self.config.width as f32, self.config.height as f32, 0.0, 0.0]);
        gpu.queue.write_buffer(&self.screen, 0, &size);
    }

    /// Reconfigure for a new physical size. Zero sizes are ignored.
    pub fn resize(&mut self, gpu: &Gpu, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.configure(gpu);
    }

    /// Drops the cached rows of a closed pane.
    pub fn forget_pane(&mut self, id: u64) {
        self.panes.remove(&id);
    }

    /// Draws one frame. Locks each pane's terminal only while copying out the
    /// rows that changed. The reported CPU time leaves out waiting for a
    /// drawable and for present.
    pub fn draw(&mut self, gpu: &mut Gpu, scene: &Scene) -> FrameStats {
        let start = Instant::now();
        self.waited = Duration::ZERO;
        self.sync_deadline = None;
        let presented = self.render(gpu, scene);
        FrameStats {
            cpu: start.elapsed().saturating_sub(self.waited),
            presented,
            sync_deadline: self.sync_deadline,
        }
    }

    fn render(&mut self, gpu: &mut Gpu, scene: &Scene) -> bool {
        let layers = self.prepare(gpu, scene);

        crate::startup::mark_once("first frame prepared");
        let Some(surface) = self.surface.as_ref() else {
            return false;
        };
        #[cfg(target_os = "macos")]
        let unhosted = if self.shown {
            None
        } else {
            crate::startup::Unhosted::new(surface)
        };
        let acquire = Instant::now();
        let current = surface.get_current_texture();
        self.waited += acquire.elapsed();
        let texture = match current {
            wgpu::CurrentSurfaceTexture::Success(t) => t,
            wgpu::CurrentSurfaceTexture::Timeout
            | wgpu::CurrentSurfaceTexture::Occluded
            | wgpu::CurrentSurfaceTexture::Validation => return false,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Suboptimal(_) => {
                self.configure(gpu);
                return false;
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                #[cfg(target_os = "macos")]
                drop(unhosted);
                if let Some(window) = self.window.clone()
                    && let Ok(surface) = gpu.instance.create_surface(window)
                {
                    self.surface = Some(surface);
                    self.configure(gpu);
                }
                return false;
            }
        };
        let view = texture
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let encoder = self.encode(gpu, scene, &view, layers);
        crate::startup::mark_once("first frame encoded");
        gpu.queue.submit(Some(encoder.finish()));
        let present = Instant::now();
        gpu.queue.present(texture);
        self.waited += present.elapsed();
        #[cfg(target_os = "macos")]
        drop(unhosted);
        self.shown = true;
        crate::startup::mark_once("first frame presented");
        true
    }

    /// Builds the frame's quad, glyph and image instances; returns where
    /// each layer starts in them.
    fn prepare(&mut self, gpu: &mut Gpu, scene: &Scene) -> Layers {
        let m = scene.metrics;
        if self
            .key
            .as_ref()
            .is_none_or(|(km, kf, kl)| *km != m || kf != scene.font_family || *kl != scene.ligatures)
        {
            self.panes.values_mut().for_each(|p| *p = PaneCache::default());
            self.labels.clear();
            self.family = resolve_family(&gpu.font_system, scene.font_family);
            gpu.set_mono_family(&self.family);
            self.baseline =
                shape_probe(&mut gpu.font_system, self.family.as_deref(), m.font_px, m.cell_h).1;
            self.features = features(scene.ligatures);
            self.key = Some((m, scene.font_family.to_string(), scene.ligatures));
        }

        self.frame += 1;
        self.quads.clear();
        self.backdrops.clear();
        self.glyphs.clear();
        self.items.clear();
        self.images.clear();
        self.image_items.clear();
        let screen = [0.0, 0.0, self.config.width as f32, self.config.height as f32];

        self.mark_rect = scene.watermark.and_then(|w| self.place_watermark(gpu, w));
        self.add_prims(gpu, scene.under, screen);
        let pane_quads = self.quads.len();
        for pane in &scene.panes {
            self.add_pane(gpu, scene, pane, screen);
        }
        // IME compositions go above every pane's text, which would
        // otherwise be drawn over them.
        let (preedit_quads, preedit_items) = (self.quads.len(), self.items.len());
        for pane in &scene.panes {
            self.add_preedit(gpu, scene, pane, screen);
        }
        let (over_quads, over_items) = (self.quads.len(), self.items.len());
        self.add_prims(gpu, scene.over, screen);
        // Drawn first, but kept apart until now so the other ranges stay contiguous.
        let backdrop_quads = self.quads.len();
        self.quads.extend_from_slice(&self.backdrops);
        let frame = self.frame;
        self.labels.retain(|_, l| l.used + 1 >= frame);

        // Rasterize glyphs; when the atlas fills up it is emptied (and grown)
        // and everything is placed again.
        for attempt in 0..3 {
            let mut full = None;
            for item in &self.items {
                let Some(s) = shaped_mut(&mut self.panes, &mut self.labels, item.src) else {
                    continue;
                };
                if s.epoch != gpu.atlas.epoch
                    && let Err(f) = s.rasterize(gpu)
                {
                    full = Some(f);
                    if attempt < 2 {
                        break;
                    }
                }
            }
            match full {
                Some(f) if attempt < 2 => gpu.atlas.reset(&gpu.device, f),
                _ => break,
            }
        }
        let (mut preedit_glyphs, mut over_glyphs) = (None, None);
        for (i, item) in self.items.iter().enumerate() {
            if i == preedit_items {
                preedit_glyphs = Some(self.glyphs.len());
            }
            if i == over_items {
                over_glyphs = Some(self.glyphs.len());
            }
            if let Some(s) = shaped(&self.panes, &self.labels, item.src)
                && s.epoch == gpu.atlas.epoch
            {
                s.emit(&mut self.glyphs, item);
            }
        }
        let end = self.glyphs.len();
        let (quad, glyph) = (|b| (b / QUAD_BYTES) as u32, |b| (b / GLYPH_BYTES) as u32);
        Layers {
            pane_quads: quad(pane_quads),
            preedit_quads: quad(preedit_quads),
            over_quads: quad(over_quads),
            backdrop_quads: quad(backdrop_quads),
            quads_end: quad(self.quads.len()),
            preedit_glyphs: glyph(preedit_glyphs.unwrap_or(end)),
            over_glyphs: glyph(over_glyphs.unwrap_or(end)),
            glyphs_end: glyph(end),
        }
    }

    /// Uploads the frame's instances and records drawing it into `view`.
    fn encode(
        &mut self,
        gpu: &Gpu,
        scene: &Scene,
        view: &wgpu::TextureView,
        l: Layers,
    ) -> wgpu::CommandEncoder {
        // Only now that the frame will be submitted: every write is staged
        // in a new GPU buffer that lives until the next submit, and while
        // the window is occluded (a locked screen) there is none.
        upload(gpu, &mut self.quad_buf, &self.quads, "quads");
        upload(gpu, &mut self.glyph_buf, &self.glyphs, "glyphs");
        upload(gpu, &mut self.image_buf, &self.images, "images");
        if let (Some(rect), Some(mark)) = (self.mark_rect, &mut self.mark) {
            mark.place(gpu, rect);
        }
        let [r, g, b, a] = scene.clear.map(f64::from);
        let clear = if self.translucent {
            wgpu::Color { r: r * a, g: g * a, b: b * a, a }
        } else {
            wgpu::Color { r, g, b, a: 1.0 }
        };
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.screen_group, &[]);
            let (quads, glyphs) = (self.quad_buf.as_ref(), self.glyph_buf.as_ref());
            let images = ImageDraws {
                buf: self.image_buf.as_ref(),
                items: &self.image_items,
                panes: &self.panes,
            };
            // Pane backdrops, the watermark, chrome, images under backgrounds, cell
            // backgrounds, images under text, text, images over text. The
            // backdrops go first so the dividers and inactive-pane dimming,
            // which lie inside the pane areas, stay visible over them. The
            // watermark goes under the chrome: a web pane's bands cover it.
            draw_layer(&mut pass, gpu, quads, l.backdrop_quads..l.quads_end, None, 0..0);
            if let (Some(_), Some(mark)) = (self.mark_rect, &self.mark) {
                mark.draw(&mut pass, gpu);
            }
            draw_layer(&mut pass, gpu, quads, 0..l.pane_quads, None, 0..0);
            images.draw(&mut pass, gpu, ImageLayer::BelowBackground);
            draw_layer(&mut pass, gpu, quads, l.pane_quads..l.preedit_quads, None, 0..0);
            images.draw(&mut pass, gpu, ImageLayer::BelowText);
            draw_layer(&mut pass, gpu, None, 0..0, glyphs, 0..l.preedit_glyphs);
            images.draw(&mut pass, gpu, ImageLayer::AboveText);
            draw_layer(
                &mut pass,
                gpu,
                quads,
                l.preedit_quads..l.over_quads,
                glyphs,
                l.preedit_glyphs..l.over_glyphs,
            );
            draw_layer(
                &mut pass,
                gpu,
                quads,
                l.over_quads..l.backdrop_quads,
                glyphs,
                l.over_glyphs..l.glyphs_end,
            );
        }
        encoder
    }

    fn add_prims(&mut self, gpu: &mut Gpu, prims: &[Prim], screen: [f32; 4]) {
        for prim in prims {
            match prim {
                Prim::Quad(q) => push_quad(&mut self.quads, q),
                Prim::Label(l) => self.add_label(gpu, l, screen),
            }
        }
    }

    /// Where the watermark's picture goes this frame, made first if its text
    /// or size changed. `None` when the letters have no ink.
    fn place_watermark(&mut self, gpu: &mut Gpu, w: Watermark) -> Option<[f32; 4]> {
        if self.mark.as_ref().is_none_or(|m| m.text != w.text || m.size != w.size) {
            self.mark = Some(MarkPicture::new(gpu, w.text, w.size));
        }
        let m = self.mark.as_ref()?;
        let tex = m.texture.as_ref()?;
        let (x, y) = ((w.x - tex.ink[0]).round(), (w.y - tex.ink[1]).round());
        Some([x, y, tex.w as f32, tex.h as f32])
    }

    fn add_label(&mut self, gpu: &mut Gpu, l: &Label, screen: [f32; 4]) {
        if l.text.is_empty() {
            return;
        }
        let key = text_key(&l.text, l.font, l.size);
        let family = self.family.as_deref();
        let entry = self.labels.entry(key).or_insert_with(|| {
            let ui = gpu.ui_family.as_deref();
            let buf = label_buffer(&mut gpu.font_system, ui, family, &l.text, l.font, l.size);
            LabelEntry {
                shaped: Shaped::new(buf),
                used: 0,
            }
        });
        entry.used = self.frame;
        let left = l.x.round();
        let top = (l.y - label_line(l.size) / 2.0).round();
        let right = l.max_width.map_or(screen[2], |w| (left + w).floor().min(screen[2]));
        self.items.push(TextItem {
            src: Src::Label(key),
            left,
            top,
            clip: [screen[0], screen[1], right, screen[3]],
            color: l.color,
        });
    }

    fn add_pane(&mut self, gpu: &mut Gpu, scene: &Scene, pane: &PaneView, screen: [f32; 4]) {
        let (m, theme) = (scene.metrics, scene.theme);
        let Some(((ox, oy), clip)) = pane_clip(pane, screen) else {
            return;
        };
        let cache = self.panes.entry(pane.id).or_default();
        let key = SnapKey {
            metrics: m,
            baseline: self.baseline,
            focused: pane.focused,
            link: pane.link,
        };
        {
            let mut guard = pane.term.lock();
            let pt = &mut *guard;
            let now = Instant::now();
            if cache.snap.valid && pt.term.sync_pending(now) {
                // The program is in the middle of a synchronized update:
                // show the previous frame until it ends or times out.
                if let Some(at) = pt.term.sync_deadline() {
                    self.sync_deadline = Some(self.sync_deadline.map_or(at, |d| d.min(at)));
                }
            } else {
                cache.snap.update(&pt.term, theme, key);
                pt.term.reset_damage();
                pt.images.frame(&pt.term, &mut cache.snap.images);
                // Textures of deleted images go as soon as the terminal says so.
                let removed = pt.images.removed_generation();
                if removed != cache.images_removed {
                    cache.images_removed = removed;
                    cache.textures.retain(|uid, _| pt.images.has_uid(*uid));
                }
                // The matches are placed on the rows just copied, and stay
                // with them while a synchronized update holds them.
                cache.snap.matches.clear();
                if let Some(found) = pane.find {
                    match_rects(&pt.term, found, m, &mut cache.snap.matches);
                }
            }
        }
        let snap = &cache.snap;

        // A default background the program changed covers the whole pane,
        // padding included, under its images and cells.
        if snap.bg != theme.bg {
            let a = pane.area;
            let (x0, y0) = (a.x.round().max(screen[0]), a.y.round().max(screen[1]));
            let (x1, y1) = ((a.x + a.w).round().min(screen[2]), (a.y + a.h).round().min(screen[3]));
            let rect = crate::scene::Rect::new(x0, y0, x1 - x0, y1 - y0);
            let fill = snap.bg.map(|v| v as f32 / 255.0);
            push_quad(&mut self.backdrops, &Quad::fill(rect, 0.0, [fill[0], fill[1], fill[2], 1.0]));
        }

        // Cell backgrounds, then search matches, then what is drawn over
        // both: selection, block cursor, decorations and shapes.
        for row in &snap.rows {
            for r in &row.rects {
                push_rect(&mut self.quads, r, (ox, oy), clip);
            }
        }
        // A search closed during a synchronized update takes its matches
        // with it.
        if pane.find.is_some() {
            for r in &snap.matches {
                push_rect(&mut self.quads, r, (ox, oy), clip);
            }
        }
        for row in &snap.rows {
            for r in &row.fore {
                push_rect(&mut self.quads, r, (ox, oy), clip);
            }
        }
        for r in &snap.cursor.0 {
            push_rect(&mut self.quads, r, (ox, oy), clip);
        }

        // Textures are uploaded here, after the lock is released.
        add_images(
            gpu,
            &mut cache.textures,
            pane.id,
            &cache.snap.images.draws,
            (ox, oy),
            m,
            clip,
            self.frame,
            &mut self.images,
            &mut self.image_items,
        );

        // Rows that did not change move over from last frame's map.
        let snap = &cache.snap;
        std::mem::swap(&mut cache.rows, &mut cache.spare);
        let default = Attrs::new()
            .family(family(self.family.as_deref()))
            .font_features(self.features.clone());
        let fg = color_unit(color(theme.fg));
        for (i, row) in snap.rows.iter().enumerate() {
            if row.blank {
                continue;
            }
            let hash = row.hash;
            if !cache.rows.contains_key(&hash) {
                let shaped = cache.spare.remove(&hash).unwrap_or_else(|| {
                    let buf = shape_row(&mut gpu.font_system, row, m, &default);
                    Shaped::row(buf, row.cols.clone(), m.cell_w)
                });
                cache.rows.insert(hash, shaped);
            }
            self.items.push(TextItem {
                src: Src::Row(pane.id, hash),
                left: ox,
                top: oy + i as f32 * m.cell_h,
                clip,
                color: fg,
            });
        }
        cache.spare.clear();
    }

    /// The IME composition at a pane's cursor. Added after every pane so it
    /// is drawn above their text.
    fn add_preedit(&mut self, gpu: &mut Gpu, scene: &Scene, pane: &PaneView, screen: [f32; 4]) {
        let (m, theme) = (scene.metrics, scene.theme);
        let Some(((ox, oy), clip)) = pane_clip(pane, screen) else {
            return;
        };
        let Some(cache) = self.panes.get_mut(&pane.id) else {
            return;
        };
        if let (false, Some((x, y))) = (pane.preedit.is_empty(), cache.snap.cursor_cell) {
            let default = Attrs::new()
                .family(family(self.family.as_deref()))
                .font_features(self.features.clone());
            let (x, y) = (ox + x, oy + y);
            if cache.preedit.is_none() || cache.preedit_text != pane.preedit {
                let mut buf = row_buffer(m);
                let attrs = default.clone().color(color(theme.fg));
                buf.set_text(pane.preedit, &attrs, Shaping::Advanced, None);
                buf.shape_until_scroll(&mut gpu.font_system, false);
                cache.preedit = Some(Shaped::new(buf));
                cache.preedit_text.clear();
                cache.preedit_text.push_str(pane.preedit);
            }
            let width = cache
                .preedit
                .as_ref()
                .map_or(0.0, |p| p.width.ceil())
                .max(m.cell_w);
            let (y1, t) = (y + m.cell_h, line_px(m));
            let bg = cache.snap.bg;
            push_rect(&mut self.quads, &TermRect::new(x, y, x + width, y1, bg), (0.0, 0.0), clip);
            push_rect(&mut self.quads, &TermRect::new(x, y1 - t, x + width, y1, theme.fg), (0.0, 0.0), clip);
            self.items.push(TextItem {
                src: Src::Preedit(pane.id),
                left: x,
                top: y,
                clip,
                color: color_unit(color(theme.fg)),
            });
        }
    }
}

/// Backgrounds of the search matches in view, over the cells' own and under
/// the text: amber, the current match brighter.
fn match_rects(term: &Terminal, found: &crate::find::Highlights, m: CellMetrics, out: &mut Vec<TermRect>) {
    const MATCH: Rgb = [0x6B, 0x55, 0x1C];
    const CURRENT: Rgb = [0xC8, 0x7D, 0x1E];
    let cols = term.cols();
    for y in 0..term.lines() {
        let abs = term.grid().visible_abs(y);
        let (y0, y1) = (y as f32 * m.cell_h, (y + 1) as f32 * m.cell_h);
        for (first, last, current) in found.on_line(abs, cols) {
            let (x0, x1) = (first as f32 * m.cell_w, (last + 1).min(cols) as f32 * m.cell_w);
            out.push(TermRect::new(x0, y0, x1, y1, if current { CURRENT } else { MATCH }));
        }
    }
}

/// A pane's origin (whole pixels) and the part of the screen it may draw
/// in; `None` when that is empty.
fn pane_clip(pane: &PaneView, screen: [f32; 4]) -> Option<((f32, f32), [f32; 4])> {
    let r = pane.rect;
    let (ox, oy) = (r.x.round(), r.y.round());
    let clip = [
        ox.max(screen[0]),
        oy.max(screen[1]),
        (r.x + r.w).round().min(screen[2]),
        (r.y + r.h).round().min(screen[3]),
    ];
    (clip[2] > clip[0] && clip[3] > clip[1]).then_some(((ox, oy), clip))
}

/// Where each layer of a frame starts in its quad and glyph instances.
/// Layers are drawn in order: pane backdrops, chrome under the panes and the
/// panes; IME compositions; chrome over the panes.
#[derive(Clone, Copy, Debug)]
struct Layers {
    pane_quads: u32,
    preedit_quads: u32,
    over_quads: u32,
    /// Pane backdrops come last in the buffer but are drawn first, under
    /// the chrome under the panes (whose dividers and dimming lie inside
    /// the pane areas).
    backdrop_quads: u32,
    quads_end: u32,
    preedit_glyphs: u32,
    over_glyphs: u32,
    glyphs_end: u32,
}

fn draw_layer(
    pass: &mut wgpu::RenderPass,
    gpu: &Gpu,
    quad_buf: Option<&wgpu::Buffer>,
    quads: Range<u32>,
    glyph_buf: Option<&wgpu::Buffer>,
    glyphs: Range<u32>,
) {
    if let (false, Some(buf)) = (quads.is_empty(), quad_buf) {
        pass.set_pipeline(&gpu.quad_pipeline);
        pass.set_vertex_buffer(0, buf.slice(..));
        pass.draw(0..4, quads);
    }
    if let (false, Some(buf)) = (glyphs.is_empty(), glyph_buf) {
        pass.set_pipeline(&gpu.glyph_pipeline);
        pass.set_bind_group(1, &gpu.atlas.bind_group, &[]);
        pass.set_vertex_buffer(0, buf.slice(..));
        pass.draw(0..4, glyphs);
    }
}

/// Image instances of one frame, drawn layer by layer.
struct ImageDraws<'a> {
    buf: Option<&'a wgpu::Buffer>,
    items: &'a [ImageItem],
    panes: &'a HashMap<u64, PaneCache>,
}

impl ImageDraws<'_> {
    fn draw(&self, pass: &mut wgpu::RenderPass, gpu: &Gpu, layer: ImageLayer) {
        let Some(buf) = self.buf else { return };
        let mut bound = false;
        for (i, item) in self.items.iter().enumerate() {
            if item.layer != layer {
                continue;
            }
            let Some(tex) = self.panes.get(&item.pane).and_then(|p| p.textures.get(&item.uid)) else {
                continue;
            };
            if !bound {
                pass.set_pipeline(&gpu.images.pipeline);
                pass.set_vertex_buffer(0, buf.slice(..));
                bound = true;
            }
            pass.set_bind_group(1, &tex.bind_group, &[]);
            pass.draw(0..4, i as u32..i as u32 + 1);
        }
    }
}

/// Adds the pane's image placements: uploads new textures, computes clipped
/// pixel rectangles and texture coordinates.
#[allow(clippy::too_many_arguments)]
fn add_images(
    gpu: &Gpu,
    textures: &mut HashMap<u64, ImageTexture>,
    pane: u64,
    draws: &[ImageDraw],
    (ox, oy): (f32, f32),
    m: CellMetrics,
    clip: [f32; 4],
    frame: u64,
    out: &mut Vec<u8>,
    items: &mut Vec<ImageItem>,
) {
    for d in draws {
        let tex = match textures.entry(d.uid) {
            Entry::Occupied(e) => e.into_mut(),
            Entry::Vacant(e) => {
                let Some(tex) = ImageTexture::new(gpu, d) else { continue };
                e.insert(tex)
            }
        };
        tex.used = frame;
        let [x, y, w, h] = d.dst;
        let x0 = (ox + x * m.cell_w).round();
        let y0 = (oy + y * m.cell_h).round();
        let x1 = (ox + (x + w) * m.cell_w).round();
        let y1 = (oy + (y + h) * m.cell_h).round();
        if x1 <= x0 || y1 <= y0 {
            continue;
        }
        let (iw, ih) = (d.pixels.width as f32, d.pixels.height as f32);
        let [sx, sy, sw, sh] = d.src;
        let (mut u0, mut v0) = (sx / iw, sy / ih);
        let (mut u1, mut v1) = ((sx + sw) / iw, (sy + sh) / ih);
        // Clip to the pane, moving the texture coordinates along.
        let (cx0, cy0) = (x0.max(clip[0]), y0.max(clip[1]));
        let (cx1, cy1) = (x1.min(clip[2]), y1.min(clip[3]));
        if cx1 <= cx0 || cy1 <= cy0 {
            continue;
        }
        let (du, dv) = ((u1 - u0) / (x1 - x0), (v1 - v0) / (y1 - y0));
        u0 += (cx0 - x0) * du;
        u1 -= (x1 - cx1) * du;
        v0 += (cy0 - y0) * dv;
        v1 -= (y1 - cy1) * dv;
        put(out, &[cx0, cy0, cx1 - cx0, cy1 - cy0, u0, v0, u1, v1]);
        items.push(ImageItem {
            layer: d.layer,
            pane,
            uid: d.uid,
        });
    }
    // Keep GPU memory in check: textures not drawn this frame go first.
    let total: usize = textures.values().map(|t| t.bytes).sum();
    if total > TEXTURE_BUDGET {
        textures.retain(|_, t| t.used == frame);
    }
}

/// Writes `data` to the instance buffer in `slot`, growing it geometrically.
fn upload(gpu: &Gpu, slot: &mut Option<wgpu::Buffer>, data: &[u8], label: &str) {
    if data.is_empty() {
        return;
    }
    let needed = data.len() as u64;
    if slot.as_ref().is_none_or(|b| b.size() < needed) {
        *slot = Some(gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: needed.next_power_of_two().max(1 << 16),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }));
    }
    if let Some(buf) = slot {
        gpu.queue.write_buffer(buf, 0, data);
    }
}

fn put(out: &mut Vec<u8>, values: &[f32]) {
    for v in values {
        out.extend_from_slice(&v.to_ne_bytes());
    }
}

fn push_quad(out: &mut Vec<u8>, q: &Quad) {
    let r = q.rect;
    if r.w <= 0.0 || r.h <= 0.0 {
        return;
    }
    let (f, b) = (q.fill, q.border);
    put(out, &[r.x, r.y, r.w, r.h, f[0], f[1], f[2], f[3], b[0], b[1], b[2], b[3]]);
    put(out, &[q.radius, q.border_width, 0.0, 0.0]);
}

/// Opaque rectangle or shape from terminal content, moved by `origin` (whole
/// pixels) and clipped to `clip`. Shapes are dropped unless they fit entirely.
fn push_rect(out: &mut Vec<u8>, r: &TermRect, (ox, oy): (f32, f32), clip: [f32; 4]) {
    let (rx0, ry0, rx1, ry1) = (r.x0 + ox, r.y0 + oy, r.x1 + ox, r.y1 + oy);
    if r.shape != Shape::Rect && (rx0 < clip[0] || ry0 < clip[1] || rx1 > clip[2] || ry1 > clip[3]) {
        return;
    }
    let (x0, y0) = (rx0.max(clip[0]), ry0.max(clip[1]));
    let (x1, y1) = (rx1.min(clip[2]), ry1.min(clip[3]));
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let c = r.color.map(|v| v as f32 / 255.0);
    let (radius, kind) = match r.shape {
        Shape::Rect => (0.0, 0.0),
        Shape::Circle => ((x1 - x0).max(y1 - y0), 0.0),
        Shape::Triangle(dir) => (0.0, 2.0 + dir as u8 as f32),
        // The stroke width goes where the radius would.
        Shape::Chevron(dir, t) => (t as f32, 6.0 + dir as u8 as f32),
        Shape::HalfDisc(dir) => (0.0, 8.0 + dir as u8 as f32),
        Shape::Arc(dir, t) => (t as f32, 10.0 + dir as u8 as f32),
    };
    put(out, &[x0, y0, x1 - x0, y1 - y0, c[0], c[1], c[2], 1.0]);
    put(out, &[0.0, 0.0, 0.0, 0.0, radius, 0.0, kind, 0.0]);
}

/// Separates differently styled cells in a row's text; see `RowSnap::copy`.
const ZWSP: char = '\u{200B}';

/// Font features for terminal text: the font's defaults, or with ligatures
/// (and the contextual alternates most coding fonts build them from) off.
fn features(ligatures: bool) -> FontFeatures {
    let mut f = FontFeatures::new();
    if !ligatures {
        f.disable(FeatureTag::STANDARD_LIGATURES)
            .disable(FeatureTag::CONTEXTUAL_LIGATURES)
            .disable(FeatureTag::CONTEXTUAL_ALTERNATES)
            .disable(FeatureTag::DISCRETIONARY_LIGATURES);
    }
    f
}

fn span_attrs<'a>(s: &Span, default: &Attrs<'a>) -> Attrs<'a> {
    let mut attrs = default.clone().color(color(s.fg));
    if s.bold {
        attrs = attrs.weight(Weight::BOLD);
    }
    if s.italic {
        attrs = attrs.style(Style::Italic);
    }
    attrs
}

/// Thickness of thin lines (underline, beam cursor, light box strokes).
fn line_px(m: CellMetrics) -> f32 {
    (m.font_px / 12.0).round().max(1.0)
}

fn color(c: Rgb) -> Color {
    Color::rgb(c[0], c[1], c[2])
}

/// Surface colors are written as-is: the surface is not sRGB-encoded.
fn color_unit(c: Color) -> Rgba {
    c.as_rgba().map(|v| v as f32 / 255.0)
}

fn dim(c: Rgb) -> Rgb {
    c.map(|v| (v as u16 * 2 / 3) as u8)
}

struct TermRect {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    color: Rgb,
    shape: Shape,
}

impl TermRect {
    fn new(x0: f32, y0: f32, x1: f32, y1: f32, color: Rgb) -> Self {
        Self {
            x0,
            y0,
            x1,
            y1,
            color,
            shape: Shape::Rect,
        }
    }
}

/// What a `TermRect` fills: the whole rectangle or a shape inscribed in it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Rect,
    Circle,
    Triangle(Dir),
    /// Powerline separators pointing right or left: an open chevron
    /// (stroke width in pixels), a half disc whose flat side is the cell
    /// edge, and the outline of that half disc.
    Chevron(Dir, u8),
    HalfDisc(Dir),
    Arc(Dir, u8),
}

/// Direction a triangle points to; the order matches the quad shader's kinds.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Dir {
    Right,
    Left,
    Up,
    Down,
}

/// Rectangles snapped to whole pixels so neighbouring cells leave no seams.
#[derive(Default)]
struct Rects(Vec<TermRect>);

impl Rects {
    fn push(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, color: Rgb) {
        self.push_shape(x0, y0, x1, y1, color, Shape::Rect);
    }

    fn push_shape(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, color: Rgb, shape: Shape) {
        let (x0, y0, x1, y1) = (x0.round(), y0.round(), x1.round(), y1.round());
        if x1 > x0 && y1 > y0 {
            self.0.push(TermRect {
                x0,
                y0,
                x1,
                y1,
                color,
                shape,
            });
        }
    }

    fn outline(&mut self, x: f32, y: f32, w: f32, h: f32, t: f32, color: Rgb) {
        self.push(x, y, x + w, y + t, color);
        self.push(x, y + h - t, x + w, y + h, color);
        self.push(x, y, x + t, y + h, color);
        self.push(x + w - t, y, x + w, y + h, color);
    }
}

/// A run of `RowSnap::text` with one style.
struct Span {
    start: usize,
    end: usize,
    fg: Rgb,
    bold: bool,
    italic: bool,
}

/// What a pane's snapshot depends on besides the terminal: when it changes,
/// every row is copied out again.
#[derive(Clone, Copy, PartialEq)]
struct SnapKey {
    metrics: CellMetrics,
    baseline: f32,
    focused: bool,
    /// The hovered link's first and last cell, underlined.
    link: Option<(Point, Point)>,
}

/// One viewport row, copied out under the terminal lock. Kept from frame to
/// frame and refreshed only when the terminal reports the row as damaged.
/// Coordinates are relative to the pane's top-left pixel.
#[derive(Default)]
struct RowSnap {
    text: String,
    /// Cell column of each byte of `text`.
    cols: Vec<u16>,
    spans: Vec<Span>,
    /// The cells' own backgrounds: drawn first, under search matches.
    rects: Vec<TermRect>,
    /// What is drawn over the backgrounds and the search matches: the
    /// selection, the block cursor, decorations and box-drawing shapes.
    fore: Vec<TermRect>,
    /// Key of the shaped text in `PaneCache::rows`.
    hash: u64,
    /// Nothing to shape: only spaces.
    blank: bool,
}

/// A pane's visible grid. The vectors are reused, so a frame that copies
/// rows does not allocate once they have grown to size.
#[derive(Default)]
struct PaneSnap {
    /// False until the first copy, and after anything that makes the cached
    /// rows unusable.
    valid: bool,
    key: Option<SnapKey>,
    cols: usize,
    rows: Vec<RowSnap>,
    /// Drawn after the rows' rects.
    cursor: Rects,
    /// Top-left pixel of the cursor cell when it is in view.
    cursor_cell: Option<(f32, f32)>,
    /// The terminal's default background (the theme's unless the program
    /// changed it with OSC 11).
    bg: Rgb,
    /// Images in view.
    images: ImageFrame,
    /// Backgrounds of the search matches on these rows.
    matches: Vec<TermRect>,
}

/// Everything about the cursor a row copy needs.
struct CursorDraw {
    /// Viewport row and column, if the cursor is in view.
    at: Option<(usize, usize)>,
    shape: CursorShape,
    color: Rgb,
}

impl PaneSnap {
    /// Copies the rows that changed since the last copy (all of them when
    /// `key` changed or the terminal says so).
    fn update(&mut self, term: &Terminal, theme: &Theme, key: SnapKey) {
        let lines = term.lines();
        let bg = term.palette().background().to_array();
        let full = !self.valid
            || self.key != Some(key)
            || self.bg != bg
            || self.rows.len() != lines
            || self.cols != term.cols();
        self.valid = true;
        self.bg = bg;
        self.key = Some(key);
        self.cols = term.cols();
        self.rows.resize_with(lines, RowSnap::default);

        let palette = term.palette();
        let offset = term.display_offset() as i32;
        let cursor = term.cursor();
        let row = cursor.line as i32 + offset;
        let at = (0..lines as i32).contains(&row).then_some((row as usize, cursor.col));
        let shape = if at.is_none() {
            CursorShape::Hidden
        } else if !key.focused && cursor.shape != CursorShape::Hidden {
            CursorShape::HollowBlock
        } else {
            cursor.shape
        };
        let cur = CursorDraw {
            at,
            shape,
            color: palette.cursor().map_or(theme.cursor, |c| c.to_array()),
        };
        // The cursor's rows (old and new) are always among the damaged ones,
        // so its shapes are made again below.
        self.cursor.0.clear();
        self.cursor_cell = None;

        let (cursor, cell) = (&mut self.cursor, &mut self.cursor_cell);
        match term.damage() {
            Damage::Rows(damaged) if !full => {
                for y in damaged {
                    self.rows[y].copy(term, y, theme, key, &cur, cursor, cell);
                }
            }
            _ => {
                for (y, row) in self.rows.iter_mut().enumerate() {
                    row.copy(term, y, theme, key, &cur, cursor, cell);
                }
            }
        }
    }
}

impl RowSnap {
    /// Copies viewport row `y`.
    #[allow(clippy::too_many_arguments)]
    fn copy(
        &mut self,
        term: &Terminal,
        y: usize,
        theme: &Theme,
        key: SnapKey,
        cur: &CursorDraw,
        cursor: &mut Rects,
        cursor_cell: &mut Option<(f32, f32)>,
    ) {
        self.text.clear();
        self.cols.clear();
        self.spans.clear();
        self.rects.clear();
        self.fore.clear();
        let m = key.metrics;
        let t = line_px(m);
        let baseline = key.baseline;
        let palette = term.palette();
        // Cells in the default background draw nothing: the pane's
        // backdrop (or the glass) shows.
        let default_bg = palette.background().to_array();
        let selection = term.selection_range();
        let line = y as i32 - term.display_offset() as i32;
        let row: &Row = term.viewport_row(y);
        let mut rects = Rects(std::mem::take(&mut self.rects));
        let mut fore = Rects(std::mem::take(&mut self.fore));
        let py = y as f32 * m.cell_h;
        // A cursor on the right half of a wide character (CUB after it, or
        // CUP to that column) is drawn on the character's first column.
        let cursor_col = cur.at.filter(|&(cy, _)| cy == y).map(|(_, cx)| {
            let spacer = row
                .cells()
                .get(cx)
                .is_some_and(|c| c.flags.contains(Flags::WIDE_SPACER));
            if spacer && cx > 0 { cx - 1 } else { cx }
        });

        for (x, cell) in row.cells().iter().enumerate() {
            let flags = cell.flags;
            if flags.contains(Flags::WIDE_SPACER) {
                continue;
            }
            let px = x as f32 * m.cell_w;
            let cw = if flags.contains(Flags::WIDE) {
                2.0 * m.cell_w
            } else {
                m.cell_w
            };

            let mut fg = palette.resolve(cell.fg, true).to_array();
            let mut bg = palette.resolve(cell.bg, false).to_array();
            if flags.contains(Flags::DIM) {
                fg = dim(fg);
            }
            if flags.contains(Flags::INVERSE) {
                std::mem::swap(&mut fg, &mut bg);
            }
            if bg != default_bg {
                rects.push(px, py, px + cw, py + m.cell_h, bg);
            }
            // The selection and the block cursor fill the cell over any
            // search match; the cell's own background stays under it.
            let mut over = None;
            if selection.is_some_and(|s| s.contains(Point::new(line, x))) {
                over = Some(theme.selection);
            }
            if cursor_col == Some(x) {
                *cursor_cell = Some((px, py));
                match cur.shape {
                    CursorShape::Block => (fg, over) = (default_bg, Some(cur.color)),
                    CursorShape::Beam => cursor.push(px, py, px + t, py + m.cell_h, cur.color),
                    CursorShape::Underline => {
                        cursor.push(px, py + m.cell_h - t, px + cw, py + m.cell_h, cur.color)
                    }
                    CursorShape::HollowBlock => cursor.outline(px, py, cw, m.cell_h, t, cur.color),
                    CursorShape::Hidden => {}
                }
            }
            if let Some(fill) = over {
                fore.push(px, py, px + cw, py + m.cell_h, fill);
            }
            let in_link = key
                .link
                .is_some_and(|(a, b)| (a..=b).contains(&Point::new(line, x)));
            if flags.underline() != UnderlineStyle::None || in_link {
                let uy = (baseline + t).min(m.cell_h - t);
                fore.push(px, py + uy, px + cw, py + uy + t, fg);
            }
            if flags.contains(Flags::STRIKE) {
                let sy = baseline - m.font_px * 0.3;
                fore.push(px, py + sy, px + cw, py + sy + t, fg);
            }

            let start = self.text.len();
            let marks = row.zerowidth(x);
            // A literal tab can be stored in the first cell of a tab stop.
            // Image placeholder cells show a slice of an image (drawn from
            // the pane's image draws), never their private-use glyph or
            // diacritics. A paragraph separator would start a second line
            // in the row's one-line buffer.
            if flags.intersects(Flags::HIDDEN | Flags::LEADING_SPACER)
                || cell.ch.is_control()
                || breaks_paragraph(cell.ch)
                || cell.ch == PLACEHOLDER
                || box_rects(&mut fore, cell.ch, px, py, m, fg)
                || (marks.is_empty() && media_shape(&mut fore, cell.ch, px, py, m, fg))
            {
                self.text.push(' ');
            } else {
                self.text.push(cell.ch);
                self.text.extend(marks.iter().filter(|&&c| !breaks_paragraph(c)));
            }

            let end = self.text.len();
            let col = u16::try_from(x).unwrap_or(u16::MAX);
            self.cols.resize(end, col);
            let space = &self.text[start..] == " ";
            let (bold, italic) = (flags.contains(Flags::BOLD), flags.contains(Flags::ITALIC));
            match self.spans.last_mut() {
                Some(s) if space || (s.fg, s.bold, s.italic) == (fg, bold, italic) => s.end = end,
                last => {
                    // The shaper joins runs that differ only in colour, so a
                    // ligature could span two styles (or the block cursor).
                    // A zero-width space between them makes them separate words.
                    let end = if last.is_some() && !self.text[..start].ends_with(' ') {
                        self.text.insert(start, ZWSP);
                        self.cols.resize(self.text.len(), col);
                        self.text.len()
                    } else {
                        end
                    };
                    self.spans.push(Span {
                        start,
                        end,
                        fg,
                        bold,
                        italic,
                    });
                }
            }
        }
        self.rects = rects.0;
        self.fore = fore.0;
        self.blank =self.text.trim_start_matches(' ').is_empty();
        let mut hasher = DefaultHasher::new();
        for s in &self.spans {
            (&self.text[s.start..s.end], s.fg, s.bold, s.italic).hash(&mut hasher);
        }
        self.hash = hasher.finish();
    }
}

/// Characters of bidi class B (paragraph separators), at which the shaper
/// ends a line. The VT handles the C0 and C1 ones as controls, so only
/// U+2029 can be stored in a cell; the rest are listed for completeness.
/// U+2028 LINE SEPARATOR is whitespace to the shaper and needs nothing.
fn breaks_paragraph(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{1C}'..='\u{1E}' | '\u{85}' | '\u{2029}')
}

/// Draws the media control symbols U+23F4..=U+23FA as plain shapes the size of
/// a monospace "●", instead of the framed "button" glyphs fallback fonts have.
/// Returns false for other chars.
fn media_shape(rects: &mut Rects, c: char, x: f32, y: f32, m: CellMetrics, color: Rgb) -> bool {
    let (w, h) = (m.cell_w, m.cell_h);
    // A whole number of pixels so the shape is symmetric and crisp.
    let d = (w.min(h) * 0.9).round().max(3.0);
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let centered = |sw: f32, sh: f32| {
        let (x0, y0) = ((cx - sw / 2.0).round(), (cy - sh / 2.0).round());
        (x0, y0, x0 + sw, y0 + sh)
    };
    let side = (d * 0.84).round();
    let narrow = (d * 0.87).round();
    let mut triangle = |dir: Dir| {
        let (sw, sh) = match dir {
            Dir::Right | Dir::Left => (narrow, d),
            Dir::Up | Dir::Down => (d, narrow),
        };
        let (x0, y0, x1, y1) = centered(sw, sh);
        rects.push_shape(x0, y0, x1, y1, color, Shape::Triangle(dir));
    };
    match c {
        '\u{23F4}' => triangle(Dir::Left),
        '\u{23F5}' => triangle(Dir::Right),
        '\u{23F6}' => triangle(Dir::Up),
        '\u{23F7}' => triangle(Dir::Down),
        '\u{23F8}' => {
            let (x0, y0, x1, y1) = centered(side, side);
            let bar = (side * 0.34).round();
            rects.push(x0, y0, x0 + bar, y1, color);
            rects.push(x1 - bar, y0, x1, y1, color);
        }
        '\u{23F9}' => {
            let (x0, y0, x1, y1) = centered(side, side);
            rects.push(x0, y0, x1, y1, color);
        }
        '\u{23FA}' => {
            let (x0, y0, x1, y1) = centered(d, d);
            rects.push_shape(x0, y0, x1, y1, color, Shape::Circle);
        }
        _ => return false,
    }
    true
}

/// Arm weights (left, right, up, down) for U+2500..=U+254B: 0 none, 1 light, 2 heavy.
/// Dashed lines (U+2504..=U+250B) are left to the font.
const BOX: &str = "\
1100 2200 0011 0022 0000 0000 0000 0000 0000 0000 0000 0000 0101 0201 0102 0202 \
1001 2001 1002 2002 0110 0210 0120 0220 1010 2010 1020 2020 0111 0211 0121 0112 \
0122 0221 0212 0222 1011 2011 1021 1012 1022 2021 2012 2022 1101 2101 1201 2201 \
1102 2102 1202 2202 1110 2110 1210 2210 1120 2120 1220 2220 1111 2111 1211 2211 \
1121 1112 1122 2121 1221 2112 1212 2221 2212 2122 1222 2222";

/// Same for the rounded corners U+256D..=U+2570 and half lines U+2574..=U+257B.
const ARCS: &str = "0101 1001 1010 0110";
const HALVES: &str = "1000 0010 0100 0001 2000 0020 0200 0002";

fn arms(c: char) -> Option<[u8; 4]> {
    let (table, i) = match c as u32 {
        n @ 0x2500..=0x254B => (BOX, n - 0x2500),
        n @ 0x256D..=0x2570 => (ARCS, n - 0x256D),
        n @ 0x2574..=0x257B => (HALVES, n - 0x2574),
        _ => return None,
    };
    let i = i as usize * 5;
    let a: [u8; 4] = table.as_bytes()[i..i + 4].try_into().ok()?;
    let a = a.map(|b| b - b'0');
    (a != [0; 4]).then_some(a)
}

/// Draws box-drawing and block characters as rectangles, and the Powerline
/// separators U+E0B0..=U+E0B7 as shapes filling the cell (fonts without
/// them would otherwise fall back to unrelated private-use glyphs). Returns
/// false for other chars.
fn box_rects(rects: &mut Rects, c: char, x: f32, y: f32, m: CellMetrics, color: Rgb) -> bool {
    let (w, h) = (m.cell_w, m.cell_h);
    let (hw, hh) = ((w / 2.0).round(), (h / 2.0).round());
    let stroke = line_px(m) as u8;
    let mut cell = |shape| rects.push_shape(x, y, x + w, y + h, color, shape);
    match c {
        '\u{E0B0}' => cell(Shape::Triangle(Dir::Right)),
        '\u{E0B1}' => cell(Shape::Chevron(Dir::Right, stroke)),
        '\u{E0B2}' => cell(Shape::Triangle(Dir::Left)),
        '\u{E0B3}' => cell(Shape::Chevron(Dir::Left, stroke)),
        '\u{E0B4}' => cell(Shape::HalfDisc(Dir::Right)),
        '\u{E0B5}' => cell(Shape::Arc(Dir::Right, stroke)),
        '\u{E0B6}' => cell(Shape::HalfDisc(Dir::Left)),
        '\u{E0B7}' => cell(Shape::Arc(Dir::Left, stroke)),
        '\u{2580}' => rects.push(x, y, x + w, y + hh, color),
        '\u{2584}' => rects.push(x, y + hh, x + w, y + h, color),
        '\u{2588}' => rects.push(x, y, x + w, y + h, color),
        '\u{258C}' => rects.push(x, y, x + hw, y + h, color),
        '\u{2590}' => rects.push(x + hw, y, x + w, y + h, color),
        _ => {
            let Some([l, r, u, d]) = arms(c) else {
                return false;
            };
            let light = line_px(m);
            let thick = |weight: u8| weight as f32 * light;
            // The center square spans the thickest arm so corners and tees close.
            let big = thick(l.max(r).max(u).max(d));
            let (cx, cy) = (x + (w / 2.0).floor(), y + (h / 2.0).floor());
            let (bx, by) = (cx - (big / 2.0).floor(), cy - (big / 2.0).floor());
            let hline = |rects: &mut Rects, weight: u8, x0: f32, x1: f32| {
                let t = thick(weight);
                let y0 = cy - (t / 2.0).floor();
                rects.push(x0, y0, x1, y0 + t, color);
            };
            let vline = |rects: &mut Rects, weight: u8, y0: f32, y1: f32| {
                let t = thick(weight);
                let x0 = cx - (t / 2.0).floor();
                rects.push(x0, y0, x0 + t, y1, color);
            };
            hline(rects, l, x, bx + big);
            hline(rects, r, bx, x + w);
            vline(rects, u, y, by + big);
            vline(rects, d, by, y + h);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::scene::Rect;
    use crate::terminal::{PaneTerm, SharedTerm};

    impl Surface {
        /// A surface that draws into textures instead of a window.
        fn offscreen(gpu: &Gpu, width: u32, height: u32) -> Self {
            let config = wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                format: FORMAT,
                width,
                height,
                present_mode: wgpu::PresentMode::Fifo,
                alpha_mode: wgpu::CompositeAlphaMode::PreMultiplied,
                view_formats: vec![],
                desired_maximum_frame_latency: 2,
                color_space: wgpu::SurfaceColorSpace::Auto,
            };
            Self::build(gpu, None, None, config, true)
        }

        /// Draws `scene` as `draw` does and reads the frame back: premultiplied
        /// RGBA, row by row.
        fn pixels(&mut self, gpu: &mut Gpu, scene: &Scene) -> Pixels {
            let layers = self.prepare(gpu, scene);
            let (w, h) = (self.config.width, self.config.height);
            let size = wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 };
            let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let view = texture.create_view(&Default::default());
            let mut encoder = self.encode(gpu, scene, &view, layers);
            let row = (w * 4).div_ceil(256) * 256;
            let buf = gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: u64::from(row * h),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            encoder.copy_texture_to_buffer(
                texture.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &buf,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(row),
                        rows_per_image: None,
                    },
                },
                size,
            );
            gpu.queue.submit(Some(encoder.finish()));
            buf.slice(..).map_async(wgpu::MapMode::Read, |r| r.expect("map"));
            gpu.device.poll(wgpu::PollType::wait_indefinitely()).expect("poll");
            let data = buf.slice(..).get_mapped_range().expect("mapped");
            let mut px = Vec::with_capacity((w * h) as usize);
            for y in 0..h {
                let line = &data[(y * row) as usize..][..(w * 4) as usize];
                px.extend(line.as_chunks::<4>().0.iter().map(|p| [p[2], p[1], p[0], p[3]]));
            }
            Pixels { w, h, px }
        }
    }

    struct Pixels {
        w: u32,
        h: u32,
        px: Vec<[u8; 4]>,
    }

    impl Pixels {
        fn at(&self, x: u32, y: u32) -> [u8; 4] {
            self.px[(y * self.w + x) as usize]
        }

        /// Pixels in `x0..x1`, `y0..y1` (clamped to the frame).
        fn area(&self, x0: f32, y0: f32, x1: f32, y1: f32) -> impl Iterator<Item = [u8; 4]> + '_ {
            let (x0, y0) = (x0.max(0.0) as u32, y0.max(0.0) as u32);
            let (x1, y1) = ((x1 as u32).min(self.w), (y1 as u32).min(self.h));
            (y0..y1).flat_map(move |y| (x0..x1).map(move |x| self.at(x, y)))
        }
    }

    fn headless_gpu() -> Gpu {
        Gpu::assemble(GpuCore::new(None), crate::startup::load_fonts())
    }

    /// A pane's terminal with `text` fed to it. The PTY (running `cat`,
    /// never written to) only provides the reply channel.
    fn pane_term(cols: usize, lines: usize, theme: &Theme, text: &str) -> (nyx_pty::Pty, SharedTerm) {
        let size = nyx_pty::WindowSize::new(cols as u16, lines as u16);
        let pty = nyx_pty::Pty::spawn(&nyx_pty::Command::new("/bin/cat"), size, Default::default())
            .expect("pty");
        let config = nyx_vt::Config::default();
        let mut pt = PaneTerm::new(cols, lines, config, theme, 1 << 20, Arc::new(|| {}), pty.writer());
        pt.term.advance(text.as_bytes());
        (pty, nyx_pty::TermLock::new(pt))
    }

    fn scene<'a>(
        theme: &'a Theme,
        m: CellMetrics,
        term: &'a SharedTerm,
        (rect, area): (Rect, Rect),
        preedit: &'a str,
    ) -> Scene<'a> {
        let [r, g, b] = theme.bg.map(|v| v as f32 / 255.0);
        Scene {
            clear: [r, g, b, 0.5],
            watermark: None,
            under: &[],
            panes: vec![PaneView { id: 1, term, rect, area, focused: true, preedit, link: None, find: None }],
            over: &[],
            theme,
            font_family: "Menlo",
            ligatures: true,
            metrics: m,
        }
    }

    fn reddish(p: [u8; 4]) -> bool {
        p[0] > 96 && p[1] < 48 && p[2] < 48
    }

    /// Powerline separators drawn as shapes fill their cell exactly, at
    /// any cell size, and stay inside it.
    #[test]
    fn powerline_separators_fill_their_cells() {
        let mut gpu = headless_gpu();
        let mut theme = crate::config::Colors::default().theme();
        theme.bg = [0, 0, 0];
        let seps: Vec<char> = ('\u{E0B0}'..='\u{E0B7}').collect();
        // Separators on odd columns, in pure green: coverage is the green channel.
        let text: String = seps.iter().map(|c| format!(" {c}")).collect();
        let text = format!("\x1b[?25l\x1b[38;2;0;255;0m{text}");
        for (pt, scale) in [(11.0, 1.0), (13.0, 2.0), (20.0, 2.0)] {
            let m = CellMetrics::new(&mut gpu, "Menlo", pt, scale);
            let (_pty, term) = pane_term(20, 1, &theme, &text);
            let (w, h) = ((m.cell_w * 20.0) as u32, m.cell_h.ceil() as u32);
            let mut surface = Surface::offscreen(&gpu, w, h);
            let rect = Rect::new(0.0, 0.0, w as f32, h as f32);
            let px = surface.pixels(&mut gpu, &scene(&theme, m, &term, (rect, rect), ""));
            let (cw, ch) = (m.cell_w as u32, m.cell_h.round() as u32);
            let cov = |x: u32, y: u32| px.at(x, y)[1] as f32 / 255.0;
            for (i, &c) in seps.iter().enumerate() {
                let x0 = (2 * i as u32 + 1) * cw;
                let what = format!("U+{:X} at {pt}pt x{scale} ({cw}x{ch} cell)", c as u32);
                // Mirror the left-pointing ones.
                let left = (c as u32) & 2 != 0;
                let at = |x: u32, y: u32| cov(if left { x0 + cw - 1 - x } else { x0 + x }, y);
                let area: f32 = (0..ch).flat_map(|y| (0..cw).map(move |x| (x, y))).map(|(x, y)| at(x, y)).sum::<f32>()
                    / (cw * ch) as f32;
                let mid = ch / 2;
                // Nothing spills into the blank cells either side.
                let spill = (0..ch).map(|y| cov(x0 - 1, y).max(cov(x0 + cw, y))).fold(0.0, f32::max);
                assert!(spill < 0.05, "{what}: spills {spill}");
                // The empty corners at the pointed side.
                assert!(at(cw - 1, 0) < 0.1 && at(cw - 1, ch - 1) < 0.1, "{what}: corner filled");
                match c as u32 & !2 {
                    // Solid triangle: the flat side runs the cell's full
                    // height and the tip reaches the far edge.
                    0xE0B0 => {
                        // (The slanted edges start at its corners.)
                        assert!((1..ch - 1).all(|y| at(0, y) > 0.9), "{what}: flat side not full height");
                        assert!(at(0, 0) > 0.4 && at(0, ch - 1) > 0.4, "{what}: corners");
                        assert!(at(cw - 1, mid) > 0.4, "{what}: tip short of the edge");
                        assert!((area - 0.5).abs() < 0.06, "{what}: area {area}");
                    }
                    // Chevron: a stroke from the corners to the tip, open inside.
                    0xE0B1 => {
                        assert!(at(0, 0) > 0.4 && at(0, ch - 1) > 0.4, "{what}: ends");
                        assert!(at(cw - 1, mid) > 0.4, "{what}: tip");
                        assert!(at(0, mid) < 0.1, "{what}: filled");
                        assert!(area > 0.04 && area < 0.35, "{what}: area {area}");
                    }
                    // Half disc: full height on the flat side, reaching the far edge.
                    0xE0B4 => {
                        assert!(at(0, 1) > 0.5 && at(0, ch - 2) > 0.5, "{what}: flat side");
                        assert!(at(cw - 1, mid) > 0.4, "{what}: short of the edge");
                        let disc = std::f32::consts::FRAC_PI_4;
                        assert!((area - disc).abs() < 0.08, "{what}: area {area}");
                    }
                    // Arc: the outline of that half disc.
                    _ => {
                        assert!(at(cw - 1, mid) > 0.4, "{what}: short of the edge");
                        assert!(at(0, mid) < 0.1 && at(cw / 2, mid) < 0.1, "{what}: filled");
                        assert!(area > 0.04 && area < 0.35, "{what}: area {area}");
                    }
                }
            }
        }
    }

    /// A default background set with OSC 11 covers the whole pane: cells,
    /// padding and the strip right of the grid, all opaque. Without it, the
    /// same places let the glass through.
    #[test]
    fn changed_default_background_covers_the_pane() {
        let mut gpu = headless_gpu();
        let m = CellMetrics::new(&mut gpu, "Menlo", 14.0, 2.0);
        let theme = crate::config::Colors::default().theme();
        let (w, h) = (400, (m.cell_h * 4.0) as u32 + 40);
        let area = Rect::new(0.0, 0.0, w as f32, h as f32);
        // The grid, inset by the padding, is narrower than its rect.
        let rect = area.inset(20.0);
        let blue = [0x20, 0x40, 0xc0];
        let old = theme.bg;
        // Hidden cursor; two cells explicitly in the old default colour.
        let cells = format!("\x1b[?25l\x1b[48;2;{};{};{}m  \x1b[0m", old[0], old[1], old[2]);
        for osc in [true, false] {
            let text = if osc { format!("\x1b]11;rgb:20/40/c0\x07{cells}") } else { cells.clone() };
            let (_pty, term) = pane_term(10, 4, &theme, &text);
            let mut surface = Surface::offscreen(&gpu, w, h);
            let px = surface.pixels(&mut gpu, &scene(&theme, m, &term, (rect, area), ""));
            let x2 = 20.0 + 2.0 * m.cell_w;
            let old_cells = |x: u32, y: u32| (x as f32) >= 20.0 && (x as f32) < x2 && (y as f32) >= 20.0 && (y as f32) < 20.0 + m.cell_h;
            for y in 0..h {
                for x in 0..w {
                    let p = px.at(x, y);
                    if old_cells(x, y) {
                        // Opaque old default only where it is no longer the default.
                        let want = if osc { [old[0], old[1], old[2], 255] } else { p };
                        assert_eq!(p, want, "({x}, {y})");
                    } else if osc {
                        assert_eq!(p, [blue[0], blue[1], blue[2], 255], "OSC 11: ({x}, {y})");
                    } else {
                        assert!(p[3] < 200, "glass covered at ({x}, {y}): {p:?}");
                    }
                }
            }
        }
    }

    /// Chrome under the panes that lies inside a pane (a split divider,
    /// inactive-pane dimming) stays visible over a backdrop set with OSC 11.
    #[test]
    fn pane_chrome_is_drawn_over_the_backdrop() {
        let mut gpu = headless_gpu();
        let m = CellMetrics::new(&mut gpu, "Menlo", 14.0, 2.0);
        let theme = crate::config::Colors::default().theme();
        let (w, h) = (200, (m.cell_h * 2.0) as u32);
        let area = Rect::new(0.0, 0.0, w as f32, h as f32);
        let divider = Rect::new(w as f32 - 2.0, 0.0, 2.0, h as f32);
        let under = [
            Prim::Quad(Quad::fill(area, 0.0, [0.0, 0.0, 0.0, 0.5])),
            Prim::Quad(Quad::fill(divider, 0.0, [1.0, 1.0, 1.0, 1.0])),
        ];
        let (_pty, term) = pane_term(10, 2, &theme, "\x1b[?25l\x1b]11;rgb:20/40/c0\x07");
        let mut surface = Surface::offscreen(&gpu, w, h);
        let mut sc = scene(&theme, m, &term, (area, area), "");
        sc.under = &under;
        let px = surface.pixels(&mut gpu, &sc);
        // Dimmed blue inside, white on the divider.
        let p = px.at(w / 2, h - 2);
        assert!(p[2] > 64 && p[2] < 0xc0 - 32 && p[3] == 255, "not dimmed: {p:?}");
        assert_eq!(px.at(w - 1, h / 2), [255, 255, 255, 255], "divider hidden");
    }

    /// A search match fills its cells over their own backgrounds but under
    /// what is drawn on them: box-drawing lines, underlines, the block
    /// cursor and the selection all stay visible.
    #[test]
    fn search_matches_are_drawn_under_shapes_cursor_and_selection() {
        let mut gpu = headless_gpu();
        let m = CellMetrics::new(&mut gpu, "Menlo", 14.0, 2.0);
        let mut theme = crate::config::Colors::default().theme();
        theme.bg = [0, 0, 0];
        // Cells: 0 `─`, 1 `│`, 2 an underlined space, 3 a red space, 5 the
        // block cursor, 6..8 selected; all of 0..8 in one match. Shapes and
        // underline in pure green.
        let text = "\x1b[2 q\x1b[38;2;0;255;0m─│\x1b[4m \x1b[24;48;2;255;0;0m \x1b[0m\r\x1b[5C";
        let (_pty, term) = pane_term(10, 1, &theme, text);
        {
            let mut pt = term.lock();
            let t = &mut pt.term;
            t.start_selection(nyx_vt::SelectionKind::Simple, Point::new(0, 6), nyx_vt::Side::Left);
            t.update_selection(Point::new(0, 7), nyx_vt::Side::Right);
        }
        let abs = term.lock().term.abs_line(0);
        let found = crate::find::Highlights {
            matches: vec![crate::find::Match { start: (abs, 0), end: (abs, 8) }],
            current: None,
        };
        let (cw, ch) = (m.cell_w, m.cell_h);
        let (w, h) = ((cw * 10.0) as u32, ch.ceil() as u32);
        let rect = Rect::new(0.0, 0.0, w as f32, h as f32);
        let mut surface = Surface::offscreen(&gpu, w, h);
        let mut sc = scene(&theme, m, &term, (rect, rect), "");
        sc.panes[0].find = Some(&found);
        let px = surface.pixels(&mut gpu, &sc);
        let cell = |x: usize| px.area(x as f32 * cw + 1.0, 0.0, (x + 1) as f32 * cw - 1.0, ch).collect::<Vec<_>>();
        let green = |p: &[u8; 4]| p[1] > 200 && p[0] < 64;
        let amber = |p: &[u8; 4]| p[0] == 0x6B && p[1] == 0x55 && p[2] == 0x1C;
        let near = |p: &[u8; 4], c: Rgb| (0..3).all(|i| p[i].abs_diff(c[i]) <= 2);
        for x in [0, 1, 2] {
            let c = cell(x);
            assert!(c.iter().any(green), "cell {x}: line or underline hidden by the match");
            assert!(c.iter().any(amber), "cell {x}: no match fill");
        }
        // The match covers the cell's own background.
        assert!(cell(3).iter().all(amber), "cell 3: {:?}", cell(3)[0]);
        assert!(cell(5).iter().all(|p| near(p, theme.cursor)), "cursor hidden: {:?}", cell(5)[0]);
        for x in [6, 7] {
            assert!(cell(x).iter().all(|p| near(p, theme.selection)), "cell {x}: selection holed: {:?}", cell(x)[0]);
        }
        assert!(cell(4).iter().all(amber) && !cell(9).iter().any(amber));
    }

    /// During a synchronized update the rows of the frame before it are
    /// drawn, and so are that frame's search highlights: matches found in
    /// the new text would land on rows that still show the old.
    #[test]
    fn search_highlights_stay_with_the_rows_during_a_synchronized_update() {
        let mut gpu = headless_gpu();
        let m = CellMetrics::new(&mut gpu, "Menlo", 14.0, 2.0);
        let mut theme = crate::config::Colors::default().theme();
        theme.bg = [0, 0, 0];
        let size = nyx_pty::WindowSize::new(10, 3);
        let pty = nyx_pty::Pty::spawn(&nyx_pty::Command::new("/bin/cat"), size, Default::default()).expect("pty");
        let config = nyx_vt::Config { sync_timeout: std::time::Duration::from_secs(600), ..Default::default() };
        let mut pt = PaneTerm::new(10, 3, config, &theme, 1 << 20, Arc::new(|| {}), pty.writer());
        pt.term.advance(b"\x1b[?25lneedle\r\nb\r\nc");
        let term = nyx_pty::TermLock::new(pt);
        let abs = term.lock().term.abs_line(0);
        let on = |abs: u64, last: usize| crate::find::Highlights {
            matches: vec![crate::find::Match { start: (abs, 0), end: (abs, last) }],
            current: None,
        };
        let (cw, ch) = (m.cell_w, m.cell_h);
        let (w, h) = ((cw * 10.0) as u32, (ch * 3.0).ceil() as u32);
        let rect = Rect::new(0.0, 0.0, w as f32, h as f32);
        let mut surface = Surface::offscreen(&gpu, w, h);
        let amber = |p: [u8; 4]| p[0] == 0x6B && p[1] == 0x55 && p[2] == 0x1C;
        let lit = |px: &Pixels, row: usize| px.area(0.0, row as f32 * ch + 1.0, w as f32, (row + 1) as f32 * ch - 1.0).any(amber);
        let found = on(abs, 5);
        let mut sc = scene(&theme, m, &term, (rect, rect), "");
        sc.panes[0].find = Some(&found);
        let px = surface.pixels(&mut gpu, &sc);
        assert!(lit(&px, 0) && !lit(&px, 1) && !lit(&px, 2));
        // The update scrolls `needle` off the screen and prints `d` on the
        // bottom row; a search of the new text finds `d`.
        term.lock().term.advance(b"\x1b[?2026h\r\nd");
        let found = on(abs + 3, 0);
        let mut sc = scene(&theme, m, &term, (rect, rect), "");
        sc.panes[0].find = Some(&found);
        let px = surface.pixels(&mut gpu, &sc);
        assert!(lit(&px, 0) && !lit(&px, 2), "highlights moved ahead of the rows");
        // Once it ends, the new rows and their highlights.
        term.lock().term.advance(b"\x1b[?2026l");
        let px = surface.pixels(&mut gpu, &sc);
        assert!(!lit(&px, 0) && lit(&px, 2));
        // Closing the search takes the highlights away, even mid-update.
        term.lock().term.advance(b"\x1b[?2026h\r\n");
        let px = surface.pixels(&mut gpu, &scene(&theme, m, &term, (rect, rect), ""));
        assert!((0..3).all(|row| !lit(&px, row)));
    }

    /// The block cursor's text takes the terminal's default background,
    /// as set with OSC 11.
    #[test]
    fn block_cursor_text_uses_the_default_background() {
        let m = CellMetrics { font_px: 28.0, cell_w: 17.0, cell_h: 34.0 };
        let mut term = Terminal::new(20, 2, nyx_vt::Config::default());
        let theme = crate::config::Colors::default().theme();
        let rgb = |c: Rgb| nyx_vt::Rgb::new(c[0], c[1], c[2]);
        term.palette_mut().set_theme(&theme.table.map(rgb), rgb(theme.fg), rgb(theme.bg), None);
        term.advance(b"\x1b]11;rgb:20/40/c0\x07x\r");
        let key = SnapKey { metrics: m, baseline: 20.0, focused: true, link: None };
        let cur = CursorDraw { at: Some((0, 0)), shape: CursorShape::Block, color: theme.cursor };
        let mut row = RowSnap::default();
        row.copy(&term, 0, &theme, key, &cur, &mut Rects::default(), &mut None);
        assert_eq!(row.spans[0].fg, [0x20, 0x40, 0xc0]);
    }

    /// A paragraph separator in a cell is drawn as a space: the row shapes
    /// as one line and the text after it stays on its cells.
    #[test]
    fn paragraph_separator_keeps_the_row_on_one_line() {
        let m = CellMetrics { font_px: 28.0, cell_w: 17.0, cell_h: 34.0 };
        let mut term = Terminal::new(20, 2, nyx_vt::Config::default());
        let theme = crate::config::Colors::default().theme();
        term.advance("hello\u{2029}world".as_bytes());
        let key = SnapKey { metrics: m, baseline: 20.0, focused: true, link: None };
        let cur = CursorDraw { at: None, shape: CursorShape::Hidden, color: theme.cursor };
        let mut row = RowSnap::default();
        row.copy(&term, 0, &theme, key, &cur, &mut Rects::default(), &mut None);
        assert!(!row.text.chars().any(breaks_paragraph), "{:?}", row.text);
        assert_eq!(row.text.len(), row.cols.len());
        let w = row.text.find('w').expect("world");
        assert_eq!(row.cols[w], 6);

        let mut fs = FontSystem::new();
        let buf = shape_row(&mut fs, &row, m, &Attrs::new());
        assert_eq!(buf.layout_runs().count(), 1);
        let run = buf.layout_runs().next().expect("run");
        assert!(run.glyphs.iter().any(|g| g.start == w), "no glyph for 'world'");
    }

    /// The pane's own text right of the cursor stays under the IME
    /// composition instead of being drawn over it.
    #[test]
    fn preedit_is_drawn_over_the_row_text() {
        let mut gpu = headless_gpu();
        let m = CellMetrics::new(&mut gpu, "Menlo", 14.0, 2.0);
        let theme = crate::config::Colors::default().theme();
        // Red text, cursor back on the third cell.
        let (_pty, term) = pane_term(20, 3, &theme, "\x1b[38;2;255;0;0mabcdefghij\r\x1b[2C");
        let (w, h) = ((m.cell_w * 20.0) as u32, (m.cell_h * 3.0) as u32);
        let mut surface = Surface::offscreen(&gpu, w, h);
        let rect = Rect::new(0.0, 0.0, w as f32, h as f32);
        let px = surface.pixels(&mut gpu, &scene(&theme, m, &term, (rect, rect), "日本"));
        let line = line_px(m);
        // The composition, at its own width, from the cursor.
        let width = surface.panes[&1].preedit.as_ref().map_or(0.0, |p| p.width.ceil());
        assert!(width > 2.0 * m.cell_w, "composition {width} px wide");
        let (x0, x1) = (2.0 * m.cell_w, 2.0 * m.cell_w + width);
        let covered = px.area(x0, 0.0, x1, m.cell_h - line).filter(|&p| reddish(p)).count();
        assert_eq!(covered, 0, "row text drawn over the composition");
        // The row is drawn (in red) around it, and the composition's text is there.
        assert!(px.area(0.0, 0.0, x0, m.cell_h).any(reddish), "no row text");
        assert!(px.area(x1, 0.0, 10.0 * m.cell_w, m.cell_h).any(reddish));
        let fg = |p: [u8; 4]| p[0] > 160 && p[1] > 160 && p[2] > 160;
        assert!(px.area(x0, 0.0, x1, m.cell_h).any(fg), "no composition text");
    }

    /// An image over the texture limit is reduced by a whole factor to fit,
    /// averaging blocks (partial blocks at the edges included).
    #[test]
    fn shrink_fits_the_texture_limit() {
        // 5x3: each pixel's red is its column * 10, alpha 255.
        let mut rgba = Vec::new();
        for _ in 0..3 {
            for x in 0..5u8 {
                rgba.extend_from_slice(&[x * 10, 0, 0, 255]);
            }
        }
        let p = nyx_images::Pixels {
            width: 5,
            height: 3,
            rgba,
        };
        let (w, h, out) = shrink(&p, 4);
        assert_eq!((w, h), (3, 2));
        assert_eq!(out.len(), 3 * 2 * 4);
        let reds: Vec<u8> = out.as_chunks::<4>().0.iter().map(|px| px[0]).collect();
        assert_eq!(reds, [5, 25, 40, 5, 25, 40]);
        assert!(out.as_chunks::<4>().0.iter().all(|px| px[3] == 255));
        let (w, h, _) = shrink(&p, 2);
        assert_eq!((w, h), (2, 1));
    }

    /// At font sizes where the advance is not a whole number of pixels, the
    /// shaper's positions drift away from the cells (by up to a column every
    /// two dozen on JetBrains Mono at 24 px). Snapped, every cluster starts at
    /// its cell: plain text, a wide character, a mark on a letter, a ligature.
    #[test]
    fn row_glyphs_start_at_their_cells() {
        let mut fs = FontSystem::new();
        let fam = resolve_family(&fs, "JetBrainsMono Nerd Font").or_else(|| resolve_family(&fs, "Menlo"));
        // Each char and its column: "中" is two cells wide, the acute accent
        // sits on the "e" before it, "->" is a ligature in some fonts.
        let mut cells: Vec<(char, u16)> = "storing snow -> ".chars().zip(0..).collect();
        cells.extend([('中', 16), ('e', 18), ('\u{301}', 18)]);
        cells.extend(" and ice ".chars().zip(19..).chain("y".repeat(150).chars().zip(28..)));
        let mut text = String::new();
        let mut cols = Vec::new();
        for (c, col) in cells {
            text.push(c);
            cols.resize(text.len(), col);
        }
        for px in [20.0f32, 22.0, 24.0, 26.0, 28.0, 30.0, 34.0, 36.0] {
            let (advance, _) = shape_probe(&mut fs, fam.as_deref(), px, (px * 1.25).ceil());
            let m = CellMetrics { font_px: px, cell_w: advance.round(), cell_h: (px * 1.25).ceil() };
            let mut buf = row_buffer(m);
            buf.set_text(&text, &Attrs::new().family(family(fam.as_deref())), Shaping::Advanced, None);
            buf.shape_until_scroll(&mut fs, false);
            let mut snap = CellSnap::default();
            let mut seen = None;
            for run in buf.layout_runs() {
                for g in run.glyphs {
                    let x = g.x + snap.shift(&cols, m.cell_w, g.start, g.x);
                    if seen != Some(g.start) {
                        seen = Some(g.start);
                        let want = f32::from(cols[g.start]) * m.cell_w;
                        assert!((x - want).abs() < 0.01, "{px} px: {:?} at {x}, want {want}", &text[g.start..g.end]);
                    }
                }
            }
        }
    }

    /// Emoji sequences the terminal keeps in one cell are shaped as one
    /// colour glyph at that cell, and the text after them stays on its cells.
    #[test]
    fn emoji_sequences_draw_as_one_glyph() {
        let mut fs = crate::startup::load_fonts();
        let fam = resolve_family(&fs, "Menlo");
        let cell_h = natural_height(&mut fs, fam.as_deref(), 28.0);
        let (advance, _) = shape_probe(&mut fs, fam.as_deref(), 28.0, cell_h);
        let m = CellMetrics { font_px: 28.0, cell_w: advance.round(), cell_h };
        let seqs = ["👍🏽", "🇻🇳", "👨\u{200D}👩\u{200D}👧", "❤\u{FE0F}"];
        let mut term = Terminal::new(40, 2, nyx_vt::Config::default());
        term.advance(format!("|{}|", seqs.join("|")).as_bytes());
        let theme = crate::config::Colors::default().theme();
        let key = SnapKey { metrics: m, baseline: 20.0, focused: true, link: None };
        let cur = CursorDraw { at: None, shape: CursorShape::Hidden, color: theme.cursor };
        let mut row = RowSnap::default();
        row.copy(&term, 0, &theme, key, &cur, &mut Rects(Vec::new()), &mut None);
        let default = Attrs::new().family(family(fam.as_deref()));
        let buf = shape_row(&mut fs, &row, m, &default);
        let mut glyphs = Vec::new();
        let mut snap = CellSnap::default();
        for run in buf.layout_runs() {
            for g in run.glyphs {
                let x = g.x + snap.shift(&row.cols, m.cell_w, g.start, g.x);
                let face = fs.db().face(g.font_id).map(|f| f.post_script_name.clone()).unwrap_or_default();
                glyphs.push((row.text[g.start..g.end].to_string(), x, g.w, face));
            }
        }
        // Bars at columns 0, 3, 6, 9, 12; each emoji between them is one
        // glyph from the colour font, about two cells wide.
        let bars: Vec<f32> = glyphs.iter().filter(|g| g.0 == "|").map(|g| g.1).collect();
        assert_eq!(bars, [0.0, 3.0, 6.0, 9.0, 12.0].map(|c| c * m.cell_w), "{glyphs:?}");
        for (i, seq) in seqs.iter().enumerate() {
            // Ignore empty glyphs some fonts give a variation selector.
            let hits: Vec<_> =
                glyphs.iter().filter(|g| seq.contains(g.0.as_str()) && g.0 != "|" && g.2 > 0.0).collect();
            assert_eq!(hits.len(), 1, "{seq:?}: {glyphs:?}");
            let g = hits[0];
            assert_eq!(&g.0, seq);
            assert!(g.3.contains("Emoji"), "{seq:?}: {g:?}");
            assert_eq!(g.1, (3 * i + 1) as f32 * m.cell_w, "{seq:?}");
            assert!(g.2 > 1.5 * m.cell_w && g.2 < 2.5 * m.cell_w, "{seq:?}: width {} cell {}", g.2, m.cell_w);
        }
    }

    /// A glyph of a shaped row: its text, glyph id, the glyph the font maps
    /// its first char to, its snapped x, and the x range its ink covers.
    #[derive(Debug)]
    struct RowGlyph {
        text: String,
        id: u16,
        plain: u16,
        x: f32,
        ink: Option<(f32, f32)>,
    }

    /// Copies row 0 of a terminal fed `input` (cursor drawn at `cursor` as a
    /// block) and shapes it as a frame would, ligatures on or off.
    fn ligature_row(
        fs: &mut FontSystem,
        fam: &str,
        m: CellMetrics,
        input: &str,
        cursor: Option<usize>,
        ligatures: bool,
    ) -> Vec<RowGlyph> {
        let mut term = Terminal::new(40, 2, nyx_vt::Config::default());
        term.advance(input.as_bytes());
        let theme = crate::config::Colors::default().theme();
        let key = SnapKey { metrics: m, baseline: 20.0, focused: true, link: None };
        let at = cursor.map(|x| (0, x));
        let shape = if at.is_some() { CursorShape::Block } else { CursorShape::Hidden };
        let cur = CursorDraw { at, shape, color: theme.cursor };
        let mut row = RowSnap::default();
        row.copy(&term, 0, &theme, key, &cur, &mut Rects(Vec::new()), &mut None);
        let default = Attrs::new().family(Family::Name(fam)).font_features(features(ligatures));
        let buf = shape_row(fs, &row, m, &default);
        let mut swash = SwashCache::new();
        let mut snap = CellSnap::default();
        let mut out = Vec::new();
        for run in buf.layout_runs() {
            for g in run.glyphs {
                let dx = snap.shift(&row.cols, m.cell_w, g.start, g.x);
                let p = g.physical((dx, 0.0), 1.0);
                let ink = swash
                    .get_image_uncached(fs, p.cache_key)
                    .filter(|i| i.placement.width > 0)
                    .map(|i| {
                        let x0 = p.x as f32 + i.placement.left as f32;
                        (x0, x0 + i.placement.width as f32)
                    });
                let font = fs.get_font(g.font_id, g.font_weight).unwrap();
                let text = &row.text[g.start..g.end];
                let plain = font.as_swash().charmap().map(text.chars().next().unwrap());
                out.push(RowGlyph { text: text.into(), id: g.glyph_id, plain, x: g.x + dx, ink });
            }
        }
        out
    }

    /// Ligatures (in fonts that have them) draw across their cells and
    /// leave the grid alone: every glyph starts at its cell and the text
    /// after them does not drift. They never join cells of different
    /// styles, nor the block cursor, and can be turned off.
    #[test]
    fn ligatures_stay_on_their_cells() {
        let mut fs = crate::startup::load_fonts();
        let Some(fam) = ["JetBrainsMono Nerd Font", "JetBrains Mono", "Fira Code"]
            .into_iter()
            .find_map(|name| resolve_family(&fs, name))
        else {
            eprintln!("skipped: no font with coding ligatures installed");
            return;
        };
        let cell_h = natural_height(&mut fs, Some(&fam), 28.0);
        let (advance, _) = shape_probe(&mut fs, Some(&fam), 28.0, cell_h);
        let m = CellMetrics { font_px: 28.0, cell_w: advance.round(), cell_h };
        let at = |col: usize| col as f32 * m.cell_w;
        // (shaped, plain) glyph ids of the glyphs drawing `text`.
        let cell = |row: &[RowGlyph], text: &str| -> Vec<(u16, u16)> {
            row.iter().filter(|g| g.text == text).map(|g| (g.id, g.plain)).collect()
        };
        let ligated = |row: &[RowGlyph], text: &str| cell(row, text).iter().any(|(id, plain)| id != plain);

        let row = ligature_row(&mut fs, &fam, m, "a -> b != c >= d", None, true);
        // "a -> b != c >= d": every glyph at its cell, "d" at column 15.
        for (i, g) in row.iter().filter(|g| !g.text.trim().is_empty()).enumerate() {
            let col = [0, 2, 3, 5, 7, 8, 10, 12, 13, 15][i];
            assert_eq!(g.x, at(col), "{g:?}");
        }
        assert!(ligated(&row, "-") && ligated(&row, ">"), "{row:?}");
        assert!(ligated(&row, "!") && ligated(&row, "="), "{row:?}");
        // The arrow is drawn over both its cells (columns 2 and 3).
        let ink: Vec<_> = row.iter().filter(|g| g.x == at(3)).filter_map(|g| g.ink).collect();
        let (x0, x1) = ink.iter().fold((f32::MAX, f32::MIN), |(a, b), i| (a.min(i.0), b.max(i.1)));
        assert!(x0 < at(2) + m.cell_w / 2.0 && x1 > at(3) + m.cell_w / 2.0, "{ink:?} {row:?}");
        assert!(x0 >= at(2) - 1.0 && x1 <= at(4) + 1.0, "{ink:?} {row:?}");

        // A colour change between "-" and ">" keeps them apart.
        let row = ligature_row(&mut fs, &fam, m, "a -\x1b[31m> b", None, true);
        assert!(!ligated(&row, "-") && !ligated(&row, ">"), "{row:?}");
        assert_eq!(row.iter().find(|g| g.text == "b").map(|g| g.x), Some(at(5)), "{row:?}");
        // So does a block cursor on the "-"; with it elsewhere they join.
        let row = ligature_row(&mut fs, &fam, m, "a -> b", Some(2), true);
        assert!(!ligated(&row, "-") && !ligated(&row, ">"), "{row:?}");
        let row = ligature_row(&mut fs, &fam, m, "a -> b", Some(6), true);
        assert!(ligated(&row, ">"), "{row:?}");

        // Turned off: the plain glyphs, on the same cells.
        let row = ligature_row(&mut fs, &fam, m, "a -> b != c", None, false);
        assert!(row.iter().all(|g| g.id == g.plain || g.text.trim().is_empty()), "{row:?}");
        assert_eq!(row.iter().find(|g| g.text == "c").map(|g| g.x), Some(at(10)), "{row:?}");
    }

    /// PostScript name of the face drawing each character of `text`.
    fn faces(fs: &mut FontSystem, text: &str, font: Font) -> Vec<(String, String)> {
        let ui = resolve_family(fs, ".SF NS");
        let buf = label_buffer(fs, ui.as_deref(), Some("Menlo"), text, font, 24.0);
        let mut out = Vec::new();
        for run in buf.layout_runs() {
            for g in run.glyphs {
                let face = fs.db().face(g.font_id).map(|f| f.post_script_name.clone());
                out.push((text[g.start..g.end].to_string(), face.unwrap_or_default()));
            }
        }
        out
    }

    /// Shaders and pipelines are validated when created.
    #[test]
    fn pipelines_compile() {
        GpuCore::new(None);
    }

    #[test]
    fn symbols_draw_as_text_and_emoji_in_colour() {
        let mut fs = FontSystem::new();
        let emoji = |faces: &[(String, String)], ch: &str| {
            faces.iter().find(|(t, _)| t == ch).unwrap().1.contains("Emoji")
        };
        for font in [Font::UiMedium, Font::UiBold, Font::Ui, Font::Mono, Font::MonoBold] {
            let f = faces(&mut fs, "✳ Text ❤ ☀ 😀 ✳\u{FE0F}", font);
            assert!(!emoji(&f, "✳"), "{font:?} {f:?}");
            assert!(!emoji(&f, "❤"), "{font:?} {f:?}");
            assert!(!emoji(&f, "☀"), "{font:?} {f:?}");
            assert!(emoji(&f, "😀"), "{font:?} {f:?}");
            assert!(f.last().unwrap().1.contains("Emoji"), "{font:?} {f:?}");
        }
    }

    /// A row whose wide characters fall back from the generic monospace
    /// family (what a configured font that is not installed resolves to)
    /// is laid out at a finite position, so it is drawn. macOS's bitmap-only
    /// "GB18030 Bitmap" face used to be picked for Han characters there, and
    /// its missing metrics put the whole row at NaN.
    #[test]
    fn rows_with_cjk_fallback_are_laid_out() {
        let mut fs = crate::startup::load_fonts();
        for fam in [None, resolve_family(&fs, "Menlo")] {
            let cell_h = natural_height(&mut fs, fam.as_deref(), 28.0);
            let (advance, _) = shape_probe(&mut fs, fam.as_deref(), 28.0, cell_h);
            let m = CellMetrics { font_px: 28.0, cell_w: advance.round(), cell_h };
            for text in ["Wide: 中文字符ABC中", "Tiếng Việt: xin chào thế giới — 日本語 한국어"] {
                let mut buf = row_buffer(m);
                buf.set_text(text, &Attrs::new().family(family(fam.as_deref())), Shaping::Advanced, None);
                buf.shape_until_scroll(&mut fs, false);
                let runs: Vec<_> = buf.layout_runs().collect();
                assert_eq!(runs.len(), 1, "{fam:?} {text}");
                assert!(runs[0].line_y.is_finite(), "{fam:?} {text}: line at {}", runs[0].line_y);
                assert!(runs[0].glyphs.iter().all(|g| g.y.is_finite()), "{fam:?} {text}");
            }
        }
    }

    /// A cursor the program put on the right half of a wide character
    /// (CUB 1 after "中", or CUP to that column) is still drawn, and the
    /// IME preedit still has a cell to sit on.
    #[test]
    fn cursor_on_the_right_half_of_a_wide_char_is_drawn() {
        let m = CellMetrics { font_px: 28.0, cell_w: 17.0, cell_h: 34.0 };
        let mut term = Terminal::new(20, 2, nyx_vt::Config::default());
        term.advance("ab中\x1b[D".as_bytes());
        let c = term.cursor();
        assert_eq!((c.line, c.col), (0, 3), "cursor should sit on the spacer column");
        let theme = crate::config::Colors::default().theme();
        let key = SnapKey { metrics: m, baseline: 20.0, focused: true, link: None };
        for shape in [CursorShape::Beam, CursorShape::Underline, CursorShape::HollowBlock] {
            let cur = CursorDraw { at: Some((0, 3)), shape, color: theme.cursor };
            let mut row = RowSnap::default();
            let mut cursor = Rects::default();
            let mut cell = None;
            row.copy(&term, 0, &theme, key, &cur, &mut cursor, &mut cell);
            // On the character's first column.
            assert_eq!(cell, Some((2.0 * m.cell_w, 0.0)), "{shape:?}: cursor cell, where the preedit sits");
            assert!(!cursor.0.is_empty(), "{shape:?}: no cursor drawn");
            assert!(cursor.0.iter().all(|r| r.x0 >= 2.0 * m.cell_w), "{shape:?}");
        }
    }

    /// With the default font (Menlo), powerline separators in a prompt are
    /// drawn as shapes filling the cell, not as glyphs from whatever
    /// private-use font fallback finds.
    #[test]
    fn powerline_separators_with_the_default_font() {
        let mut fs = crate::startup::load_fonts();
        let fam = resolve_family(&fs, "Menlo");
        let cell_h = natural_height(&mut fs, fam.as_deref(), 26.0);
        let (advance, _) = shape_probe(&mut fs, fam.as_deref(), 26.0, cell_h);
        let m = CellMetrics { font_px: 26.0, cell_w: advance.round(), cell_h };
        let mut term = Terminal::new(20, 2, nyx_vt::Config::default());
        term.advance("\x1b[44m ~ \x1b[34;49m\u{E0B0}\x1b[0m \u{E0B1}\u{E0B2}\u{E0B3}\u{E0B4}\u{E0B5}\u{E0B6}\u{E0B7}".as_bytes());
        let theme = crate::config::Colors::default().theme();
        let key = SnapKey { metrics: m, baseline: 20.0, focused: true, link: None };
        let cur = CursorDraw { at: None, shape: CursorShape::Hidden, color: theme.cursor };
        let mut row = RowSnap::default();
        let mut rects = Rects(Vec::new());
        row.copy(&term, 0, &theme, key, &cur, &mut rects, &mut None);
        assert!(!row.text.chars().any(private_use), "{:?}", row.text);
        let shapes: Vec<_> = row.fore.iter().filter(|r| r.shape != Shape::Rect).collect();
        assert_eq!(shapes.len(), 8);
        for (r, col) in shapes.iter().zip([3, 5, 6, 7, 8, 9, 10, 11]) {
            let x = col as f32 * m.cell_w;
            assert_eq!((r.x0, r.y0, r.x1, r.y1), (x, 0.0, x + m.cell_w, m.cell_h.round()));
        }
    }

    /// Other Powerline and Nerd Font icons the main font lacks come from an
    /// installed Nerd Font, never from Al Bayan's private-use face.
    #[test]
    fn nerd_font_icons_never_use_al_bayan() {
        let mut fs = crate::startup::load_fonts();
        let nerd = nerd_family(&fs).map(str::to_owned);
        // Branch, lock, folder, terminal, a Material Design icon.
        for text in ["\u{E0A0}", "\u{E0A2}", "\u{F07B}", "\u{F120}", "\u{F0A0B}"] {
            for (_, face) in faces(&mut fs, text, Font::Mono) {
                assert!(!face.starts_with(".AlBayan"), "{text:?} drawn from {face}");
                if let Some(nerd) = &nerd {
                    let family = fs
                        .db()
                        .faces()
                        .find(|f| f.post_script_name == face)
                        .map(|f| f.families.iter().any(|(n, _)| n == nerd));
                    assert_eq!(family, Some(true), "{text:?} drawn from {face}, not {nerd}");
                }
            }
        }
    }

    /// Draws the title bar, its menu, a page's address row and a tip into
    /// the folder `NYX_PICTURES`, as PPM files, to be looked at.
    #[test]
    #[ignore = "draws pictures; run with NYX_PICTURES=folder and --ignored"]
    fn pictures_of_the_menu() {
        use crate::browsing::{Driver, Engine, Profile, Shown, View};
        use crate::commands::{self, Now, PageNow};
        use crate::popup::Popup;
        use crate::ui::{self, Hit, webextras, webpane};
        let dir = std::path::PathBuf::from(std::env::var_os("NYX_PICTURES").expect("NYX_PICTURES"));
        let mut gpu = headless_gpu();
        let theme = crate::config::Colors::default().theme();
        let status = ui::StatusInfo::default();
        let tabs: Vec<ui::TabInfo> = ["~/workspaces/nyx", "~/tài liệu dự án có tên rất dài của tôi"]
            .iter()
            .enumerate()
            .map(|(i, t)| ui::TabInfo { title: t.to_string(), active: i == 0, ..Default::default() })
            .collect();
        let own = Driver::Person;
        let agent = Driver::Agent("claude".into());
        let view = |engine, driver, profile| View {
            url: "https://docs.nyx.test/surface/modes",
            title: "Present modes",
            secure: true,
            loading: false,
            progress: 0.0,
            can_back: true,
            can_forward: false,
            editing: None,
            driver,
            profile,
            engine,
            last: "",
            now: "",
            prompt: None,
            log: &[],
            shown: &Shown::Page,
            status: "Loaded",
            dialog: false,
        };
        let page = PageNow { loaded: true, bookmarked: true, bigger: Some(false), ..PageNow::default() };
        let now = Now { page: Some(page), web_shown: true, web_toggles: true, tabs: 2, watermark: true, git: true, ..Now::default() };
        let extras = webpane::Extras { star: Some(true), shield: Some(true), bigger: Some(false), ..Default::default() };
        /// What is open, or under the resting pointer.
        #[derive(Clone, Copy)]
        enum Open {
            Nothing,
            Commands(&'static str, isize),
            Agents,
            Tip(Hit),
        }
        let star = Hit::WebExtra(1, webextras::Hit::Star);
        for (name, w, h, s, open) in [
            ("title-bar-wide", 1440.0, 360.0, 2.0, Open::Nothing),
            ("title-bar-wide-1x", 1440.0, 360.0, 1.0, Open::Nothing),
            ("title-bar-narrow", 360.0, 240.0, 2.0, Open::Nothing),
            ("title-bar-middle", 640.0, 300.0, 2.0, Open::Nothing),
            ("menu", 1440.0, 900.0, 2.0, Open::Commands("", 2)),
            ("menu-end", 1440.0, 900.0, 1.0, Open::Commands("", -1)),
            ("menu-filter", 1100.0, 500.0, 2.0, Open::Commands("page", 1)),
            ("menu-nothing", 700.0, 400.0, 2.0, Open::Commands("tìm", 0)),
            ("menu-narrow", 360.0, 400.0, 2.0, Open::Commands("", 0)),
            ("engine-choice", 1440.0, 400.0, 2.0, Open::Agents),
            ("tip-title-bar", 1440.0, 360.0, 2.0, Open::Tip(Hit::WebButton)),
            ("tip-corner", 1440.0, 360.0, 1.0, Open::Tip(Hit::MenuButton)),
            ("tip-address-row", 1440.0, 360.0, 2.0, Open::Tip(star)),
        ] {
            let (pw, ph) = (w * s, h * s);
            let c = ui::content_rect(pw, ph, s);
            let half = (c.w / 2.0).round();
            let web = |x: f32, v| ui::PaneChrome {
                rect: Rect::new(x, c.y, half - 1.0, c.h),
                focused: true,
                chip: None,
                web: Some(ui::WebChrome { view: v, extras, focused: x > 0.0, keys: x > 0.0 }),
            };
            let panes = [web(0.0, view(Engine::Chrome, &agent, Profile::Agent)), web(half + 1.0, view(Engine::WebKit, &own, Profile::Person))];
            let views: Vec<Rect> =
                panes.iter().map(|p| webpane::bands(p.rect, &p.web.as_ref().unwrap().view, &extras, s, &mut gpu).page).collect();
            let mut st = ui::UiState {
                width: pw,
                height: ph,
                scale: s,
                window_focused: true,
                tabs: &tabs,
                status: &status,
                panes: &panes,
                finder: None,
                history: None,
                glass: None,
                find: None,
                watermark: true,
                sidebar: None,
                git: None,
                hover: Hit::None,
                tab_scroll: 0,
                reveal_active: true,
                recent: Default::default(),
                web: Some(true),
                popup: None,
                tip: None,
            };
            let plain = ui::build(&st, &mut gpu);
            let button = |hit| plain.hits.iter().find(|(_, h)| *h == hit).map(|(r, _)| *r).unwrap_or_else(|| panic!("{name}: no {hit:?}"));
            let popup = match open {
                Open::Commands(typed, steps) => {
                    let mut p = Popup::commands(now, ui::popup_at(button(Hit::MenuButton), pw, 330.0, s));
                    p.typed(typed);
                    p.step(steps, c.h / s);
                    Some(p)
                }
                Open::Agents => Some(Popup::engines(1, Engine::WebKit, false, ui::popup_at(button(Hit::WebEngine(1)), pw, 280.0, s))),
                _ => None,
            };
            let tip = if let Open::Tip(hit) = open {
                st.hover = hit;
                commands::tip(hit, &now).map(|(name, keys)| ui::TipView { hit, name: name.into_owned(), keys, views })
            } else {
                None
            };
            st.popup = popup.as_ref();
            st.tip = tip.as_ref();
            let layout = ui::build(&st, &mut gpu);
            let metrics = CellMetrics::new(&mut gpu, "Menlo", 14.0, s.into());
            let [r, g, b] = theme.bg.map(|v| v as f32 / 255.0);
            let scene = Scene {
                clear: [r, g, b, 1.0],
                watermark: layout.watermark,
                under: &layout.under,
                panes: Vec::new(),
                over: &layout.over,
                theme: &theme,
                font_family: "Menlo",
                ligatures: true,
                metrics,
            };
            let px = Surface::offscreen(&gpu, pw as u32, ph as u32).pixels(&mut gpu, &scene);
            let mut out = format!("P6 {} {} 255\n", px.w, px.h).into_bytes();
            out.extend(px.px.iter().flat_map(|p| [p[0], p[1], p[2]]));
            std::fs::write(dir.join(format!("{name}.ppm")), out).expect("the picture is written");
        }
    }
}
