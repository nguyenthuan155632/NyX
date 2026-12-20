//! The app's side of previews (see `preview` for the pages and `webview`
//! for the views): which keys a preview takes, when it is hidden, where its
//! view goes, which views are kept, and when its file is looked at again.
//! Plain functions, so they can be tested without a window.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use winit::keyboard::{Key, ModifiersState, NamedKey};

use crate::actions::Action;
use crate::scene::Rect;
use crate::webview::{Frame, Scroll};

/// Most web views kept alive; past that the one shown longest ago goes,
/// and is made again when its preview is shown.
pub const MAX_VIEWS: usize = 8;
/// How often a shown preview's file is looked at.
pub const LOOK: Duration = Duration::from_secs(1);
/// The "Preview" / "Source" chip at the top right of a pane, in points:
/// its height, and how far it sits from the pane's top and right.
pub const CHIP_H: f32 = 20.0;
pub const CHIP_INSET: f32 = 6.0;
/// Space under the chip before the preview starts, in points.
const CHIP_GAP: f32 = 4.0;
/// Zoom steps, as browsers have them.
const ZOOMS: [f64; 13] = [0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0];

/// What a key does while the focused pane shows its preview.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum KeyUse {
    Scroll(Scroll),
    Copy,
    SelectAll,
    /// Zoom in (1), out (-1), or back to 100% (0).
    Zoom(i8),
    Reload,
    /// Back to the source (Esc, or ⌘⇧V).
    Leave,
    /// NyX's own shortcut, run as anywhere (⌘T, ⌘W, ⌘P, ⌘1…).
    Run(Action),
    /// Nothing: the key must not reach the program under the preview.
    Swallow,
}

/// What `key` does over a preview; `action` is NyX's shortcut for it with
/// ⌘ held (see `main::cmd_action`), if any. No key reaches the program
/// under the preview: typing into an editor that cannot be seen would be
/// a trap.
pub fn key_use(key: &Key, mods: ModifiersState, action: Option<Action>) -> KeyUse {
    if mods.super_key() {
        return match action {
            Some(Action::Copy) => KeyUse::Copy,
            Some(Action::SelectAll) => KeyUse::SelectAll,
            Some(Action::FontBigger) => KeyUse::Zoom(1),
            Some(Action::FontSmaller) => KeyUse::Zoom(-1),
            Some(Action::FontReset) => KeyUse::Zoom(0),
            Some(Action::Reload) => KeyUse::Reload,
            Some(Action::TogglePreview) => KeyUse::Leave,
            Some(Action::ScrollTop | Action::PromptPrev) => KeyUse::Scroll(Scroll::Top),
            Some(Action::ScrollBottom | Action::PromptNext) => KeyUse::Scroll(Scroll::Bottom),
            Some(Action::ScrollPageUp) => KeyUse::Scroll(Scroll::PageUp),
            Some(Action::ScrollPageDown) => KeyUse::Scroll(Scroll::PageDown),
            // What would act on the text under it: paste, the terminal's
            // search and scrollback.
            Some(Action::Paste | Action::Find | Action::FindNext | Action::FindPrev | Action::ClearScrollback) => KeyUse::Swallow,
            Some(action) => KeyUse::Run(action),
            // ⌘S, ⌘Z, ⌘← and the like are the editor's.
            None => KeyUse::Swallow,
        };
    }
    let plain = !mods.intersects(ModifiersState::CONTROL | ModifiersState::ALT);
    match key {
        Key::Named(NamedKey::Escape) if plain && !mods.shift_key() => KeyUse::Leave,
        Key::Named(NamedKey::ArrowUp) if plain => KeyUse::Scroll(Scroll::LineUp),
        Key::Named(NamedKey::ArrowDown) if plain => KeyUse::Scroll(Scroll::LineDown),
        Key::Named(NamedKey::PageUp) if plain => KeyUse::Scroll(Scroll::PageUp),
        Key::Named(NamedKey::PageDown) if plain => KeyUse::Scroll(Scroll::PageDown),
        Key::Named(NamedKey::Home) if plain => KeyUse::Scroll(Scroll::Top),
        Key::Named(NamedKey::End) if plain => KeyUse::Scroll(Scroll::Bottom),
        Key::Named(NamedKey::Space) if plain => KeyUse::Scroll(if mods.shift_key() { Scroll::PageUp } else { Scroll::PageDown }),
        Key::Character(c) if plain && c == " " => KeyUse::Scroll(if mods.shift_key() { Scroll::PageUp } else { Scroll::PageDown }),
        _ => KeyUse::Swallow,
    }
}

