use super::*;

// ----- images -------------------------------------------------------------

/// Protocol, cursor, alternate screen and DCS parameters of a payload.
type Begin = (GraphicsProtocol, (usize, usize), bool, Vec<u16>);

#[derive(Default, Debug)]
struct Log {
    begins: Vec<Begin>,
    data: Vec<u8>,
    ends: Vec<bool>,
    chunks: usize,
}

struct Recorder {
    log: Arc<Mutex<Log>>,
    /// Commands returned for each payload.
    answer: Vec<GraphicsCommand>,
}

impl GraphicsHandler for Recorder {
    fn begin(&mut self, protocol: GraphicsProtocol, ctx: &GraphicsContext) {
        self.log.lock().unwrap().begins.push((
            protocol,
            ctx.cursor,
            ctx.alt_screen,
            ctx.dcs_params.clone(),
        ));
    }

    fn data(&mut self, chunk: &[u8]) {
        let mut l = self.log.lock().unwrap();
        l.data.extend_from_slice(chunk);
        l.chunks += 1;
    }

    fn end(&mut self, aborted: bool, out: &mut Vec<GraphicsCommand>) {
        self.log.lock().unwrap().ends.push(aborted);
        if !aborted {
            out.extend(self.answer.iter().cloned());
        }
    }
}

fn place(image_id: u32, cols: u16, rows: u16, move_cursor: bool) -> GraphicsCommand {
    GraphicsCommand::Place {
        image_id,
        placement_id: 0,
        cols,
        rows,
        offset_px: (0, 0),
        z: 0,
        move_cursor,
    }
}

fn with_handler(t: &mut Terminal, answer: Vec<GraphicsCommand>) -> Arc<Mutex<Log>> {
    let log = Arc::new(Mutex::new(Log::default()));
    t.set_graphics_handler(Some(Box::new(Recorder {
        log: log.clone(),
        answer,
    })));
    log
}

const KITTY: &str = "\x1b_Ga=T,f=100,i=1;iVBORw0KGgo=\x1b\\";
const ITERM: &str = "\x1b]1337;File=inline=1;size=8:iVBORw0KGgo=\x07";

#[test]
fn kitty_payload_streamed() {
    for bytewise in [false, true] {
        let mut t = term(20, 5);
        let log = with_handler(&mut t, vec![place(1, 2, 1, false)]);
        feed(&mut t, "ab");
        if bytewise {
            for b in KITTY.bytes() {
                t.advance(&[b]);
            }
        } else {
            feed(&mut t, KITTY);
        }
        let l = log.lock().unwrap();
        assert_eq!(
            l.begins,
            vec![(GraphicsProtocol::Kitty, (2, 0), false, vec![])]
        );
        assert_eq!(
            String::from_utf8_lossy(&l.data),
            "a=T,f=100,i=1;iVBORw0KGgo="
        );
        assert_eq!(l.ends, vec![false]);
        if bytewise {
            assert!(l.chunks >= 20, "streamed in pieces");
        }
        drop(l);
        assert_eq!(t.placements().len(), 1);
        let p = t.placements()[0];
        assert_eq!((p.image_id, p.line, p.col, p.cols, p.rows), (1, 0, 2, 2, 1));
        // Nothing was printed.
        assert_eq!(text(&t, 0), "ab");
    }
}

#[test]
fn iterm_payload_streamed() {
    for bytewise in [false, true] {
        let mut t = term(20, 5);
        let log = with_handler(&mut t, vec![place(7, 3, 2, true)]);
        feed(&mut t, "\r\nxy");
        if bytewise {
            for b in ITERM.bytes() {
                t.advance(&[b]);
            }
        } else {
            feed(&mut t, ITERM);
        }
        let l = log.lock().unwrap();
        assert_eq!(
            l.begins,
            vec![(GraphicsProtocol::Iterm2, (2, 1), false, vec![])]
        );
        assert_eq!(
            String::from_utf8_lossy(&l.data),
            "File=inline=1;size=8:iVBORw0KGgo="
        );
        assert_eq!(l.ends, vec![false]);
        drop(l);
        let p = t.placements()[0];
        assert_eq!((p.image_id, p.line, p.col, p.cols, p.rows), (7, 1, 2, 3, 2));
        // The cursor moved to the image's last row, past its right edge.
        assert_eq!(cursor(&t), (5, 2));
        assert!(events(&mut t).is_empty());
    }
}

#[test]
fn sixel_payload_streamed() {
    let mut t = term(20, 5);
    let log = with_handler(&mut t, vec![]);
    feed(&mut t, "\x1bP0;1;0q\"1;1;2;2#0~~\x1b\\");
    let l = log.lock().unwrap();
    assert_eq!(
        l.begins,
        vec![(GraphicsProtocol::Sixel, (0, 0), false, vec![0, 1, 0])]
    );
    assert_eq!(String::from_utf8_lossy(&l.data), "\"1;1;2;2#0~~");
    assert_eq!(l.ends, vec![false]);
}

