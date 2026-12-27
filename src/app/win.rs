use super::*;

impl Tab {
    pub(super) fn new(tree: Tree, focus: u64) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Tab {
            id: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            tree,
            focus,
            name: None,
            rename: None,
            bigger: None,
            hidden: Vec::new(),
        }
    }

    /// The pane that fills the tab now.
    pub(super) fn filled(&self) -> Option<u64> {
        self.bigger.filter(|_| webpanes::fills(self.bigger, self.focus, &self.tree.ids()))
    }

    /// Whether pane `id` fills the tab; `None` when there is no other.
    pub(super) fn bigger(&self, id: u64) -> Option<bool> {
        (self.tree.len() > 1).then(|| self.filled() == Some(id))
    }

    /// The web panes that are out of sight now.
    pub(super) fn hidden(&self) -> Vec<u64> {
        webpanes::out_of_sight(&self.hidden, self.focus, &self.tree.ids())
    }

    /// The panes that show.
    pub(super) fn showing(&self) -> Vec<u64> {
        if let Some(id) = self.filled() {
            return vec![id];
        }
        let hidden = self.hidden();
        self.tree.ids().into_iter().filter(|id| !hidden.contains(id)).collect()
    }

    /// The panes that show, and where, in `content`.
    pub(super) fn layout(&self, content: Rect) -> Vec<(u64, Rect)> {
        match self.filled() {
            Some(id) => vec![(id, content)],
            None => self.tree.layout_without(content, PANE_GAP, &self.hidden()),
        }
    }
}

/// When to draw again a frame that was not shown, the `missed`th in a row:
/// 8 ms after the first, then backing off to a second. Said to be out of
/// sight, every second, for the first `OCCLUDED_TRIES` misses: macOS can
/// say a window at the back is occluded while it is still in view (or
/// captured), and its `Occluded(false)` may never come, so an answer or a
/// timer that asked for a frame would otherwise show only at the next
/// input. After that it waits for the next request.
pub(crate) fn retry_at(missed: u32, occluded: bool, now: Instant) -> Option<Instant> {
    if missed == 0 || (occluded && missed > OCCLUDED_TRIES) {
        return None;
    }
    if occluded {
        return Some(now + Duration::from_millis(1000));
    }
    let ms = 8u64 << missed.min(8).saturating_sub(1);
    Some(now + Duration::from_millis(ms.min(1000)))
}

/// Frames tried again, a second apart, for a window said to be occluded.
pub(crate) const OCCLUDED_TRIES: u32 = 16;

/// The Git panel's part of the chrome's key: none while it is hidden. No
/// view is built for it.
pub(crate) fn git_key(git: &gitpanel::Watched, now: SystemTime) -> Option<GitKey> {
    let minute = now.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs() / 60);
    git.open.then(|| GitKey { rev: git.rev(), minute })
}

impl Win {
    /// Orders windows from back to front: the focused one, else the one
    /// focused last, is in front.
    pub(super) fn recency(&self) -> (bool, Instant) {
        (self.focused, self.focused_at)
    }

    /// Remember the window's frame, unless it is fullscreen now.
    pub(super) fn note_windowed_frame(&mut self) {
        if self.window.fullscreen().is_none()
            && let Some(frame) = window_frame(&self.window)
        {
            self.windowed_frame = Some(frame);
        }
    }

    /// The frame the session saves for this window.
    pub(super) fn saved_frame(&self) -> Option<Frame> {
        frame_to_save(
            window_frame(&self.window),
            self.window.fullscreen().is_some(),
            self.windowed_frame,
        )
    }

    pub(super) fn scale(&self) -> f32 {
        self.window.scale_factor() as f32
    }

    /// The area the panes share: beside the sidebar and the docked Git
    /// panel, between the bars.
    pub(super) fn content(&self) -> Rect {
        let mut content = ui::content_rect(
            self.size.width as f32,
            self.size.height as f32,
            self.scale(),
        );
        content.w = (content.w - self.git_px()).max(0.0);
        ui::panes_rect(content, self.sidebar_px())
    }

    /// Width the sidebar takes, in pixels; 0 when it is not shown. It
    /// shares with the panes what the Git panel leaves.
    pub(super) fn sidebar_px(&self) -> f32 {
        let s = self.scale();
        let room = (self.size.width as f32 - self.git_px()) / s;
        (sidebar::shown_width(self.sidebar.open, self.sidebar.width, room) * s).round()
    }

