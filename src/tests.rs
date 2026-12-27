use super::*;

/// The chrome's key for the Git panel builds no view: typing in a pane
/// redraws with the same key, and the chrome is not laid out again.
/// A frame that was not shown (a drawable timed out, the window was
/// behind another) is drawn again soon, with no input event: 8 ms,
/// then twice as long each time, up to a second; said to be occluded,
/// every second for a while, then not.
#[test]
fn a_frame_not_shown_is_drawn_again() {
    let now = Instant::now();
    assert_eq!(retry_at(0, false, now), None, "shown: nothing to do");
    assert_eq!(retry_at(1, false, now), Some(now + Duration::from_millis(8)));
    assert_eq!(retry_at(2, false, now), Some(now + Duration::from_millis(16)));
    assert_eq!(retry_at(40, false, now), Some(now + Duration::from_millis(1000)));
    assert_eq!(retry_at(3, true, now), Some(now + Duration::from_millis(1000)), "said to be out of sight, maybe in view");
    assert_eq!(retry_at(OCCLUDED_TRIES + 1, true, now), None, "out of sight for long: the next request draws");
}

/// A change of the panel, or of the minute its ages are counted in,
/// is another key.
#[test]
fn the_git_panel_key_builds_no_view() {
    let mut git = gitpanel::Watched::new(gitpanel::Panel::default());
    let now = SystemTime::now();
    assert_eq!(git_key(&git, now), None, "hidden");
    git.toggle();
    let views = gitpanel::VIEWS.with(std::cell::Cell::get);
    let key = git_key(&git, now);
    assert!(key.is_some());
    for _ in 0..100 {
        // What a frame does with the panel while a pane is typed in.
        git.follow(None, None);
        let _ = git.poll();
        let _ = git.due(Instant::now());
        assert_eq!(git_key(&git, now), key);
    }
    assert_eq!(gitpanel::VIEWS.with(std::cell::Cell::get), views, "no view built");
    assert_ne!(git_key(&git, now + Duration::from_secs(60)), key, "a minute later");
    git.blur();
    assert_ne!(git_key(&git, now), key, "a change");
}

#[test]
fn a_private_tab_keeps_what_was_set_for_each_site() {
    let mut sites = sitesettings::Sites::default();
    sites.set_ads_off("b.test", true);
    sites.set_zoom("b.test", 1.5);
    let mut web = Web::new((browsing::Profile::Private, browsing::Engine::WebKit), None, &browsing::Shared::default());
    assert_eq!((web.ads_off(&sites, "b.test"), web.zoom_of(&sites, "b.test")), (true, 1.5), "what is stored holds here too");
    for (host, off, zoom) in [("a.test", true, 2.0), ("b.test", false, 1.0)] {
        web.keeps.ads.insert(host.into(), off);
        web.keeps.zooms.insert(host.into(), zoom);
    }
    // Another site in between does not make it forget the first.
    assert_eq!((web.ads_off(&sites, "a.test"), web.zoom_of(&sites, "a.test")), (true, 2.0));
    assert_eq!((web.ads_off(&sites, "b.test"), web.zoom_of(&sites, "b.test")), (false, 1.0));
    assert_eq!((web.ads_off(&sites, "c.test"), web.zoom_of(&sites, "c.test")), (false, 1.0));
}

#[test]
fn file_badges_are_short_extensions() {
    assert_eq!(file_badge("main.rs"), "RS");
    assert_eq!(file_badge("a.json"), "JSON");
    assert_eq!(file_badge("a.swift"), "·");
    assert_eq!(file_badge(".bashrc"), "·");
    assert_eq!(file_badge("Makefile"), "·");
    assert_eq!(file_badge("a."), "·");
    // Uppercasing lengthens some letters: the limit counts the badge.
    assert_eq!(file_badge("a.ßß"), "SSSS");
    assert_eq!(file_badge("a.ßßß"), "·");
    assert_eq!(file_badge("a.ﬃx"), "FFIX");
    assert_eq!(file_badge("a.ﬃxy"), "·");
    assert_eq!(file_badge("写真.日本語"), "日本語");
}