#[test]
fn graphics_abort_and_no_handler() {
    let mut t = term(20, 5);
    let log = with_handler(&mut t, vec![place(1, 1, 1, false)]);
    feed(&mut t, "\x1b_Ga=T;abc\x18x");
    assert_eq!(log.lock().unwrap().ends, vec![true]);
    assert!(t.placements().is_empty());
    assert_eq!(text(&t, 0), "x");
    // Other APC strings do not reach the handler.
    feed(&mut t, "\x1b_Hello\x1b\\");
    assert_eq!(log.lock().unwrap().begins.len(), 1);
    // Non-image OSC 1337 does not either.
    feed(&mut t, "\x1b]1337;SetUserVar=a=Yg==\x07");
    assert_eq!(log.lock().unwrap().begins.len(), 1);

    // Without a handler payloads vanish.
    let mut t = term(20, 5);
    feed(&mut t, KITTY);
    feed(&mut t, ITERM);
    feed(&mut t, "\x1bPq#0~~\x1b\\ok");
    assert!(t.placements().is_empty());
    assert_eq!(text(&t, 0), "ok");
    assert!(events(&mut t).is_empty());
}

#[test]
fn graphics_commands() {
    let mut t = term(20, 5);
    let _log = with_handler(
        &mut t,
        vec![
            GraphicsCommand::PlaceAt {
                image_id: 2,
                placement_id: 5,
                col: 3,
                line: 4,
                cols: 1,
                rows: 1,
                z: -1,
            },
            GraphicsCommand::Reply(b"\x1b_Gi=1;OK\x1b\\".to_vec()),
        ],
    );
    assert_eq!(ask(&mut t, KITTY), "\x1b_Gi=1;OK\x1b\\");
    let p = t.placements()[0];
    assert_eq!(
        (p.image_id, p.placement_id, p.line, p.col, p.z),
        (2, 5, 4, 3, -1)
    );
    // The same ids replace the placement.
    feed(&mut t, KITTY);
    assert_eq!(t.placements().len(), 1);
    t.apply_graphics(place(3, 1, 1, false));
    assert_eq!(t.placements().len(), 2);
    assert_eq!(t.placements()[0].z, -1, "lowest z first");
    t.apply_graphics(GraphicsCommand::Delete(DeleteTarget::Image(2)));
    assert_eq!(t.placements().len(), 1);
    t.apply_graphics(GraphicsCommand::Delete(DeleteTarget::All));
    assert!(t.placements().is_empty());
}

#[test]
fn placements_scroll_with_text() {
    let mut t = term_with(10, 4, |c| c.scrollback = 3);
    feed(&mut t, "\x1b[3;1H");
    t.apply_graphics(place(1, 2, 2, false));
    assert_eq!(t.placements()[0].line, 2);
    let vis: Vec<i64> = t.visible_placements().map(|(y, _)| y).collect();
    assert_eq!(vis, [2]);
    feed(&mut t, "\x1b[4;1H\n");
    assert_eq!(t.placements()[0].line, 2, "anchored to its absolute line");
    assert_eq!(
        t.visible_placements().map(|(y, _)| y).collect::<Vec<_>>(),
        [1]
    );
    feed(&mut t, "\n\n");
    // Top row above the viewport, bottom row still visible.
    assert_eq!(
        t.visible_placements().map(|(y, _)| y).collect::<Vec<_>>(),
        [-1]
    );
    feed(&mut t, "\n");
    assert_eq!(t.visible_placements().count(), 0);
    assert_eq!(t.placements().len(), 1, "kept in scrollback");
    // Visible again when the view scrolls back.
    t.scroll_display(Scroll::Delta(2));
    assert_eq!(
        t.visible_placements().map(|(y, _)| y).collect::<Vec<_>>(),
        [0]
    );
    t.scroll_display(Scroll::Bottom);
    // Evicted with the last of its history rows.
    feed(&mut t, "\n\n");
    assert_eq!(t.placements().len(), 1);
    feed(&mut t, "\n");
    assert!(t.placements().is_empty());
}

#[test]
fn placements_evicted_by_history_changes() {
    let mut t = term(10, 2);
    t.apply_graphics(place(1, 1, 1, false));
    feed(&mut t, "\n\n\n");
    assert_eq!(t.placements().len(), 1);
    t.set_scrollback(1);
    assert!(t.placements().is_empty());

    let mut t = term(10, 2);
    t.apply_graphics(place(1, 1, 1, false));
    feed(&mut t, "\n\n\n");
    t.clear_history();
    assert!(t.placements().is_empty());

    // Region scrolls move placements inside the region, and drop the ones
    // pushed out of it.
    let mut t = term(10, 5);
    feed(&mut t, "\x1b[3;1H");
    t.apply_graphics(place(1, 1, 1, false));
    feed(&mut t, "\x1b[2;5r\x1b[S");
    assert_eq!(t.placements()[0].line, 1);
    feed(&mut t, "\x1b[S");
    assert!(t.placements().is_empty());
}