/// The next zoom from `zoom`, one step in `dir` (or 100% for 0).
pub fn zoom_step(zoom: f64, dir: i8) -> f64 {
    match dir {
        0 => 1.0,
        d if d > 0 => ZOOMS.iter().copied().find(|&z| z > zoom + 1e-6).unwrap_or(ZOOMS[ZOOMS.len() - 1]),
        _ => ZOOMS.iter().rev().copied().find(|&z| z < zoom - 1e-6).unwrap_or(ZOOMS[0]),
    }
}

/// Whether a preview's view is shown: its tab is the active one, nothing
/// NyX draws covers the panes (the finder, the glass controls: the view is
/// above everything wgpu draws, so it would hide them) and the window is
/// on screen.
pub fn shown(active_tab: bool, finder: bool, glass: bool, occluded: bool) -> bool {
    active_tab && !finder && !glass && !occluded
}

/// The chip of a pane whose outer rect is `pane` (physical pixels) at
/// scale `s`, `width` points wide.
pub fn chip_rect(pane: Rect, s: f32, width: f32) -> Rect {
    let w = (width * s).min((pane.w - 2.0 * CHIP_INSET * s).max(0.0));
    Rect::new(pane.x + pane.w - CHIP_INSET * s - w, pane.y + CHIP_INSET * s, w, CHIP_H * s)
}

/// Where the view of a preview goes, in points from the window content's
/// top left: the pane's text area `text` (its rect less the padding, in
/// physical pixels at scale `s`), starting below the chip of the pane
/// whose outer rect is `pane`. `None` when nothing of it is left.
pub fn view_frame(pane: Rect, text: Rect, s: f32) -> Option<Frame> {
    let s = f64::from(s.max(0.1));
    let top = f64::from(pane.y) + f64::from(CHIP_INSET + CHIP_H + CHIP_GAP) * s;
    let y = f64::from(text.y).max(top);
    let bottom = f64::from(text.y + text.h);
    let frame = Frame { x: f64::from(text.x) / s, y: y / s, w: f64::from(text.w) / s, h: (bottom - y) / s };
    (frame.w >= 1.0 && frame.h >= 1.0).then_some(frame)
}

/// Which view to let go, to make room for one more: the one shown longest
/// ago among those not on screen; `None` while fewer than `MAX_VIEWS` are
/// kept, or all are on screen. Each is (pane, last shown, on screen).
pub fn evict(views: &[(u64, Instant, bool)]) -> Option<u64> {
    if views.len() < MAX_VIEWS {
        return None;
    }
    views.iter().filter(|v| !v.2).min_by_key(|v| v.1).map(|v| v.0)
}

/// What a file is on disk, to tell when it changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
    inode: u64,
}

impl Stamp {
    /// `None` when the file cannot be looked at.
    pub fn of(path: &Path) -> Option<Stamp> {
        use std::os::unix::fs::MetadataExt;
        let meta = std::fs::metadata(path).ok()?;
        Some(Stamp { len: meta.len(), modified: meta.modified().ok(), inode: meta.ino() })
    }
}

/// When the shown previews are next looked at, given when they last were;
/// `None` (no timer at all) when none is shown in a focused window.
pub fn next_look(any_shown: bool, last: Option<Instant>, now: Instant) -> Option<Instant> {
    any_shown.then(|| last.map_or(now + LOOK, |at| at + LOOK))
}

/// The renders of one preview's page: one at a time, the latest asked for
/// wins. A render asked for while one runs stops that one (its flag is
/// set) and starts when it ends. Dropped, it stops the one running.
#[derive(Debug, Default)]
pub struct Renders {
    running: Option<Arc<AtomicBool>>,
    again: bool,
}

