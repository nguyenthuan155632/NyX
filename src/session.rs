//! Saved session: the windows, tabs, splits and working directories that
//! were open, so the next start can bring them back. Running programs and
//! scrollback are not saved.
//!
//! Stored in ~/Library/Application Support/Nyx/session.toml. A missing,
//! unreadable or older-format file is ignored.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::panes::{Split, Tree, Walk};

/// Format version; a file with any other version is ignored.
pub const VERSION: u32 = 1;

/// Smallest window restored, in points.
const MIN_WIDTH: f64 = 200.0;
const MIN_HEIGHT: f64 = 120.0;
/// How much of a window's top edge (where the title bar is) must be on a
/// screen for its position to be kept, in points.
const TITLE_BAR: f64 = 28.0;
const MIN_VISIBLE: f64 = 80.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub version: u32,
    #[serde(default)]
    pub windows: Vec<WindowState>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowState {
    /// Outer position and inner size, in points.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<Frame>,
    /// The sidebar: shown or not, and how wide.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sidebar: Option<SidebarState>,
    /// Index of the active tab.
    #[serde(default)]
    pub active: usize,
    pub tabs: Vec<TabState>,
}

/// A window's sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SidebarState {
    #[serde(default)]
    pub open: bool,
    /// In points.
    #[serde(default = "sidebar_width")]
    pub width: f32,
}

fn sidebar_width() -> f32 {
    crate::sidebar::DEFAULT_WIDTH
}