/// While the sidebar has the keys, ⌘V, ⌘A and ⌘C do nothing; the
/// other shortcuts run.
#[test]
fn sidebar_keeps_editing_keys_from_the_pane() {
    let cmd = ModifiersState::SUPER;
    for (k, ignored) in [("v", true), ("a", true), ("c", true), ("t", false), ("d", false), ("1", false), ("f", false)] {
        let action = char_action(k, cmd).unwrap();
        assert_eq!(sidebar_ignores(action), ignored, "⌘{k}");
    }
    // ⌘X and ⌘Z are no NyX actions: nothing to run.
    assert_eq!(char_action("x", cmd), None);
    assert_eq!(char_action("z", cmd), None);
}

/// A field over an editor passes on ⌘S, ⌘W, ⌘F, ⌘G only.
#[test]
fn fields_pass_on_only_save_close_and_find() {
    for k in ["s", "w", "f", "g", "S"] {
        assert!(input::field_passes(k), "⌘{k}");
    }
    for k in ["a", "c", "x", "z", "l", "/", "v"] {
        assert!(!input::field_passes(k), "⌘{k}");
    }
}

/// The file an editor pane has open: what NyX's editor reported, else
/// what NyX started it on; nothing without an editor.
#[test]
fn editor_file_prefers_what_the_editor_reported() {
    let (r, p) = (Path::new("/a/reported.rs"), Path::new("/a/started.rs"));
    assert_eq!(editor_file(true, false, Some(r), None), Some(r));
    assert_eq!(editor_file(true, true, Some(r), Some(p)), Some(r));
    assert_eq!(editor_file(true, true, None, Some(p)), Some(p));
    // An external editor started on a file: its path.
    assert_eq!(editor_file(false, true, Some(r), Some(p)), Some(p));
    // No editor (a shell, or the editor ended).
    assert_eq!(editor_file(false, false, Some(r), Some(p)), None);
}

