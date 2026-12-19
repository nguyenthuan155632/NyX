//! Commands: what the keyboard shortcuts and the command palette can run.

use crate::panes::Dir;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    NewTab,
    NewWindow,
    SplitRight,
    SplitDown,
    ClosePane,
    NextTab,
    PrevTab,
    /// Zero-based tab index.
    SelectTab(usize),
    LastTab,
    Focus(Dir),
    ClearScrollback,
    Copy,
    Paste,
    FontBigger,
    FontSmaller,
    FontReset,
    Glass {
        fill: f32,
        blur: f32,
    },
    ToggleGlass,
    TogglePalette,
    Quit,
}

impl Action {
    /// Whether holding the shortcut down repeats the action. Repeating makes
    /// sense for stepping (font size, tabs, focus); for the rest, an
    /// auto-repeat would open, close or quit many times over.
    pub fn repeats(&self) -> bool {
        matches!(
            self,
            Action::NextTab
                | Action::PrevTab
                | Action::Focus(_)
                | Action::FontBigger
                | Action::FontSmaller
        )
    }
}

pub struct Command {
    pub badge: &'static str,
    pub title: &'static str,
    pub subtitle: &'static str,
    pub shortcut: &'static str,
    pub action: Action,
}

const fn cmd(
    badge: &'static str,
    title: &'static str,
    subtitle: &'static str,
    shortcut: &'static str,
    action: Action,
) -> Command {
    Command {
        badge,
        title,
        subtitle,
        shortcut,
        action,
    }
}

pub const COMMANDS: &[Command] = &[
    cmd(
        "TB",
        "Tab: New tab",
        "Opens in the focused pane's directory",
        "⌘T",
        Action::NewTab,
    ),
    cmd(
        "TB",
        "Tab: Next tab",
        "Cycle to the right",
        "⌘⇧]",
        Action::NextTab,
    ),
    cmd(
        "TB",
        "Tab: Previous tab",
        "Cycle to the left",
        "⌘⇧[",
        Action::PrevTab,
    ),
    cmd(
        "WN",
        "Window: New window",
        "A fresh window with one tab",
        "⌘N",
        Action::NewWindow,
    ),
    cmd(
        "PN",
        "Pane: Split right",
        "New pane beside the focused one",
        "⌘D",
        Action::SplitRight,
    ),
    cmd(
        "PN",
        "Pane: Split down",
        "New pane below the focused one",
        "⌘⇧D",
        Action::SplitDown,
    ),
    cmd(
        "PN",
        "Pane: Close pane",
        "Closes the tab with its last pane",
        "⌘W",
        Action::ClosePane,
    ),
    cmd("ED", "Edit: Copy", "Copy the selection", "⌘C", Action::Copy),
    cmd(
        "ED",
        "Edit: Paste",
        "Paste into the focused pane",
        "⌘V",
        Action::Paste,
    ),
    cmd(
        "ED",
        "Edit: Clear scrollback",
        "Drop history and clear the screen",
        "⌘⇧K",
        Action::ClearScrollback,
    ),
    cmd(
        "FT",
        "Font: Bigger",
        "Increase the font size",
        "⌘+",
        Action::FontBigger,
    ),
    cmd(
        "FT",
        "Font: Smaller",
        "Decrease the font size",
        "⌘−",
        Action::FontSmaller,
    ),
    cmd(
        "FT",
        "Font: Reset size",
        "Back to the configured size",
        "⌘0",
        Action::FontReset,
    ),
    cmd(
        "GL",
        "Glass: Adjust fill and blur…",
        "Live sliders for every window",
        "⌘⇧O",
        Action::ToggleGlass,
    ),
    cmd(
        "TH",
        "Theme: Clear",
        "Glass preset · fill 30% · blur 12",
        "",
        Action::Glass {
            fill: 0.30,
            blur: 12.0,
        },
    ),
    cmd(
        "TH",
        "Theme: Default",
        "Glass preset · fill 55% · blur 36",
        "",
        Action::Glass {
            fill: 0.55,
            blur: 36.0,
        },
    ),
    cmd(
        "TH",
        "Theme: Frosted",
        "Glass preset · fill 72% · blur 52",
        "",
        Action::Glass {
            fill: 0.72,
            blur: 52.0,
        },
    ),
    cmd(
        "TH",
        "Theme: Opaque",
        "Glass preset · fill 100% · no blur",
        "",
        Action::Glass {
            fill: 1.0,
            blur: 0.0,
        },
    ),
];

/// How well `title` matches `query`: 0 prefix, 1 word start, 2 subsequence.
/// Both must already be lowercase.
fn rank(title: &str, query: &str) -> Option<u8> {
    if title.starts_with(query) {
        return Some(0);
    }
    let word_start = title.match_indices(query).any(|(i, _)| {
        title[..i]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric())
    });
    if word_start {
        return Some(1);
    }
    let mut chars = title.chars();
    query.chars().all(|q| chars.any(|c| c == q)).then_some(2)
}

/// Indexes into `COMMANDS` matching `query` (case-insensitive subsequence of
/// the title), best first; ties keep list order.
pub fn filter(query: &str) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    let mut hits: Vec<(u8, usize)> = COMMANDS
        .iter()
        .enumerate()
        .filter_map(|(i, c)| Some((rank(&c.title.to_lowercase(), &query)?, i)))
        .collect();
    hits.sort();
    hits.into_iter().map(|(_, i)| i).collect()
}