/// A rectangle in points: a window frame or a screen.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TabState {
    /// The name the tab was given, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Index of the focused pane, in reading order.
    #[serde(default)]
    pub focus: usize,
    /// The split tree in preorder: a split is followed by its two children.
    pub panes: Vec<Node>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Node {
    Split {
        split: SplitDir,
        ratio: f32,
    },
    Pane {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cwd: Option<PathBuf>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SplitDir {
    Right,
    Down,
}

/// A tab rebuilt from its saved state, with fresh pane ids.
pub struct Restored {
    pub tree: Tree,
    /// Every pane in reading order, with the directory to start it in.
    pub panes: Vec<(u64, Option<PathBuf>)>,
    pub focus: u64,
}

impl TabState {
    /// Saved form of a tab; `cwd` gives each pane's working directory.
    pub fn capture(tree: &Tree, focus: u64, name: Option<&str>, mut cwd: impl FnMut(u64) -> Option<PathBuf>) -> Self {
        let panes = tree
            .walk()
            .into_iter()
            .map(|item| match item {
                Walk::Leaf(id) => Node::Pane {
                    // Only paths TOML can hold as text.
                    cwd: cwd(id).filter(|p| p.to_str().is_some()),
                },
                Walk::Split(split, ratio) => Node::Split {
                    split: match split {
                        Split::Right => SplitDir::Right,
                        Split::Down => SplitDir::Down,
                    },
                    ratio,
                },
            })
            .collect();
        Self {
            name: name.map(str::to_string),
            focus: tree.ids().iter().position(|&id| id == focus).unwrap_or(0),
            panes,
        }
    }

    /// The tab's tree with pane ids from `next_id`. `None` when the saved
    /// nodes do not form a tree.
    pub fn build(&self, mut next_id: impl FnMut() -> u64) -> Option<Restored> {
        let mut panes = Vec::new();
        let items: Vec<Walk> = self
            .panes
            .iter()
            .map(|node| match node {
                Node::Pane { cwd } => {
                    let id = next_id();
                    panes.push((id, cwd.clone()));
                    Walk::Leaf(id)
                }
                Node::Split { split, ratio } => Walk::Split(
                    match split {
                        SplitDir::Right => Split::Right,
                        SplitDir::Down => Split::Down,
                    },
                    *ratio,
                ),
            })
            .collect();
        let tree = Tree::from_walk(&items)?;
        let focus = panes.get(self.focus).unwrap_or(&panes[0]).0;
        Some(Restored { tree, panes, focus })
    }
}

impl Frame {
    fn valid(&self) -> bool {
        [self.x, self.y, self.width, self.height].iter().all(|v| v.is_finite())
            && self.width > 0.0
            && self.height > 0.0
    }
}

impl Session {
    pub fn new(windows: Vec<WindowState>) -> Self {
        Self {
            version: VERSION,
            windows,
        }
    }

    /// Parse and validate a saved session. `None` when the text is not a
    /// session of this version or holds no usable window. Tabs whose panes
    /// do not form a tree are dropped; indexes and frames are made safe.
    pub fn parse(text: &str) -> Option<Self> {
        #[derive(Deserialize)]
        struct Header {
            version: u32,
        }
        let header: Header = toml::from_str(text).ok()?;
        if header.version != VERSION {
            return None;
        }
        let mut session: Session = toml::from_str(text).ok()?;
        for win in &mut session.windows {
            win.tabs.retain(|tab| tab.build(|| 0).is_some());
            win.active = win.active.min(win.tabs.len().saturating_sub(1));
            for tab in &mut win.tabs {
                let count = tab.panes.iter().filter(|n| matches!(n, Node::Pane { .. })).count();
                tab.focus = tab.focus.min(count - 1);
            }
            win.frame = win.frame.filter(Frame::valid);
        }
        session.windows.retain(|w| !w.tabs.is_empty());
        (!session.windows.is_empty()).then_some(session)
    }

    pub fn to_text(&self) -> Option<String> {
        toml::to_string(self).ok()
    }

    /// Forget directories for which `is_dir` is false; those panes start in
    /// the default directory.
    pub fn forget_missing_dirs(&mut self, is_dir: impl Fn(&Path) -> bool) {
        for tab in self.windows.iter_mut().flat_map(|w| w.tabs.iter_mut()) {
            for node in &mut tab.panes {
                if let Node::Pane { cwd } = node {
                    cwd.take_if(|dir| !is_dir(dir));
                }
            }
        }
    }

    /// Directory of the first pane that will be restored.
    pub fn first_cwd(&self) -> Option<PathBuf> {
        let tab = self.windows.first()?.tabs.first()?;
        tab.panes.iter().find_map(|node| match node {
            Node::Pane { cwd } => Some(cwd.clone()),
            Node::Split { .. } => None,
        })?
    }
}

/// Where a restored window goes, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// `None` lets the system choose.
    pub position: Option<(f64, f64)>,
    pub size: (f64, f64),
}

/// Where to put a restored window on the screens there are now. The position is kept only
/// if enough of the title bar is on some screen, so a window from a monitor
/// that is gone does not open out of sight. The size is kept within the
/// largest screen.
pub fn place(frame: Frame, screens: &[Frame]) -> Placement {
    let max_w = screens.iter().map(|s| s.width).fold(0.0, f64::max);
    let max_h = screens.iter().map(|s| s.height).fold(0.0, f64::max);
    let fit = |v: f64, max: f64, min: f64| if max > 0.0 { v.min(max) } else { v }.max(min);
    let w = fit(frame.width, max_w, MIN_WIDTH);
    let h = fit(frame.height, max_h, MIN_HEIGHT);
    let on_screen = screens.iter().any(|s| {
        let across = (frame.x + w).min(s.x + s.width) - frame.x.max(s.x);
        let down = (frame.y + TITLE_BAR).min(s.y + s.height) - frame.y.max(s.y);
        across >= MIN_VISIBLE.min(w) && down >= TITLE_BAR / 2.0
    });
    Placement {
        position: on_screen.then_some((frame.x, frame.y)),
        size: (w, h),
    }
}

pub fn path() -> Option<PathBuf> {
    dirs::data_dir().map(|d| d.join("Nyx/session.toml"))
}

/// The saved session, if there is a usable one.
pub fn load() -> Option<Session> {
    let text = std::fs::read_to_string(path()?).ok()?;
    let mut session = Session::parse(&text)?;
    session.forget_missing_dirs(|dir| keep_dir(dir, crate::git::is_local, Path::is_dir));
    Some(session)
}

/// Whether a saved directory is kept at startup. One on a volume that is
/// not local is kept unchecked: a stat there can block for long when the
/// server is gone, before any window shows. A pane that cannot enter it
/// starts in the home directory.
fn keep_dir(dir: &Path, is_local: impl Fn(&Path) -> bool, is_dir: impl Fn(&Path) -> bool) -> bool {
    !is_local(dir) || is_dir(dir)
}

/// Write `text` as the saved session, or remove the file when `None`. The
/// file is replaced in one step, so a crash never leaves half of it.
pub fn store(text: Option<&str>) -> std::io::Result<()> {
    let path = path().ok_or_else(|| std::io::Error::other("no data directory"))?;
    let Some(text) = text else {
        return match std::fs::remove_file(&path) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err),
            _ => Ok(()),
        };
    };
    let dir = path.parent().ok_or_else(|| std::io::Error::other("no directory"))?;
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(".session.toml.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, &path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 1 | (2 over 3), with ratios set, focus on 3.
    fn tab() -> TabState {
        let mut tree = Tree::new(1);
        tree.split(1, 2, Split::Right);
        tree.split(2, 3, Split::Down);
        tree.set_ratio(&[], 0.3);
        tree.set_ratio(&[true], 0.75);
        TabState::capture(&tree, 3, None, |id| Some(PathBuf::from(format!("/work/{id}"))))
    }

    fn session() -> Session {
        Session::new(vec![
            WindowState {
                frame: Some(Frame {
                    x: 100.0,
                    y: 50.0,
                    width: 900.0,
                    height: 600.0,
                }),
                sidebar: None,
                active: 1,
                tabs: vec![
                    TabState {
                        name: Some("build \"x\" 日本".into()),
                        focus: 0,
                        panes: vec![Node::Pane { cwd: None }],
                    },
                    tab(),
                ],
            },
            WindowState {
                frame: None,
                sidebar: None,
                active: 0,
                tabs: vec![tab()],
            },
        ])
    }

    #[test]
    fn round_trip() {
        let saved = session();
        let text = saved.to_text().unwrap();
        assert!(text.starts_with("version = 1\n"), "{text}");
        assert_eq!(Session::parse(&text), Some(saved));
    }

    #[test]
    fn sidebar_is_kept_per_window() {
        let mut saved = session();
        saved.windows[0].sidebar = Some(SidebarState { open: true, width: 312.0 });
        let text = saved.to_text().unwrap();
        let loaded = Session::parse(&text).unwrap();
        assert_eq!(loaded.windows[0].sidebar, Some(SidebarState { open: true, width: 312.0 }));
        assert_eq!(loaded.windows[1].sidebar, None);
        // Parts left out take their defaults.
        let part = text.replace("width = 312.0\n", "");
        let loaded = Session::parse(&part).unwrap();
        assert_eq!(loaded.windows[0].sidebar, Some(SidebarState { open: true, width: crate::sidebar::DEFAULT_WIDTH }));
    }

    #[test]
    fn tab_names_are_kept_and_optional() {
        let text = session().to_text().unwrap();
        let loaded = Session::parse(&text).unwrap();
        assert_eq!(loaded.windows[0].tabs[0].name.as_deref(), Some("build \"x\" 日本"));
        assert_eq!(loaded.windows[0].tabs[1].name, None);
        // A tab without a name writes none.
        assert_eq!(text.matches("name =").count(), 1, "{text}");
        // Files from before names load as tabs without one.
        let old = "version = 1\n[[windows]]\n[[windows.tabs]]\nfocus = 0\npanes = [{ kind = \"pane\", cwd = \"/tmp\" }]\n";
        let loaded = Session::parse(old).unwrap();
        assert_eq!(loaded.windows[0].tabs[0].name, None);
        assert_eq!(loaded.windows[0].sidebar, None);
        assert_eq!(loaded.first_cwd(), Some(PathBuf::from("/tmp")));
    }

    #[test]
    fn nested_splits_focus_and_active_tab() {
        let text = session().to_text().unwrap();
        let loaded = Session::parse(&text).unwrap();
        let win = &loaded.windows[0];
        assert_eq!(win.active, 1);
        let mut next = 10;
        let restored = win.tabs[1]
            .build(|| {
                next += 1;
                next
            })
            .unwrap();
        assert_eq!(restored.tree.ids(), vec![11, 12, 13]);
        assert_eq!(restored.focus, 13);
        assert_eq!(
            restored.tree.walk(),
            vec![
                Walk::Split(Split::Right, 0.3),
                Walk::Leaf(11),
                Walk::Split(Split::Down, 0.75),
                Walk::Leaf(12),
                Walk::Leaf(13),
            ]
        );
        let dirs: Vec<_> = restored.panes.iter().map(|(_, d)| d.clone().unwrap()).collect();
        assert_eq!(dirs, ["/work/1", "/work/2", "/work/3"].map(PathBuf::from));
        assert_eq!(loaded.first_cwd(), None);
        assert_eq!(Session::new(vec![loaded.windows[1].clone()]).first_cwd(), Some("/work/1".into()));
    }

    #[test]
    fn corrupt_input_is_ignored() {
        let text = session().to_text().unwrap();
        for bad in [
            "",
            "not toml [",
            "windows = []\n",
            "version = \"1\"\n",
            &text[..text.len() / 2],
            &text.replace("kind = \"pane\"", "kind = \"window\""),
        ] {
            assert_eq!(Session::parse(bad), None, "{bad:?}");
        }
        // No windows: nothing to restore.
        assert_eq!(Session::parse("version = 1\n"), None);
    }

    #[test]
    fn unknown_version_is_ignored() {
        let text = session().to_text().unwrap();
        assert_eq!(Session::parse(&text.replacen("version = 1", "version = 2", 1)), None);
        assert_eq!(Session::parse(&text.replacen("version = 1", "version = 0", 1)), None);
    }

    #[test]
    fn bad_parts_are_dropped_or_clamped() {
        let text = "version = 1\n\
            [[windows]]\nactive = 7\nframe = { x = 0, y = 0, width = -5, height = 10 }\n\
            [[windows.tabs]]\nfocus = 9\npanes = [{ kind = \"pane\" }]\n\
            [[windows.tabs]]\npanes = [{ kind = \"split\", split = \"down\", ratio = 0.5 }, { kind = \"pane\" }]\n\
            [[windows]]\n[[windows.tabs]]\npanes = []\n";
        let s = Session::parse(text).unwrap();
        assert_eq!(s.windows.len(), 1);
        let win = &s.windows[0];
        assert_eq!((win.active, win.tabs.len(), win.frame), (0, 1, None));
        assert_eq!(win.tabs[0].focus, 0);
    }

    #[test]
    fn missing_directories_fall_back() {
        let mut s = session();
        s.forget_missing_dirs(|dir| dir != Path::new("/work/2"));
        let built = s.windows[1].tabs[0].build(|| 1).unwrap();
        let dirs: Vec<_> = built.panes.into_iter().map(|(_, d)| d).collect();
        assert_eq!(dirs, [Some("/work/1".into()), None, Some("/work/3".into())]);
    }

    #[test]
    fn windows_stay_on_screen() {
        let main = Frame {
            x: 0.0,
            y: 0.0,
            width: 1440.0,
            height: 900.0,
        };
        let right = Frame {
            x: 1440.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        };
        let frame = |x, y, width, height| Frame { x, y, width, height };
        // On a screen: kept as it is.
        let placed = place(frame(100.0, 50.0, 800.0, 600.0), &[main]);
        assert_eq!((placed.position, placed.size), (Some((100.0, 50.0)), (800.0, 600.0)));
        // On the second monitor, which is still there.
        assert_eq!(place(frame(2000.0, 100.0, 800.0, 600.0), &[main, right]).position, Some((2000.0, 100.0)));
        // That monitor was unplugged: the system picks the position.
        assert_eq!(place(frame(2000.0, 100.0, 800.0, 600.0), &[main]).position, None);
        // Title bar above or below every screen.
        assert_eq!(place(frame(100.0, -500.0, 800.0, 600.0), &[main]).position, None);
        assert_eq!(place(frame(100.0, 895.0, 800.0, 600.0), &[main]).position, None);
        // Only a sliver on screen.
        assert_eq!(place(frame(1400.0, 100.0, 800.0, 600.0), &[main]).position, None);
        // Too big for the screens there are now, or too small.
        assert_eq!(place(frame(0.0, 0.0, 3000.0, 2000.0), &[main]).size, (1440.0, 900.0));
        assert_eq!(place(frame(0.0, 0.0, 10.0, 10.0), &[main]).size, (MIN_WIDTH, MIN_HEIGHT));
        // No screen information: size kept, position left to the system.
        let placed = place(frame(10.0, 10.0, 800.0, 600.0), &[]);
        assert_eq!((placed.position, placed.size), (None, (800.0, 600.0)));
    }

    /// Directories on volumes that are not local are kept without a stat;
    /// local ones are kept only if they exist.
    #[test]
    fn startup_checks_only_local_directories() {
        let local = |d: &Path| !d.starts_with("/Volumes/share");
        let stat = |d: &Path| {
            assert!(local(d), "stat on a network volume: {d:?}");
            d == Path::new("/work/here")
        };
        assert!(keep_dir(Path::new("/work/here"), local, stat));
        assert!(!keep_dir(Path::new("/work/gone"), local, stat));
        assert!(keep_dir(Path::new("/Volumes/share/project"), local, stat));
    }
}