impl Renders {
    /// A render is asked for: its stop flag when it starts now, `None`
    /// when it waits for the one running, which is told to stop.
    pub fn ask(&mut self) -> Option<Arc<AtomicBool>> {
        if let Some(running) = &self.running {
            running.store(true, Ordering::Relaxed);
            self.again = true;
            return None;
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.running = Some(stop.clone());
        Some(stop)
    }

    /// The running render ended: whether its page is the one to show
    /// (false when another was asked for meanwhile: start that one).
    pub fn done(&mut self) -> bool {
        self.running = None;
        !std::mem::take(&mut self.again)
    }
}

impl Drop for Renders {
    fn drop(&mut self) {
        if let Some(running) = &self.running {
            running.store(true, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(k: NamedKey) -> Key {
        Key::Named(k)
    }

    #[test]
    fn plain_keys_scroll_and_nothing_reaches_the_editor() {
        let none = ModifiersState::empty();
        let shift = ModifiersState::SHIFT;
        assert_eq!(key_use(&named(NamedKey::ArrowDown), none, None), KeyUse::Scroll(Scroll::LineDown));
        assert_eq!(key_use(&named(NamedKey::ArrowUp), none, None), KeyUse::Scroll(Scroll::LineUp));
        assert_eq!(key_use(&named(NamedKey::PageDown), none, None), KeyUse::Scroll(Scroll::PageDown));
        assert_eq!(key_use(&named(NamedKey::PageUp), none, None), KeyUse::Scroll(Scroll::PageUp));
        assert_eq!(key_use(&named(NamedKey::Home), none, None), KeyUse::Scroll(Scroll::Top));
        assert_eq!(key_use(&named(NamedKey::End), none, None), KeyUse::Scroll(Scroll::Bottom));
        assert_eq!(key_use(&named(NamedKey::Space), none, None), KeyUse::Scroll(Scroll::PageDown));
        assert_eq!(key_use(&named(NamedKey::Space), shift, None), KeyUse::Scroll(Scroll::PageUp));
        assert_eq!(key_use(&Key::Character(" ".into()), shift, None), KeyUse::Scroll(Scroll::PageUp));
        assert_eq!(key_use(&named(NamedKey::Escape), none, None), KeyUse::Leave);
        // Typing, Enter, Tab, Backspace, Ctrl and Option keys: nothing.
        for key in [
            Key::Character("a".into()),
            Key::Character("q".into()),
            named(NamedKey::Enter),
            named(NamedKey::Tab),
            named(NamedKey::Backspace),
            named(NamedKey::Delete),
            named(NamedKey::ArrowLeft),
            named(NamedKey::F5),
        ] {
            assert_eq!(key_use(&key, none, None), KeyUse::Swallow, "{key:?}");
            assert_eq!(key_use(&key, shift, None), KeyUse::Swallow, "{key:?}");
        }
        for mods in [ModifiersState::CONTROL, ModifiersState::ALT] {
            for key in [Key::Character("c".into()), named(NamedKey::ArrowDown), named(NamedKey::Escape)] {
                assert_eq!(key_use(&key, mods, None), KeyUse::Swallow, "{key:?} {mods:?}");
            }
        }
    }

    #[test]
    fn cmd_keys_act_on_the_preview_or_run_as_anywhere() {
        let cmd = ModifiersState::SUPER;
        let c = Key::Character("x".into());
        let with = |a| key_use(&c, cmd, Some(a));
        assert_eq!(with(Action::Copy), KeyUse::Copy);
        assert_eq!(with(Action::SelectAll), KeyUse::SelectAll);
        assert_eq!(with(Action::FontBigger), KeyUse::Zoom(1));
        assert_eq!(with(Action::FontSmaller), KeyUse::Zoom(-1));
        assert_eq!(with(Action::FontReset), KeyUse::Zoom(0));
        assert_eq!(with(Action::Reload), KeyUse::Reload);
        assert_eq!(with(Action::TogglePreview), KeyUse::Leave);
        assert_eq!(with(Action::ScrollTop), KeyUse::Scroll(Scroll::Top));
        assert_eq!(with(Action::PromptNext), KeyUse::Scroll(Scroll::Bottom));
        for a in [Action::Paste, Action::Find, Action::FindNext, Action::FindPrev, Action::ClearScrollback] {
            assert_eq!(with(a), KeyUse::Swallow, "{a:?}");
        }
        for a in [
            Action::NewTab,
            Action::ClosePane,
            Action::ToggleFinder,
            Action::SelectTab(2),
            Action::Quit,
            Action::SplitRight,
            Action::ToggleSidebar,
            Action::NextTab,
        ] {
            assert_eq!(with(a), KeyUse::Run(a), "{a:?}");
        }
        // ⌘S, ⌘Z, ⌘← (the editor's, not NyX's): nothing.
        assert_eq!(key_use(&Key::Character("s".into()), cmd, None), KeyUse::Swallow);
        assert_eq!(key_use(&named(NamedKey::ArrowLeft), cmd, None), KeyUse::Swallow);
    }

    #[test]
    fn one_render_at_a_time_and_the_latest_wins() {
        let mut r = Renders::default();
        let first = r.ask().unwrap();
        // Saves while it runs: it is told to stop, one more waits.
        assert!(r.ask().is_none() && r.ask().is_none());
        assert!(first.load(Ordering::Relaxed));
        // Its page is not shown; the next starts, alone.
        assert!(!r.done());
        let second = r.ask().unwrap();
        assert!(!second.load(Ordering::Relaxed));
        assert!(r.done());
        // Let go while one runs: that one stops.
        let third = r.ask().unwrap();
        drop(r);
        assert!(third.load(Ordering::Relaxed));
    }

    #[test]
    fn zoom_goes_by_steps() {
        assert_eq!(zoom_step(1.0, 1), 1.1);
        assert_eq!(zoom_step(1.0, -1), 0.9);
        assert_eq!(zoom_step(1.3, 0), 1.0);
        assert_eq!(zoom_step(3.0, 1), 3.0);
        assert_eq!(zoom_step(0.5, -1), 0.5);
        assert_eq!(zoom_step(1.2, 1), 1.25);
    }

    #[test]
    fn covered_or_hidden_tabs_hide_the_view() {
        assert!(shown(true, false, false, false));
        assert!(!shown(false, false, false, false));
        assert!(!shown(true, true, false, false));
        assert!(!shown(true, false, true, false));
        assert!(!shown(true, false, false, true));
    }

    #[test]
    fn the_view_fills_the_text_area_below_the_chip() {
        // A pane at (100, 92) of 800 × 500 px at scale 2, 14 pt padding.
        let pane = Rect::new(100.0, 92.0, 800.0, 500.0);
        let text = Rect::new(128.0, 120.0, 744.0, 444.0);
        let f = view_frame(pane, text, 2.0).unwrap();
        assert_eq!(f.x, 64.0);
        assert_eq!(f.w, 372.0);
        // Below the chip: 6 + 20 + 4 points under the pane's top.
        assert_eq!(f.y, 46.0 + 30.0);
        assert_eq!(f.y + f.h, 282.0);
        // A big padding leaves the text area as it is.
        let deep = Rect::new(100.0, 92.0 + 80.0, 800.0, 300.0);
        assert_eq!(view_frame(pane, deep, 2.0).unwrap().y, 86.0);
        // At scale 1.
        let f = view_frame(Rect::new(0.0, 46.0, 400.0, 300.0), Rect::new(14.0, 60.0, 372.0, 272.0), 1.0).unwrap();
        assert_eq!((f.x, f.y, f.w, f.h), (14.0, 76.0, 372.0, 256.0));
        // Nothing left: no view.
        assert_eq!(view_frame(Rect::new(0.0, 0.0, 100.0, 20.0), Rect::new(0.0, 0.0, 100.0, 20.0), 1.0), None);
        // The chip sits inside the pane's top right corner.
        let c = chip_rect(pane, 2.0, 60.0);
        assert_eq!((c.x, c.y, c.w, c.h), (100.0 + 800.0 - 12.0 - 120.0, 104.0, 120.0, 40.0));
        assert!(chip_rect(Rect::new(0.0, 0.0, 10.0, 100.0), 1.0, 60.0).w == 0.0);
    }

    #[test]
    fn the_view_shown_longest_ago_and_off_screen_goes() {
        let t = Instant::now();
        let at = |s: u64| t + Duration::from_secs(s);
        let few: Vec<_> = (0..MAX_VIEWS as u64 - 1).map(|i| (i, at(i), false)).collect();
        assert_eq!(evict(&few), None);
        let mut full: Vec<_> = (0..MAX_VIEWS as u64).map(|i| (i, at(10 + i), false)).collect();
        full[3].1 = at(1);
        assert_eq!(evict(&full), Some(3));
        full[3].2 = true;
        assert_eq!(evict(&full), Some(0));
        for v in &mut full {
            v.2 = true;
        }
        assert_eq!(evict(&full), None);
    }

    #[test]
    fn files_are_looked_at_only_while_a_preview_shows() {
        let now = Instant::now();
        assert_eq!(next_look(false, None, now), None);
        assert_eq!(next_look(false, Some(now), now), None);
        assert_eq!(next_look(true, None, now), Some(now + LOOK));
        assert_eq!(next_look(true, Some(now), now + Duration::from_millis(300)), Some(now + LOOK));
        let dir = std::env::temp_dir().join(format!("nyx-stamp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a.md");
        std::fs::write(&f, "one").unwrap();
        let a = Stamp::of(&f).unwrap();
        assert_eq!(Stamp::of(&f), Some(a));
        std::fs::write(&f, "three").unwrap();
        assert_ne!(Stamp::of(&f), Some(a));
        assert_eq!(Stamp::of(&dir.join("gone.md")), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
