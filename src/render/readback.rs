//! A frame of a window drawn once more, into memory instead of on the screen:
//! for a picture of it that needs nobody's leave. The frame is drawn like any
//! other, and whoever wants its pixels waits for them on a thread of its own.

use super::*;

/// A frame the GPU was told to draw.
pub struct Readback {
    device: wgpu::Device,
    buffer: wgpu::Buffer,
    width: u32,
    height: u32,
    /// Bytes from one row to the next.
    across: u32,
}

/// Its pixels: blue, green, red and how much covers, premultiplied.
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub across: u32,
    pub bytes: Vec<u8>,
}

impl Surface {
    /// Has `scene` drawn as `draw` does, but not shown.
    pub fn read_back(&mut self, gpu: &mut Gpu, scene: &Scene) -> Readback {
        let layers = self.prepare(gpu, scene);
        let (width, height) = (self.config.width, self.config.height);
        let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("read back"),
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
        let across = (width * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("read back"),
            size: u64::from(across) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(across), rows_per_image: None };
        encoder.copy_texture_to_buffer(texture.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &buffer, layout }, size);
        gpu.queue.submit(Some(encoder.finish()));
        Readback { device: gpu.device.clone(), buffer, width, height, across }
    }
}

impl Readback {
    /// Waits until it is drawn: not on the main thread. `None` when the GPU is
    /// lost.
    pub fn read(self) -> Option<Pixels> {
        let Self { device, buffer, width, height, across } = self;
        buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        let bytes = buffer.slice(..).get_mapped_range().ok()?.to_vec();
        Some(Pixels { width, height, across, bytes })
    }
}