    /// Width the Git panel takes from the panes, in pixels: 0 when it is
    /// hidden or lies over them.
    pub(super) fn git_px(&self) -> f32 {
        let s = self.scale();
        (gitpanel::docked(self.git.open, self.size.width as f32 / s) * s).round()
    }

    /// The Git panel is shown and has the keys.
    pub(super) fn git_keys(&self) -> bool {
        self.git.keys()
    }

    /// The sidebar is shown and has the keys.
    pub(super) fn sidebar_keys(&self) -> bool {
        self.sidebar.focused && self.sidebar_px() > 0.0
    }

    /// Whether an input method may compose what is typed in this window,
    /// `preview` telling whether the focused pane shows a preview (or a web
    /// page whose address is not being edited). Not
    /// while chrome that takes letters as keys has them with no text field
    /// open in it (the Git panel's lists, the sidebar's tree and menu, a
    /// preview): an input method such as Vietnamese Telex would hold those
    /// letters back as composing text, so they would act late, or be
    /// typed into the shell once the pane has the keys again. The order is
    /// the one `App::key` hands keys out in.
    pub(super) fn ime_wanted(&self, preview: bool) -> bool {
        if self.tabs.iter().any(|t| t.rename.is_some()) {
            return true;
        }
        if self.menu_open() {
            return false;
        }
        if self.sidebar.edit.is_some() || self.finder.is_some() || self.history.is_some() {
            return true;
        }
        if self.list_open() {
            return false;
        }
        if self.pilot_keys() {
            return true;
        }
        if self.git_keys() {
            return self.git.editing();
        }
        if self.sidebar_keys() {
            return false;
        }
        self.find.is_some() || !preview
    }

    /// The browser workers or the phones lie over the panes, and have the keys.
    pub(super) fn list_open(&self) -> bool {
        self.workers.open || self.phone.open
    }

    /// What of NyX gets a key, `escape` or another, in the order of
    /// `App::key`.
    pub(super) fn taker(&self, escape: bool) -> held::Taker {
        use held::Taker;
        if self.tabs.iter().any(|t| t.rename.is_some()) {
            Taker::Rename
        } else if self.popup.is_some() {
            Taker::Popup
        } else {
            self.taker_under_popup(escape)
        }
    }

    /// The same for what lies under an open popup.
    pub(super) fn taker_under_popup(&self, escape: bool) -> held::Taker {
        use held::Taker;
        if self.sidebar.menu.is_some() {
            Taker::SidebarMenu
        } else if self.sidebar.edit.is_some() {
            Taker::SidebarField
        } else if self.finder.is_some() {
            Taker::Finder
        } else if self.history.is_some() {
            Taker::History
        } else if self.workers.open {
            Taker::Workers
        } else if self.phone.open {
            Taker::Phone
        } else if self.glass_open && escape {
            Taker::Glass
        } else if self.pilot_keys() {
            Taker::Pilot
        } else {
            self.taker_under_pilot()
        }
    }

    /// The same for what has the keys once the draft of Pilot has them no more.
    pub(super) fn taker_under_pilot(&self) -> held::Taker {
        use held::Taker;
        if self.git_keys() {
            Taker::Git
        } else if self.sidebar_keys() {
            Taker::Tree
        } else if self.find_keys() {
            Taker::Find
        } else {
            Taker::Below
        }
    }

    /// The search field is on the focused pane, so it has the keys.
    fn find_keys(&self) -> bool {
        self.find.as_ref().is_some_and(|find| self.tabs.get(self.active).is_some_and(|t| t.focus == find.pane))
    }

    /// The search field, the sidebar or the Git panel has the keys, or would
    /// have them without Pilot.
    pub(super) fn beside_keys(&self) -> bool {
        self.git_keys() || self.sidebar_keys() || self.find_keys()
    }

    /// Pilot is open and its instruction has the keys, of what lies under
    /// the palettes and menus.
    pub(super) fn pilot_keys(&self) -> bool {
        self.pilot.as_ref().is_some_and(|p| p.has_keys(self.beside_keys()))
    }

    /// Pilot is open and a click on a pane picks.
    pub(super) fn picks(&self) -> bool {
        self.pilot.as_ref().is_some_and(crate::pilot::Pilot::picks)
    }

    /// A menu is open: the sidebar's, or one of the title bar or a page's
    /// address row.
    pub(super) fn menu_open(&self) -> bool {
        self.sidebar.menu.is_some() || self.popup.is_some()
    }

