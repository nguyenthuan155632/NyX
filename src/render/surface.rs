//! A window's surface: builds the frame's instances and draws them.

use super::*;

#[derive(Clone, Copy)]
enum Src {
    /// Pane id, row content hash.
    Row(u64, u64),
    Preedit(u64),
    Label(u64),
}

pub(super) struct TextItem {
    src: Src,
    pub(super) left: f32,
    pub(super) top: f32,
    /// x0, y0, x1, y1 in whole pixels.
    pub(super) clip: [f32; 4],
    pub(super) color: Rgba,
}

#[derive(Default)]
pub(super) struct PaneCache {
    /// The pane's visible grid as last copied out of its terminal.
    snap: PaneSnap,
    /// Shaped rows by content hash; `spare` is last frame's map, kept for its capacity.
    rows: HashMap<u64, Shaped>,
    spare: HashMap<u64, Shaped>,
    pub(super) preedit: Option<Shaped>,
    preedit_text: String,
    /// Image textures by image uid.
    pub(super) textures: HashMap<u64, ImageTexture>,
    /// The terminal's image removal count when textures were last checked.
    images_removed: u64,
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
    pub(super) config: wgpu::SurfaceConfiguration,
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
    pub(super) panes: HashMap<u64, PaneCache>,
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

    pub(super) fn build(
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
    pub(super) fn prepare(&mut self, gpu: &mut Gpu, scene: &Scene) -> Layers {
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
        // Words are kept for the next frame only: output that scrolls has most of them
        // again, and older ones would cost more to look after than they save.
        gpu.font_system.shape_run_cache.trim(0);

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
    pub(super) fn encode(
        &mut self,
        gpu: &Gpu,
        scene: &Scene,
        view: &wgpu::TextureView,
        l: Layers,
    ) -> wgpu::CommandEncoder {
        // Only now that the frame will be submitted: every write takes a new
        // GPU buffer, which only a submit lets go of, and while the window is
        // occluded (a locked screen) there is none.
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
                shape(&mut gpu.font_system, &mut buf, vec![(pane.preedit, attrs.clone())], &attrs);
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
pub(super) struct Layers {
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

/// Puts `data` in the instance buffer in `slot`.
///
/// In place where it can be (`IN_PLACE`), in a new buffer, as the GPU may still
/// read the last one. `write_buffer` makes a new one each time as well, and has the
/// GPU copy it. For a program that has it copy, Apple's driver holds 72 MB more until
/// a second after the last copy, beside the 107 MB for drawing (on an M4 Pro).
fn upload(gpu: &Gpu, slot: &mut Option<wgpu::Buffer>, data: &[u8], label: &str) {
    if data.is_empty() {
        return;
    }
    let needed = data.len() as u64;
    if gpu.device.features().contains(IN_PLACE) {
        let buf = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: needed,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::MAP_WRITE,
            mapped_at_creation: true,
        });
        // A GPU that is lost has no memory to give: this part is not drawn then.
        let written = buf.get_mapped_range_mut(..).map(|mut memory| memory.copy_from_slice(data)).is_ok();
        *slot = written.then(|| {
            buf.unmap();
            buf
        });
        return;
    }
    // Else it is copied there, and the buffer grows geometrically.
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

pub(super) fn put(out: &mut Vec<u8>, values: &[f32]) {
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
