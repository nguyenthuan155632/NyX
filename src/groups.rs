//! Tab groups: every tab is a terminal session, a file or a web page. A
//! window keeps one list of tabs, all its sessions first, then all its
//! files, then its web pages, so the tab bar, ⌘1–9, `nyx tabs` and the
//! saved session share one order.

/// The group a tab is in.
/// The order here is the order they show in: sessions, files, web pages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// A shell, or anything else that is not a file NyX opened.
    #[default]
    Session,
    /// A file NyX opened in an editor or shows as a preview (finder,
    /// sidebar, ⌘-click, `nyx preview`, or restored from the session).
    File,
    /// A web page.
    Web,
}

impl Kind {
    /// Every group, in the order they show in.
    pub const ALL: [Kind; 3] = [Kind::Session, Kind::File, Kind::Web];
    /// How many groups there are: the size of a table by `index`.
    pub const COUNT: usize = Kind::ALL.len();

    /// As `nyx tabs` prints it.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Session => "session",
            Kind::File => "file",
            Kind::Web => "web",
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }
}

/// A tab's group from the kinds of its panes in reading order: the first
/// pane's. A split made beside an editor or a page keeps the tab in its
/// group; once that pane is gone the next one decides.
pub fn kind(panes: impl IntoIterator<Item = Kind>) -> Kind {
    panes.into_iter().next().unwrap_or_default()
}

/// Whether a pane NyX started is of the kind `File`: it runs an
/// editor on a file, or `nyx view` on an image (a preview with no source).
pub fn opens_file(editor: Option<crate::startup::Editor>) -> bool {
    editor.is_some()
}

/// Puts the groups in the order of `Kind`, each keeping its own order;
/// `active` follows its tab. True if a tab moved.
pub fn regroup<T>(tabs: &mut Vec<T>, active: &mut usize, kind: impl Fn(&T) -> Kind) -> bool {
    let kinds: Vec<Kind> = tabs.iter().map(&kind).collect();
    if kinds.windows(2).all(|w| w[0] <= w[1]) {
        return false;
    }
    let mut order: Vec<usize> = (0..tabs.len()).collect();
    order.sort_by_key(|&i| kinds[i]);
    let mut taken: Vec<Option<T>> = tabs.drain(..).map(Some).collect();
    for &i in &order {
        if let Some(t) = taken[i].take() {
            tabs.push(t);
        }
    }
    if let Some(at) = order.iter().position(|&i| i == *active) {
        *active = at;
    }
    true
}

/// The active tab once tab `closed` of `kinds` (each tab's group, before
/// the close) is gone, by its index after the close; `active` is the index
/// before. Closing the active tab moves to the next tab of its group, else
/// the one before it in its group, else the next tab (the one before at
/// the end). `None` when no tab is left.
pub fn after_close(kinds: &[Kind], active: usize, closed: usize) -> Option<usize> {
    let left = kinds.len().checked_sub(1).filter(|&n| n > 0 && closed < kinds.len())?;
    if closed != active {
        return Some(if closed < active { active - 1 } else { active.min(left - 1) });
    }
    let kind = kinds[closed];
    if kinds.get(closed + 1) == Some(&kind) {
        Some(closed)
    } else if closed > 0 && kinds[closed - 1] == kind {
        Some(closed - 1)
    } else {
        Some(closed.min(left - 1))
    }
}

/// The tab of each group that was active last, by tab id, to come back to
/// from that group's folded chip.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Recent {
    last: [Option<u64>; Kind::COUNT],
}

impl Recent {
    /// Tab `id`, of group `kind`, is active.
    pub fn note(&mut self, kind: Kind, id: u64) {
        self.last[kind.index()] = Some(id);
    }

