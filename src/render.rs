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

mod atlas;
mod images;
mod pipeline;
mod shapes;
mod snapshot;
mod readback;
mod surface;
mod text;
#[cfg(test)]
mod tests;

use atlas::*;
use images::*;
use pipeline::*;
use shapes::*;
use snapshot::*;
pub use readback::{Pixels, Readback};
pub use surface::*;
use text::*;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;

/// What a device has when buffers that it draws from can be written in place.
const IN_PLACE: wgpu::Features = wgpu::Features::MAPPABLE_PRIMARY_BUFFERS;

/// Instance sizes in bytes: four vec4 for a quad, three for a glyph.
const QUAD_BYTES: usize = 64;
const GLYPH_BYTES: usize = 48;

/// Bytes per image instance: rect and uv rect.
const IMAGE_BYTES: usize = 32;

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
        // Where the processor and the GPU share their memory, as in every Apple
        // chip, a frame's instances are written where the GPU reads them (`upload`).
        let shared = adapter.get_info().device_type == wgpu::DeviceType::IntegratedGpu;
        let desc = wgpu::DeviceDescriptor {
            required_features: if shared { adapter.features() & IN_PLACE } else { wgpu::Features::empty() },
            ..Default::default()
        };
        let (device, queue) =
            pollster::block_on(adapter.request_device(&desc)).expect("nyx: cannot open GPU device");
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
