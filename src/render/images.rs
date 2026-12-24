//! Inline images and the watermark: their textures and how they are drawn.

use super::*;

/// GPU memory for image textures per pane before unused ones are dropped.
const TEXTURE_BUDGET: usize = 512 << 20;

pub(super) struct ImageTexture {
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
pub(super) fn shrink(p: &nyx_images::Pixels, max: u32) -> (u32, u32, Vec<u8>) {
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
pub(super) struct MarkPicture {
    pub(super) text: &'static str,
    pub(super) size: f32,
    /// `None` when the letters have no ink.
    pub(super) texture: Option<MarkTexture>,
}

pub(super) struct MarkTexture {
    bind_group: wgpu::BindGroup,
    pub(super) w: u32,
    pub(super) h: u32,
    /// Centre of the letters' ink in the picture.
    pub(super) ink: [f32; 2],
    /// One image instance: where the picture is drawn, and the whole texture.
    instance: wgpu::Buffer,
    /// The rect last written to `instance`.
    placed: Option<[f32; 4]>,
}

impl MarkPicture {
    pub(super) fn new(gpu: &mut Gpu, text: &'static str, size: f32) -> Self {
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
    pub(super) fn place(&mut self, gpu: &Gpu, rect: [f32; 4]) {
        let Some(tex) = &mut self.texture else { return };
        if tex.placed != Some(rect) {
            let mut data = Vec::with_capacity(IMAGE_BYTES);
            put(&mut data, &rect);
            put(&mut data, &[0.0, 0.0, 1.0, 1.0]);
            gpu.queue.write_buffer(&tex.instance, 0, &data);
            tex.placed = Some(rect);
        }
    }

    pub(super) fn draw(&self, pass: &mut wgpu::RenderPass, gpu: &Gpu) {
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
pub(super) struct ImageItem {
    layer: ImageLayer,
    pane: u64,
    uid: u64,
}

/// Image instances of one frame, drawn layer by layer.
pub(super) struct ImageDraws<'a> {
    pub(super) buf: Option<&'a wgpu::Buffer>,
    pub(super) items: &'a [ImageItem],
    pub(super) panes: &'a HashMap<u64, PaneCache>,
}

impl ImageDraws<'_> {
    pub(super) fn draw(&self, pass: &mut wgpu::RenderPass, gpu: &Gpu, layer: ImageLayer) {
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
pub(super) fn add_images(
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