    /// The index in `tabs` (id and group of each) of group `kind`'s tab
    /// active last; when that one is gone or changed group, the group's
    /// last tab. `None` for an empty group.
    pub fn pick(&self, kind: Kind, tabs: &[(u64, Kind)]) -> Option<usize> {
        self.last[kind.index()]
            .and_then(|id| tabs.iter().position(|&t| t == (id, kind)))
            .or_else(|| tabs.iter().rposition(|t| t.1 == kind))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_pane_decides() {
        for k in Kind::ALL {
            assert_eq!(kind([k]), k);
        }
        // A shell split beside the editor or the page: still its tab.
        assert_eq!(kind([Kind::File, Kind::Session]), Kind::File);
        assert_eq!(kind([Kind::Web, Kind::Session, Kind::File]), Kind::Web);
        // That pane closed, or a shell on the left: a session.
        assert_eq!(kind([Kind::Session, Kind::File]), Kind::Session);
        assert_eq!(kind([Kind::Session, Kind::Web]), Kind::Session);
        assert_eq!(kind(std::iter::empty()), Kind::Session);
        assert_eq!(Kind::ALL.map(Kind::name), ["session", "file", "web"]);
    }

    /// `ALL` lists each group once, at its index, in the order they sort.
    #[test]
    fn all_is_in_order() {
        for (i, k) in Kind::ALL.into_iter().enumerate() {
            assert_eq!(k.index(), i);
        }
        assert!(Kind::ALL.is_sorted());
    }

    #[test]
    fn image_views_are_files() {
        use crate::startup::Editor;
        for editor in [Editor::Builtin, Editor::External, Editor::View] {
            assert!(opens_file(Some(editor)), "{editor:?}");
        }
        assert!(!opens_file(None));
    }

    #[test]
    fn interleaved_tabs_are_sorted_stably() {
        use Kind::*;
        let mut tabs = vec![(5, Web), (0, File), (1, Session), (2, File), (6, Web), (3, Session), (4, Session)];
        let mut active = 3;
        assert!(regroup(&mut tabs, &mut active, |t| t.1));
        assert_eq!(tabs.iter().map(|t| t.0).collect::<Vec<_>>(), [1, 3, 4, 0, 2, 5, 6]);
        assert_eq!(tabs[active].0, 2);
        // Already in order: nothing moves.
        assert!(!regroup(&mut tabs, &mut active, |t| t.1));
        let mut empty: Vec<(u8, Kind)> = Vec::new();
        let mut a = 0;
        assert!(!regroup(&mut empty, &mut a, |t| t.1));
    }

    #[test]
    fn recent_tab_per_group() {
        use Kind::*;
        let mut r = Recent::default();
        let tabs = [(10, Session), (11, Session), (20, File), (21, File)];
        // Nothing noted yet: the group's last tab.
        assert_eq!(r.pick(Session, &tabs), Some(1));
        assert_eq!(r.pick(File, &tabs), Some(3));
        r.note(Session, 10);
        r.note(File, 20);
        r.note(File, 21);
        r.note(File, 20);
        assert_eq!(r.pick(Session, &tabs), Some(0));
        assert_eq!(r.pick(File, &tabs), Some(2));
        // Gone: the last of the group. Changed group: not this group's.
        let fewer = [(11, Session), (21, File)];
        assert_eq!(r.pick(Session, &fewer), Some(0));
        let moved = [(10, Session), (11, Session), (20, Session)];
        assert_eq!(r.pick(File, &moved), None);
        assert_eq!(r.pick(Session, &moved), Some(0));
        assert_eq!(r.pick(File, &[]), None);
        // The web pages have their own.
        let tabs = [(10, Session), (20, File), (30, Web), (31, Web)];
        assert_eq!(r.pick(Web, &tabs), Some(3));
        r.note(Web, 30);
        assert_eq!(r.pick(Web, &tabs), Some(2));
        assert_eq!(r.pick(File, &tabs), Some(1));
        assert_eq!(r.pick(Web, &tabs[..2]), None);
    }

    #[test]
    fn closing_the_active_tab_stays_in_its_group() {
        use Kind::*;
        let k = [Session, Session, File];
        // The last session closed: the session before it, not the file.
        assert_eq!(after_close(&k, 1, 1), Some(0));
        // The first session: the next session.
        assert_eq!(after_close(&k, 0, 0), Some(0));
        // The only file: the last session.
        assert_eq!(after_close(&k, 2, 2), Some(1));
        let k = [Session, File, File, File];
        assert_eq!(after_close(&k, 1, 1), Some(1));
        assert_eq!(after_close(&k, 3, 3), Some(2));
        // The only session: the first file.
        assert_eq!(after_close(&k, 0, 0), Some(0));
        // Another tab closed: the active tab stays active.
        assert_eq!(after_close(&k, 2, 0), Some(1));
        assert_eq!(after_close(&k, 2, 3), Some(2));
        assert_eq!(after_close(&k, 0, 3), Some(0));
        let k = [Session, File, Web, Web];
        assert_eq!(after_close(&k, 2, 2), Some(2));
        assert_eq!(after_close(&k, 3, 3), Some(2));
        // The only file: the web page after it. The only page: the file.
        assert_eq!(after_close(&k, 1, 1), Some(1));
        assert_eq!(after_close(&k[..3], 2, 2), Some(1));
        // The last tab, or a tab out of range.
        assert_eq!(after_close(&[File], 0, 0), None);
        assert_eq!(after_close(&[], 0, 0), None);
        assert_eq!(after_close(&k, 0, 4), None);
    }

    /// Every close leaves an active tab that is the same tab when another
    /// one closed, and one of the closed tab's group when it has others.
    #[test]
    fn after_close_matches_a_model() {
        for seed in 1..300u64 {
            let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
            let kinds: Vec<Kind> = Kind::ALL.into_iter().flat_map(|k| std::iter::repeat_n(k, r.below(5))).collect();
            if kinds.len() < 2 {
                continue;
            }
            let active = r.below(kinds.len());
            let closed = r.below(kinds.len());
            let next = after_close(&kinds, active, closed).expect("a tab left");
            let mut after = kinds.clone();
            after.remove(closed);
            assert!(next < after.len(), "seed {seed}");
            if closed != active {
                let same = if closed < active { active - 1 } else { active };
                assert_eq!(next, same, "seed {seed}");
            } else if after.contains(&kinds[closed]) {
                assert_eq!(after[next], kinds[closed], "seed {seed}");
            }
        }
    }

    struct Rng(u64);
    impl Rng {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % n.max(1) as u64) as usize
        }
    }

    /// Adding, closing, selecting tabs and tabs changing group, the way
    /// the app does it (push, then regroup), against a model that inserts
    /// each tab where it belongs.
    #[test]
    fn order_matches_a_model() {
        for seed in 1..500u64 {
            let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
            let mut tabs: Vec<(u64, Kind)> = Vec::new();
            let mut active = 0;
            let mut model: Vec<(u64, Kind)> = Vec::new();
            let mut model_active: Option<u64> = None;
            let mut recent = Recent::default();
            let mut next = 0;
            for _ in 0..80 {
                match r.below(5) {
                    0 | 1 => {
                        let kind = Kind::ALL[r.below(Kind::COUNT)];
                        tabs.push((next, kind));
                        active = tabs.len() - 1;
                        regroup(&mut tabs, &mut active, |t| t.1);
                        let at = model.iter().rposition(|t| t.1 <= kind).map_or(0, |i| i + 1);
                        model.insert(at, (next, kind));
                        model_active = Some(next);
                        next += 1;
                    }
                    2 if !tabs.is_empty() => {
                        let i = r.below(tabs.len());
                        let gone = tabs.remove(i).0;
                        if i < active || active >= tabs.len() {
                            active = active.saturating_sub(1);
                        }
                        let at = model.iter().position(|t| t.0 == gone).unwrap();
                        model.remove(at);
                        if model_active == Some(gone) {
                            model_active = model.get(at.min(model.len().saturating_sub(1))).map(|t| t.0);
                        }
                    }
                    3 if !tabs.is_empty() => {
                        // A split tab loses its editor or its page: a
                        // session now.
                        let i = r.below(tabs.len());
                        let id = tabs[i].0;
                        tabs[i].1 = Kind::Session;
                        regroup(&mut tabs, &mut active, |t| t.1);
                        let at = model.iter().position(|t| t.0 == id).unwrap();
                        let t = model.remove(at);
                        if t.1 != Kind::Session {
                            let to = model.iter().rposition(|t| t.1 == Kind::Session).map_or(0, |i| i + 1);
                            model.insert(to, (id, Kind::Session));
                        } else {
                            model.insert(at, t);
                        }
                    }
                    _ if !tabs.is_empty() => {
                        active = r.below(tabs.len());
                        model_active = Some(tabs[active].0);
                    }
                    _ => {}
                }
                if let Some(t) = tabs.get(active) {
                    recent.note(t.1, t.0);
                }
                assert_eq!(tabs, model, "seed {seed}");
                assert!(tabs.windows(2).all(|w| w[0].1 <= w[1].1), "seed {seed}");
                assert_eq!(tabs.get(active).map(|t| t.0), model_active, "seed {seed}");
                for kind in Kind::ALL {
                    let pick = recent.pick(kind, &tabs);
                    assert_eq!(pick.is_some(), tabs.iter().any(|t| t.1 == kind), "seed {seed}");
                    assert!(pick.is_none_or(|i| tabs[i].1 == kind), "seed {seed}");
                }
                if let Some(t) = tabs.get(active) {
                    assert_eq!(recent.pick(t.1, &tabs), Some(active), "seed {seed}");
                }
            }
        }
    }
}
