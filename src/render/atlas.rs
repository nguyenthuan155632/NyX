//! The glyph atlas: rasterized glyphs packed into textures.

use super::*;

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
pub(super) struct Slot {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) w: f32,
    pub(super) h: f32,
    pub(super) left: f32,
    pub(super) top: f32,
    pub(super) color: bool,
}

/// The atlas ran out of room; `color` says which page.
pub(super) struct Full {
    color: bool,
}

pub(super) struct Atlas {
    mask: Page,
    color: Page,
    glyphs: HashMap<CacheKey, Option<Slot>>,
    layout: wgpu::BindGroupLayout,
    pub(super) bind_group: wgpu::BindGroup,
    /// Bumped whenever cached slots become invalid.
    pub(super) epoch: u64,
}

impl Atlas {
    pub(super) fn new(device: &wgpu::Device, layout: wgpu::BindGroupLayout) -> Self {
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

    pub(super) fn get(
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
    pub(super) fn reset(&mut self, device: &wgpu::Device, full: Full) {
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