#[test]
fn same_file_through_symlinks_and_case() {
    let dir = std::env::temp_dir().join(format!("nyx-same-file-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("real")).unwrap();
    std::fs::write(dir.join("real/Main.rs"), "").unwrap();
    std::fs::write(dir.join("real/other.rs"), "").unwrap();
    std::os::unix::fs::symlink(dir.join("real"), dir.join("link")).unwrap();
    assert!(same_file(&dir.join("real/Main.rs"), &dir.join("link/Main.rs")));
    assert!(!same_file(&dir.join("real/Main.rs"), &dir.join("link/other.rs")));
    // Case-insensitive volumes (the default on macOS) find it either way.
    let insensitive = std::fs::metadata(dir.join("real/main.rs")).is_ok();
    assert_eq!(same_file(&dir.join("real/Main.rs"), &dir.join("link/main.rs")), insensitive);
    let _ = std::fs::remove_dir_all(&dir);
}

/// On a volume that ignores Unicode normalization (APFS, HFS+), `café.rs`
/// typed (NFC) and as a listing holds it (NFD) name one file.
#[test]
fn same_file_ignores_unicode_normalization_like_the_volume() {
    let dir = std::env::temp_dir().join(format!("nyx-same-nfd-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let nfc = dir.join("caf\u{e9}.rs");
    let nfd = dir.join("cafe\u{301}.rs");
    std::fs::write(&nfc, "").unwrap();
    let one_file = std::fs::metadata(&nfd).is_ok();
    let same = same_file(&nfc, &nfd);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(same, one_file, "one file on this volume, under two spellings of its name");
}

/// A symlink to a file under another name (`README -> README.md`)
/// names the same file as its target.
#[test]
fn same_file_through_a_symlinked_file() {
    let dir = std::env::temp_dir().join(format!("nyx-same-link-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("README.md"), "").unwrap();
    std::fs::write(dir.join("other.md"), "").unwrap();
    std::os::unix::fs::symlink(dir.join("README.md"), dir.join("README")).unwrap();
    let same = same_file(&dir.join("README"), &dir.join("README.md"));
    let other = same_file(&dir.join("README"), &dir.join("other.md"));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(same && !other);
}

#[test]
fn a_second_close_of_a_tab_is_the_same_close() {
    let w = WindowId::dummy();
    let tab = |ids: &[u64]| CloseTarget::Tab(w, ids.to_vec());
    // Its panes changed while the close waited: still the same tab.
    assert!(tab(&[1, 2, 3]).same_close(&tab(&[2, 3, 9])));
    assert!(!tab(&[1, 2]).same_close(&tab(&[3])));
    assert!(CloseTarget::App.same_close(&CloseTarget::App));
    assert!(!CloseTarget::Pane(1).same_close(&CloseTarget::Pane(2)));
    assert!(!tab(&[1]).same_close(&CloseTarget::Pane(1)));
}

#[test]
fn nyx_edit_run_by_another_program_is_trusted() {
    let own = Path::new("/Applications/NyX.app/Contents/MacOS/nyx");
    let m = |list: &[Option<&str>]| -> Vec<(u32, Option<PathBuf>)> {
        list.iter().enumerate().map(|(i, p)| (i as u32 + 10, p.map(PathBuf::from))).collect()
    };
    // Typed at the prompt, or run by git, a wrapper or sudo (its leader
    // not readable): one member is this program.
    assert!(runs_own_exe(&m(&[Some(own.to_str().unwrap())]), own));
    assert!(runs_own_exe(&m(&[Some("/usr/bin/git"), Some(own.to_str().unwrap())]), own));
    assert!(runs_own_exe(&m(&[None, Some(own.to_str().unwrap())]), own));
    // Another build, `cat` or a shell: not.
    assert!(!runs_own_exe(&m(&[Some("/nonexistent/other/nyx"), Some("/bin/cat")]), own));
    assert!(!runs_own_exe(&m(&[None]), own));
    assert!(!runs_own_exe(&[], own));
}

#[test]
fn cmd_option_letters_run_nothing() {
    let cmd = ModifiersState::SUPER;
    let cmd_alt = ModifiersState::SUPER | ModifiersState::ALT;
    assert_eq!(char_action("w", cmd), Some(Action::ClosePane));
    assert_eq!(char_action("w", cmd_alt), None);
    assert_eq!(char_action("q", cmd_alt), None);
    assert_eq!(char_action("1", cmd_alt), None);
    // But those of web pages, whose plain ones split and open windows.
    assert_eq!(char_action("b", cmd_alt), Some(Action::Bookmark));
    assert_eq!(char_action("n", cmd_alt), Some(Action::PrivateTab));
    assert_eq!(char_action("n", cmd_alt | ModifiersState::SHIFT), None);
    assert_eq!(char_action("k", cmd_alt | ModifiersState::SHIFT), None);
    assert_eq!(char_action("f", cmd | ModifiersState::CONTROL), Some(Action::ToggleFullscreen));
}

#[test]
fn shift_click_keeps_the_far_end() {
    let p = |line, col| Point::new(line, col);
    let (start, end) = (p(2, 10), p(4, 5));
    // After the selection or nearer its end: the start stays.
    assert!(extend_keeps_start(start, end, p(6, 0), 80));
    assert!(extend_keeps_start(start, end, p(4, 0), 80));
    // Before it or nearer its start: the end stays.
    assert!(!extend_keeps_start(start, end, p(0, 0), 80));
    assert!(!extend_keeps_start(start, end, p(2, 20), 80));
    // Scrollback lines are negative.
    assert!(!extend_keeps_start(p(-3, 0), p(1, 0), p(-5, 4), 80));
}

#[test]
fn shift_wheel_turns_horizontal_into_vertical() {
    let line = |x, y| MouseScrollDelta::LineDelta(x, y);
    let pixel = |x, y| MouseScrollDelta::PixelDelta(PhysicalPosition::new(x, y));
    // macOS sends Shift+wheel from a mouse as a horizontal scroll.
    assert_eq!(shift_wheel(line(-1.0, 0.0)), line(0.0, -1.0));
    assert_eq!(shift_wheel(pixel(12.0, 0.0)), pixel(0.0, 12.0));
    // A vertical delta (a trackpad) is kept as it is.
    assert_eq!(shift_wheel(line(0.5, 2.0)), line(0.5, 2.0));
    assert_eq!(shift_wheel(pixel(3.0, -8.0)), pixel(3.0, -8.0));
}

#[test]
fn early_exit_and_config_notices() {
    use std::os::unix::process::ExitStatusExt;
    assert_eq!(exit_notice(Some(std::process::ExitStatus::from_raw(127 << 8))), "[process exited: code 127]");
    assert_eq!(exit_notice(Some(std::process::ExitStatus::from_raw(9))), "[process exited: signal 9]");
    assert_eq!(exit_notice(None), "[process exited]");
    let text = config_notice(&["unknown setting `x`; skipped".into()]);
    assert!(text.contains("config.toml were skipped:\r\n  - unknown setting `x`; skipped\r\n"), "{text:?}");
}

/// What a Cmd+click at viewport cell (col, row) would open: the same
/// steps as `pane_button`, from the grid point to the command line.
fn click(term: &nyx_vt::Terminal, col: usize, row: usize) -> Option<Vec<String>> {
    let point = Point::new(row as i32 - term.display_offset() as i32, col);
    let link = openable_link(term, point)?;
    let cmd = open_command(&link.uri);
    assert_eq!(cmd.get_program(), "/usr/bin/open");
    Some(cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect())
}

fn term_with(cols: usize, lines: usize, text: &str) -> nyx_vt::Terminal {
    let mut t = nyx_vt::Terminal::new(cols, lines, nyx_vt::Config::default());
    t.advance(text.as_bytes());
    t
}

#[test]
fn cmd_click_opens_plain_urls() {
    let t = term_with(40, 3, "see https://example.com/a?b=1. ok");
    for col in [4, 15, 28] {
        assert_eq!(click(&t, col, 0), Some(vec!["https://example.com/a?b=1".into()]));
    }
    assert_eq!(click(&t, 3, 0), None);
    assert_eq!(click(&t, 29, 0), None);
}

#[test]
fn cmd_click_opens_osc8_links() {
    let t = term_with(
        40,
        3,
        "go \x1b]8;id=1;https://example.org/x\x1b\\here\x1b]8;;\x1b\\ now",
    );
    for col in 3..7 {
        assert_eq!(click(&t, col, 0), Some(vec!["https://example.org/x".into()]));
    }
    assert_eq!(click(&t, 7, 0), None);
    // Only web and mail links are opened.
    let t = term_with(40, 3, "\x1b]8;;file:///etc/passwd\x1b\\f\x1b]8;;\x1b\\");
    assert_eq!(click(&t, 0, 0), None);
}

#[test]
fn cmd_click_opens_urls_wrapped_across_rows() {
    let url = "https://example.com/0123456789abcdef";
    let mut t = term_with(20, 4, &format!("xx {url} end"));
    for (col, row) in [(3, 0), (19, 0), (0, 1), (18, 1)] {
        assert_eq!(click(&t, col, row), Some(vec![url.into()]), "{col},{row}");
    }
    // Still right when scrolled back: push it into the scrollback and
    // look at it there.
    t.advance(b"\r\n\n\n\n\n");
    assert_eq!(click(&t, 3, 0), None);
    t.scroll_display(Scroll::Delta(4));
    assert_eq!(t.display_offset(), 4);
    assert_eq!(click(&t, 3, 0), Some(vec![url.into()]));
    assert_eq!(click(&t, 18, 1), Some(vec![url.into()]));
}

/// The window opens with the configured grid at the real scale, whose
/// rounded cells are not the points-sized ones scaled up.
#[test]
fn window_size_fits_the_configured_grid() {
    let cfg = Config {
        cols: 100,
        rows: 30,
        ..Config::default()
    };
    for scale in [1.0f32, 2.0, 1.5] {
        let m = CellMetrics {
            font_px: 14.0 * scale,
            cell_w: (8.43 * scale).round(),
            cell_h: (16.5 * scale).ceil(),
        };
        let (w, h) = window_px_for_grid(&cfg, m, scale);
        let rect = ui::content_rect(w as f32, h as f32, scale).inset(cfg.padding * scale);
        assert_eq!(grid_of(m, rect), (100, 30), "scale {scale}");
    }
}

/// A grid that is too large for the screen makes a window as large as there is
/// room, and never one that is smaller than a window gets.
#[test]
fn a_window_is_no_larger_than_the_screen_has_room() {
    let cfg = Config::default();
    assert_eq!((cfg.cols, cfg.rows), (160, 40));
    let m = CellMetrics { font_px: 28.0, cell_w: 17.0, cell_h: 34.0 };
    let whole = window_px_for_grid(&cfg, m, 2.0);
    let points = (f64::from(whole.0) / 2.0, f64::from(whole.1) / 2.0);
    assert_eq!(size_within(points, Some((2560.0, 1415.0))), points);
    assert_eq!(size_within(points, None), points, "no screen is known");
    assert_eq!(size_within(points, Some((1280.0, 700.0))), (1280.0, 700.0));
    assert_eq!(size_within(points, Some((2560.0, 700.0))), (points.0, 700.0));
    assert_eq!(size_within((10.0, 10.0), Some((1280.0, 700.0))), MIN_WINDOW);
}

/// Without the lock, for whatever reason, the app must leave the
/// session alone: a lock that cannot be taken counts as a guest.
#[test]
fn unclaimable_instance_is_a_guest() {
    let base = PathBuf::from(format!("/tmp/nyx-claim-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    // The state directory is a file: the lock cannot be taken at all.
    let file = base.join("file");
    std::fs::write(&file, "").unwrap();
    assert!(matches!(claim(Some(&file), false, &None), Claim::Guest(_)));
    assert!(matches!(claim(Some(&file), true, &None), Claim::Guest(_)));
    assert!(matches!(claim(None, true, &None), Claim::Guest(_)));
    // Held by someone else, and not the bundled app: a guest.
    let dir = base.join("state");
    let held = instance::lock(&dir).unwrap().unwrap();
    assert!(matches!(claim(Some(&dir), false, &None), Claim::Guest(_)));
    drop(held);
    assert!(matches!(claim(Some(&dir), false, &None), Claim::Owner(_)));
    let _ = std::fs::remove_dir_all(&base);
}

const LEFT: u8 = 0;
const MIDDLE: u8 = 1;
const RIGHT: u8 = 2;

/// With two buttons held over a pane, both releases reach it, in
/// either order, and the capture ends with the last one.
#[test]
fn capture_keeps_every_held_button() {
    let mut c = Capture::default();
    assert_eq!(c.press(LEFT, Some(1)), Some(1));
    // The second press goes to the pane that has the first, wherever
    // the pointer is.
    assert_eq!(c.press(RIGHT, Some(2)), Some(1));
    assert_eq!(c.release(RIGHT), Some(1));
    assert_eq!(c.pane, Some(1));
    assert_eq!(c.release(LEFT), Some(1));
    assert_eq!(c.pane, None);
    assert_eq!(c.release(LEFT), None);
}

/// A press the chrome took is never captured, so its release reaches
/// no pane, and it does not end the capture of a button that is held.
#[test]
fn capture_drops_releases_of_presses_it_did_not_get() {
    let mut c = Capture::default();
    assert_eq!(c.press(LEFT, Some(1)), Some(1));
    // A right press or middle click on a tab never calls `press`.
    assert_eq!(c.release(RIGHT), None);
    assert_eq!(c.release(MIDDLE), None);
    assert_eq!(c.pane, Some(1));
    assert_eq!(c.release(LEFT), Some(1));
    // A press over no pane is not captured either.
    assert_eq!(c.press(LEFT, None), None);
    assert_eq!(c.release(LEFT), None);
}

/// A press of a button already held (its release never came) starts
/// over at the pane under the pointer.
#[test]
fn capture_starts_over_after_a_lost_release() {
    let mut c = Capture::default();
    c.press(LEFT, Some(1));
    assert_eq!(c.press(LEFT, Some(2)), Some(2));
    assert_eq!(c.release(LEFT), Some(2));
    assert_eq!(c.pane, None);
}

/// Starting over hands back the pane that lost the capture, so its drag
/// can be ended, whether the new press goes to a pane or the chrome.
#[test]
fn capture_start_over_hands_back_the_dropped_pane() {
    let mut c = Capture::default();
    assert_eq!(c.start_over(LEFT), None);
    c.press(LEFT, Some(1));
    c.press(RIGHT, Some(1));
    // A middle press is no lost release: the capture stays.
    assert_eq!(c.start_over(MIDDLE), None);
    assert_eq!(c.pane, Some(1));
    // A second left press: pane 1's left release was lost.
    assert_eq!(c.start_over(LEFT), Some(1));
    assert_eq!(c.pane, None);
    assert_eq!(c.press(LEFT, Some(2)), Some(2));
    // Pane 1's lost releases go nowhere now, pane 2's to it.
    assert_eq!(c.release(RIGHT), None);
    assert_eq!(c.release(LEFT), Some(2));
    // A left press the chrome takes (no `press` after) also ends a
    // stale capture.
    c.press(LEFT, Some(3));
    assert_eq!(c.start_over(LEFT), Some(3));
    assert_eq!(c.release(LEFT), None);
    // Over no pane: nothing to hand back.
    c.press(LEFT, None);
    assert_eq!(c.start_over(LEFT), None);
}

/// Losing focus drops the capture and every held button with it.
#[test]
fn capture_drop_all_hands_back_the_pane() {
    let mut c = Capture::default();
    assert_eq!(c.drop_all(), None);
    c.press(LEFT, Some(1));
    c.press(MIDDLE, Some(4));
    assert_eq!(c.drop_all(), Some(1));
    assert_eq!(c.release(LEFT), None);
    assert_eq!(c.release(MIDDLE), None);
    assert_eq!(c.press(RIGHT, Some(2)), Some(2));
}

#[test]
fn capture_forgets_a_closed_pane() {
    let mut c = Capture::default();
    c.press(LEFT, Some(1));
    c.press(RIGHT, Some(1));
    c.forget(2);
    assert_eq!(c.pane, Some(1));
    c.forget(1);
    assert_eq!(c.release(RIGHT), None);
    assert_eq!(c.release(LEFT), None);
    assert_eq!(c.press(RIGHT, Some(3)), Some(3));
}

/// Shift makes the mouse select in a program that wants the mouse, but
/// an editor (?5522) gets Shift-clicks with the shift bit.
#[test]
fn shift_click_goes_to_an_editor() {
    let shift = ModifiersState::SHIFT;
    let mouse = TermMode::MOUSE_DRAG | TermMode::SGR_MOUSE;
    assert!(shift_selects(mouse, shift));
    assert!(!shift_selects(mouse, ModifiersState::empty()));
    assert!(!shift_selects(mouse | TermMode::EDITOR | TermMode::ALT_SCREEN, shift));
    // The mode left set on the main screen counts for nothing.
    assert!(shift_selects(mouse | TermMode::EDITOR, shift));
    assert_eq!(
        input::mouse_report(0, true, (2, 3), (0, 0), shift, mouse | TermMode::EDITOR),
        Some(b"\x1b[<4;3;4M".to_vec())
    );
}

/// Only a button whose press was reported has its release reported,
/// and a drag names the lowest held one.
#[test]
fn reported_buttons_pair_presses_and_releases() {
    let mut b = Buttons::default();
    assert_eq!(b.first(), None);
    b.insert(RIGHT);
    b.insert(LEFT);
    assert_eq!(b.first(), Some(LEFT));
    assert!(b.remove(RIGHT));
    assert!(!b.remove(RIGHT));
    assert!(!b.remove(MIDDLE));
    assert_eq!(b.first(), Some(LEFT));
    assert!(b.remove(LEFT));
    assert!(b.is_empty());
}

/// Pixel reports stay inside the grid the PTY reports, though the pane
/// rect is wider by the part of a cell the grid leaves over.
#[test]
fn report_pixel_stays_in_the_grid() {
    // 10 cells of 8 pixels from x = 5: pixels 0 to 79.
    assert_eq!(report_pixel(5.0, 5.0, 10, 8), 0);
    assert_eq!(report_pixel(2.0, 5.0, 10, 8), 0);
    assert_eq!(report_pixel(84.9, 5.0, 10, 8), 79);
    assert_eq!(report_pixel(85.0, 5.0, 10, 8), 79);
    assert_eq!(report_pixel(91.0, 5.0, 10, 8), 79);
    assert_eq!(report_pixel(40.5, 5.0, 10, 8), 35);
    assert_eq!(report_pixel(9.0, 0.0, 0, 8), 0);
}

/// Pixel deltas make a step per full `step`, keep the rest across
/// deltas (momentum continues a swipe), and a turn back drops it.
#[test]
fn wheel_steps_count_whole_steps_and_restart_on_a_turn() {
    let mut acc = 0.0;
    assert_eq!(wheel_steps(&mut acc, 7.0, 10.0), 0);
    assert_eq!(wheel_steps(&mut acc, 7.0, 10.0), 1);
    assert_eq!(acc, 4.0);
    assert_eq!(wheel_steps(&mut acc, 35.0, 10.0), 3);
    assert_eq!(acc, 9.0);
    // Back the other way: the 9 left over does not take 9 of the 10.
    assert_eq!(wheel_steps(&mut acc, -9.0, 10.0), 0);
    assert_eq!(wheel_steps(&mut acc, -1.0, 10.0), -1);
    assert_eq!(acc, 0.0);
    assert_eq!(wheel_steps(&mut acc, -25.0, 10.0), -2);
    assert_eq!(wheel_steps(&mut acc, 4.0, 10.0), 0);
    assert_eq!(acc, 4.0);
    // Many small deltas add up to the same as one big one.
    let mut acc = 0.0;
    let n: i32 = (0..100).map(|_| wheel_steps(&mut acc, 1.5, 16.0)).sum();
    assert_eq!(n, 9);
    assert!((acc - 6.0).abs() < 1e-9);
}

/// A lookup wanted while one is in flight is sent once when it returns;
/// any number of wants meanwhile make one follow-up, and none make
/// none.
#[test]
fn git_requests_follow_up_once() {
    use git::Ask::{Now, Output};
    let mut g = GitRequests::default();
    assert!(g.want(Output));
    assert!(!g.want(Output));
    assert!(!g.want(Output));
    assert_eq!(g.done(), Some(Output));
    assert_eq!(g.done(), None);
    assert_eq!(g, GitRequests::default());
    assert!(g.want(Now));
    assert_eq!(g.done(), None);
    assert!(g.want(Output));
    // A command that ended is not forgotten for what was printed after it.
    assert!(!g.want(Now));
    assert!(!g.want(Output));
    assert_eq!(g.done(), Some(Now));
}

#[test]
fn fullscreen_saves_the_windowed_frame() {
    let screen = Frame {
        x: 0.0,
        y: 0.0,
        width: 1512.0,
        height: 982.0,
    };
    let windowed = Frame {
        x: 100.0,
        y: 80.0,
        width: 800.0,
        height: 500.0,
    };
    assert_eq!(frame_to_save(Some(windowed), false, None), Some(windowed));
    assert_eq!(frame_to_save(Some(screen), true, Some(windowed)), Some(windowed));
    assert_eq!(frame_to_save(Some(screen), true, None), None);
}