#[test]
fn region_scrolls_cut_rows_off_placements() {
    let rows = |t: &Terminal| {
        let p = t.placements()[0];
        (p.line, p.rows, p.clip_top, p.clip_bottom)
    };
    // Inside a region: rows pushed above its top are cut, the rest stay.
    let mut t = term(10, 10);
    feed(&mut t, "\x1b[3;9r\x1b[4;1H");
    t.apply_graphics(place(1, 1, 4, false));
    feed(&mut t, "\x1b[2S");
    assert_eq!(rows(&t), (2, 3, 1, 0));
    // Back down: the cut rows stay cut; past the bottom more are cut.
    feed(&mut t, "\x1b[5T");
    assert_eq!(rows(&t), (7, 2, 1, 1));
    feed(&mut t, "\x1b[2T");
    assert!(t.placements().is_empty());

    // On the alternate screen every scroll is a region scroll.
    let mut t = term(10, 10);
    feed(&mut t, "\x1b[?1049h\x1b[3;1H");
    t.apply_graphics(place(1, 1, 4, false));
    feed(&mut t, "\x1b[10;1H\n\n\n");
    assert_eq!(rows(&t), (0, 3, 1, 0));
    assert_eq!(
        t.visible_placements().map(|(y, _)| y).collect::<Vec<_>>(),
        [0]
    );
    // Line edits shift the same way: DL on the image's first row cuts it.
    feed(&mut t, "\x1b[1;1H\x1b[M");
    assert_eq!(rows(&t), (0, 2, 2, 0));

    // A placement that also covers rows outside the region stays put.
    let mut t = term(10, 10);
    feed(&mut t, "\x1b[2;1H");
    t.apply_graphics(place(1, 1, 4, false));
    feed(&mut t, "\x1b[3;9r\x1b[3S\x1b[2T");
    assert_eq!(rows(&t), (1, 4, 0, 0));
}

#[test]
fn placements_and_erase_display() {
    // ED 2 moves rows with text into scrollback, images on them included.
    let mut t = term(10, 3);
    feed(&mut t, "text");
    t.apply_graphics(place(1, 1, 1, false));
    feed(&mut t, "\x1b[2J");
    assert_eq!(t.history_len(), 1);
    assert_eq!(t.placements().len(), 1);
    assert_eq!(t.visible_placements().count(), 0);
    // ED 3 drops them with the scrollback.
    feed(&mut t, "\x1b[3J");
    assert_eq!(t.history_len(), 0);
    assert!(t.placements().is_empty());

    // An image on a blank part of the screen is just cleared by ED 2.
    let mut t = term(10, 3);
    feed(&mut t, "text\r\n");
    t.apply_graphics(place(1, 1, 1, false));
    feed(&mut t, "\x1b[2J");
    assert!(t.placements().is_empty());

    // ED 0 and ED 1 erase text only: images go with ED 2 and ED 3.
    let mut t = term(10, 4);
    for y in 0..4 {
        feed(&mut t, &format!("\x1b[{};1H", y + 1));
        t.apply_graphics(place(y + 1, 1, 1, false));
    }
    feed(&mut t, "\x1b[3;1H\x1b[J\x1b[1;1H\x1b[1J");
    assert_eq!(t.placements().len(), 4);

    // Scrolling a region that starts at the top renumbers the rows below
    // it; an image there stays on its row.
    let mut t = term(10, 4);
    feed(&mut t, "\x1b[4;1H");
    t.apply_graphics(place(1, 1, 1, false));
    feed(&mut t, "\x1b[1;2r\x1b[2;1H\n\n");
    assert_eq!(
        t.visible_placements()
            .map(|(row, _)| row)
            .collect::<Vec<_>>(),
        [3]
    );
}

#[test]
fn placements_per_screen() {
    let mut t = term(10, 3);
    let log = with_handler(&mut t, vec![place(1, 1, 1, false)]);
    feed(&mut t, KITTY);
    assert_eq!(t.placements().len(), 1);
    feed(&mut t, "\x1b[?1049h");
    assert!(t.placements().is_empty());
    feed(&mut t, KITTY);
    feed(&mut t, KITTY);
    assert_eq!(t.placements().len(), 2);
    assert!(
        log.lock().unwrap().begins[1].2,
        "context says alternate screen"
    );
    feed(&mut t, "\x1b[?1049l");
    assert_eq!(t.placements().len(), 1);
    feed(&mut t, "\x1b[?1049h");
    assert!(
        t.placements().is_empty(),
        "?1049 clears the alternate screen"
    );
}

#[test]
fn placements_follow_reflow() {
    let mut t = term(10, 4);
    feed(&mut t, "abcdefghijkl\r\n");
    t.apply_graphics(place(1, 1, 1, false));
    assert_eq!(t.placements()[0].line, 2);
    t.resize(5, 4);
    // "abcdefghijkl" now takes three rows.
    assert_eq!(t.line_of_abs(t.placements()[0].line), 3);
    t.resize(20, 4);
    assert_eq!(t.line_of_abs(t.placements()[0].line), 1);
}
