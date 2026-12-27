use super::*;

use crate::scene::Rect;
use crate::terminal::{PaneTerm, SharedTerm};

mod phone;
mod pictures;
mod pilot;
mod text;
mod workers;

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

/// Shaders and pipelines are validated when created.
#[test]
fn pipelines_compile() {
    GpuCore::new(None);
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
    let status = ui::StatusInfo { language: Some("VI".into()), ..Default::default() };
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
        Languages,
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
        ("languages", 1440.0, 600.0, 2.0, Open::Languages),
        ("languages-narrow", 360.0, 400.0, 2.0, Open::Languages),
        ("tip-language", 1440.0, 360.0, 2.0, Open::Tip(Hit::VoiceLanguage)),
        ("tip-title-bar", 1440.0, 360.0, 2.0, Open::Tip(Hit::WebButton)),
        ("tip-pilot", 1440.0, 360.0, 2.0, Open::Tip(Hit::PilotToggle)),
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
            workers: None,
            phone: None,
            watermark: true,
            sidebar: None,
            git: None,
            hover: Hit::None,
            tab_scroll: 0,
            reveal_active: true,
            recent: Default::default(),
            web: Some(true),
            review: None,
            popup: None,
            tip: None,
            pilot: None,
            found: None,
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
            Open::Agents => Some(Popup::engines(1, Engine::WebKit, None, ui::popup_at(button(Hit::WebEngine(1)), pw, 280.0, s))),
            Open::Languages => Some(Popup::languages(Some("vi"), ui::popup_at(button(Hit::VoiceLanguage), pw, 280.0, s))),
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