/// First visible row so that `selected` is inside a window of `rows` rows.
pub fn scroll_to(selected: usize, scroll: usize, rows: usize) -> usize {
    if selected < scroll {
        selected
    } else if selected >= scroll + rows {
        selected + 1 - rows
    } else {
        scroll
    }
}

/// Action for Cmd + `key` (the key without modifiers, lowercase letters).
pub fn shortcut(key: &str, shift: bool) -> Option<Action> {
    let action = match (key.to_lowercase().as_str(), shift) {
        ("t", _) => Action::NewTab,
        ("n", _) => Action::NewWindow,
        ("w", _) => Action::ClosePane,
        ("q", _) => Action::Quit,
        ("d", false) => Action::SplitRight,
        ("d", true) => Action::SplitDown,
        ("c", _) => Action::Copy,
        ("v", _) => Action::Paste,
        ("k", false) => Action::TogglePalette,
        ("k", true) => Action::ClearScrollback,
        ("o", true) => Action::ToggleGlass,
        ("=" | "+", _) => Action::FontBigger,
        ("-" | "_", _) => Action::FontSmaller,
        ("0", _) => Action::FontReset,
        ("[" | "{", true) => Action::PrevTab,
        ("]" | "}", true) => Action::NextTab,
        ("9", _) => Action::LastTab,
        (digit, _) => match digit.parse::<usize>() {
            Ok(n @ 1..=8) => Action::SelectTab(n - 1),
            _ => return None,
        },
    };
    Some(action)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(query: &str) -> Vec<&'static str> {
        filter(query)
            .into_iter()
            .map(|i| COMMANDS[i].title)
            .collect()
    }

    #[test]
    fn empty_query_lists_everything_in_order() {
        assert_eq!(filter(""), (0..COMMANDS.len()).collect::<Vec<_>>());
        assert_eq!(filter("   ").len(), COMMANDS.len());
    }

    #[test]
    fn ranks_prefix_then_word_start_then_subsequence() {
        // "Pane: Split right" is a prefix match for "pane"; nothing else is.
        assert_eq!(titles("pane")[0], "Pane: Split right");
        // Word start beats a scattered match.
        let t = titles("split");
        assert_eq!(t, vec!["Pane: Split right", "Pane: Split down"]);
        let t = titles("cl");
        let clear = t
            .iter()
            .position(|s| *s == "Edit: Clear scrollback")
            .unwrap();
        let close = t.iter().position(|s| *s == "Pane: Close pane").unwrap();
        let theme_clear = t.iter().position(|s| *s == "Theme: Clear").unwrap();
        assert!(close < clear && clear < theme_clear);
        // Subsequence matches come last.
        let t = titles("tnt");
        assert_eq!(t.first(), Some(&"Tab: New tab"));
    }

    #[test]
    fn case_insensitive_and_non_matching() {
        assert_eq!(titles("FROSTED"), vec!["Theme: Frosted"]);
        assert!(titles("zzz").is_empty());
        assert!(titles("frostedx").is_empty());
    }

    #[test]
    fn rank_kinds() {
        assert_eq!(rank("theme: frosted", "the"), Some(0));
        assert_eq!(rank("theme: frosted", "fro"), Some(1));
        assert_eq!(rank("theme: frosted", "ted"), Some(2));
        assert_eq!(rank("theme: frosted", "tf"), Some(2));
        assert_eq!(rank("theme: frosted", "x"), None);
    }

    #[test]
    fn scroll_keeps_selection_visible() {
        assert_eq!(scroll_to(0, 0, 6), 0);
        assert_eq!(scroll_to(5, 0, 6), 0);
        assert_eq!(scroll_to(6, 0, 6), 1);
        assert_eq!(scroll_to(9, 1, 6), 4);
        assert_eq!(scroll_to(2, 4, 6), 2);
    }

    #[test]
    fn shortcuts() {
        assert_eq!(shortcut("k", false), Some(Action::TogglePalette));
        assert_eq!(shortcut("K", true), Some(Action::ClearScrollback));
        assert_eq!(shortcut("d", true), Some(Action::SplitDown));
        assert_eq!(shortcut("1", false), Some(Action::SelectTab(0)));
        assert_eq!(shortcut("8", false), Some(Action::SelectTab(7)));
        assert_eq!(shortcut("9", false), Some(Action::LastTab));
        assert_eq!(shortcut("]", true), Some(Action::NextTab));
        assert_eq!(shortcut("]", false), None);
        assert_eq!(shortcut("o", false), None);
        assert_eq!(shortcut("x", false), None);
    }

    #[test]
    fn only_stepping_actions_repeat() {
        for action in [Action::NextTab, Action::PrevTab, Action::FontBigger, Action::FontSmaller] {
            assert!(action.repeats(), "{action:?}");
        }
        assert!(Action::Focus(Dir::Left).repeats());
        for action in [
            Action::Quit,
            Action::ClosePane,
            Action::NewTab,
            Action::NewWindow,
            Action::SplitRight,
            Action::SplitDown,
            Action::TogglePalette,
            Action::ToggleGlass,
            Action::Paste,
            Action::ClearScrollback,
            Action::FontReset,
        ] {
            assert!(!action.repeats(), "{action:?}");
        }
    }
}