    /// The pointer is over `hit`: its tip shows once it rests there.
    pub(super) fn tip_over(&mut self, hit: Hit) {
        if self.tips.over(Some(hit).filter(|&hit| commands::has_tip(hit)), Instant::now()) {
            self.window.request_redraw();
        }
    }

    /// The tip goes until the pointer comes to a button again.
    pub(super) fn drop_tip(&mut self) {
        if self.tips.put_away() {
            self.window.request_redraw();
        }
    }

    /// Whether something of NyX other than the focused pane has the keys,
    /// or hides its page: a field, a list or an overlay.
    pub(super) fn busy(&self) -> bool {
        self.keys_elsewhere() || self.glass_open
    }

    /// Whether what is typed goes to something of NyX other than the focused
    /// pane. The glass controls take only Esc.
    pub(super) fn keys_elsewhere(&self) -> bool {
        self.tabs.iter().any(|t| t.rename.is_some())
            || self.menu_open()
            || self.sidebar.edit.is_some()
            || self.finder.is_some()
            || self.history.is_some()
            || self.list_open()
            || self.find.is_some()
            || self.pilot_keys()
            || self.git_keys()
            || self.sidebar_keys()
    }

    /// Whether something NyX draws lies over the panes, or the window is
    /// out of sight: a web view would hide it, so none shows.
    pub(super) fn panes_covered(&self) -> bool {
        self.all_covered() || (self.git.open && self.git.mode() == ui::git::Mode::Overlay)
    }

    /// The same, but for the Git panel over the panes' right side only.
    pub(super) fn all_covered(&self) -> bool {
        let pilot = self.pilot.as_ref().is_some_and(crate::pilot::Pilot::covers);
        let over = self.finder.is_some() || self.history.is_some() || self.list_open() || self.menu_open() || pilot;
        let git = self.git.open && self.git.mode() == ui::git::Mode::Full;
        !previewing::shown(true, over || git, self.glass_open, self.occluded)
    }

    /// Where the Git panel lies over the panes, when it does.
    pub(super) fn git_over(&self) -> Option<Rect> {
        let (_, layout) = self.chrome.as_ref().filter(|_| self.git.open && self.git.mode() == ui::git::Mode::Overlay)?;
        layout.hits.iter().find(|(_, hit)| *hit == Hit::Git).map(|(rect, _)| *rect)
    }

    pub(super) fn pos(&self) -> (f32, f32) {
        (self.cursor.x as f32, self.cursor.y as f32)
    }

    pub(super) fn hit(&self, x: f32, y: f32) -> Hit {
        self.chrome
            .as_ref()
            .map_or(Hit::None, |(_, layout)| layout.hit(x, y))
    }

    /// Put the hover on what the chrome as laid out last has under the
    /// pointer (nothing while it is outside the window, or dragging);
    /// a redraw is asked for when it changed. The chrome moves under a
    /// still mouse (a tab closed, the list scrolled, the panel laid out
    /// anew), and a drag ends where the hover was not followed.
    pub(super) fn refresh_hover(&mut self) {
        let hit = if self.cursor_in && self.drag.is_none() {
            self.hovered(self.pos())
        } else if self.cursor_in {
            self.hover
        } else {
            Hit::None
        };
        if hit != self.hover {
            self.hover = hit;
            self.tip_over(hit);
            self.window.request_redraw();
            // The panel's link moved from under the pointer: the hand goes
            // with it (while ⌘ is held a pane's link has it, which
            // `update_link_hover` keeps).
            if self.icon == CursorIcon::Pointer && !matches!(hit, Hit::GitLink(_)) && !self.mods.super_key() {
                let (x, y) = self.pos();
                let text = self.cursor_in && hit == Hit::None && self.pane_at(x, y).is_some() && self.divider_at(x, y).is_none();
                set_icon(self, if text { CursorIcon::Text } else { CursorIcon::Default });
            }
        }
    }

    pub(super) fn pane_at(&self, x: f32, y: f32) -> Option<u64> {
        self.rects
            .iter()
            .find(|(_, r)| r.contains(x, y))
            .map(|(id, _)| *id)
    }

    pub(super) fn divider_at(&self, x: f32, y: f32) -> Option<Divider> {
        let tab = self.tabs.get(self.active).filter(|t| t.filled().is_none())?;
        let grab = 3.0 * self.scale();
        tab.tree
            .dividers(self.content(), PANE_GAP, &tab.hidden())
            .into_iter()
            .find(|d| {
                let r = d.rect;
                Rect::new(r.x - grab, r.y - grab, r.w + 2.0 * grab, r.h + 2.0 * grab).contains(x, y)
            })
    }
}
