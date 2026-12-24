//! The WGSL shaders and the render pipelines built from them.

use super::*;

pub(super) const QUAD_SHADER: &str = r#"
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

pub(super) const GLYPH_SHADER: &str = r#"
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

/// Pipeline, bind group layout and sampler for inline images.
pub(super) struct ImagePipeline {
    pub(super) pipeline: wgpu::RenderPipeline,
    pub(super) layout: wgpu::BindGroupLayout,
    pub(super) sampler: wgpu::Sampler,
}

impl ImagePipeline {
    pub(super) fn new(device: &wgpu::Device, screen_layout: &wgpu::BindGroupLayout) -> Self {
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

pub(super) fn pipeline(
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
