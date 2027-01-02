//! Commands: what the keyboard shortcuts and the title bar buttons run.

use winit::keyboard::NamedKey;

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
    ToggleGlass,
    /// Show or hide the NyX mark behind the text.
    ToggleWatermark,
    /// Open or close the file finder.
    ToggleFinder,
    /// Open the finder searching the text of the files (or close it).
    SearchFiles,
    /// Open or close the shell's command history.
    ToggleHistory,
    /// Open or close the list of browser workers.
    ToggleSwarm,
    /// Open or close the panel that pairs a phone.
    TogglePhone,
    Quit,
    /// Select the focused pane's scrollback and screen.
    SelectAll,
    ScrollTop,
    ScrollBottom,
    ScrollPageUp,
    ScrollPageDown,
    /// Show the previous / next shell prompt at the top of the view.
    PromptPrev,
    PromptNext,
    ToggleFullscreen,
    /// Open the search field of the focused pane.
    Find,
    /// The next match up (older) / down (newer); opens the search field
    /// when it is closed.
    FindNext,
    FindPrev,
    /// Rename the active tab.
    RenameTab,
    /// Show or hide the sidebar.
    ToggleSidebar,
    /// Give the keys to the sidebar (showing it), or back to the pane.
    FocusSidebar,
    /// Show the focused pane's file as a preview, or its source again.
    TogglePreview,
    /// Load the focused pane's preview again.
    Reload,
    /// Show or hide the Git panel (it gets the keys when shown).
    ToggleGit,
    /// The Git panel over the whole width, or back beside the panes.
    ExpandGit,
    /// Edit the address of the focused web pane, or open an empty web tab.
    WebPage,
    /// Hide the web pages beside the tab's terminals, or show them again;
    /// with none there, open an empty one.
    ToggleWebPanes,
    /// The pages visited, listed in a web pane.
    WebHistory,
    /// The bookmarks, listed in a web pane.
    Bookmarks,
    /// Add the page of the focused web pane to the bookmarks, or take it out.
    Bookmark,
    /// Open an empty private web tab.
    PrivateTab,
    /// A web page that Chrome draws, in a new tab.
    ChromePage,
    /// Agents open their pages in the other engine from now on.
    SwitchEngine,
    /// Show the source of the focused web pane's page.
    PageSource,
    /// Prints the page of the focused web pane.
    Print,
    /// The list of downloads, in a web pane.
    Downloads,
    /// Open the inspector on the focused web pane's page.
    Inspect,
    /// The focused web pane over its whole tab, or back in its place.
    Bigger,
    /// Back and forward in the focused web pane; back from anywhere else to
    /// where a finding of a review was followed from.
    WebBack,
    WebForward,
    /// Open the page of the focused web pane in the system's browser.
    SystemBrowser,
    /// Take a page from the agent that drives it, or give it back; go to
    /// the page that waits for the person. Whichever pane has the focus
    /// (see `webpanes::page_key`).
    TakeOver,
    HandBack,
    WaitingPage,
    /// Turn voice typing on or off. Holding Fn talks too (see
    /// `voice::hold`).
    ToggleVoice,
    /// Open Pilot, to point at things and ask about them, or close it.
    TogglePilot,
    /// The Council of the tab: one form further, or the start of one.
    ToggleCouncil,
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
                | Action::ScrollPageUp
                | Action::ScrollPageDown
                | Action::PromptPrev
                | Action::PromptNext
                | Action::FindNext
                | Action::FindPrev
        )
    }

    /// Whether the action works the focused pane's search field, which
    /// then has the keys: a side panel that had them (the Git panel) lets
    /// go, or what is typed for the search would go to it.
    pub fn searches(&self) -> bool {
        matches!(self, Action::Find | Action::FindNext | Action::FindPrev)
    }
}

/// Action for Cmd + `key` (the key without modifiers, lowercase letters).
/// Ctrl makes a difference only for ⌃⌘F, full screen as in other macOS apps.
pub fn shortcut(key: &str, shift: bool, ctrl: bool) -> Option<Action> {
    let key = key.to_lowercase();
    if ctrl && key == "f" {
        return Some(Action::ToggleFullscreen);
    }
    let action = match (key.as_str(), shift) {
        ("t", _) => Action::NewTab,
        ("n", _) => Action::NewWindow,
        ("w", _) => Action::ClosePane,
        ("q", _) => Action::Quit,
        ("d", false) => Action::SplitRight,
        ("d", true) => Action::SplitDown,
        ("c", _) => Action::Copy,
        ("v", false) => Action::Paste,
        // VS Code's key for a Markdown preview.
        ("v", true) => Action::TogglePreview,
        ("r", false) => Action::Reload,
        ("a", false) => Action::SelectAll,
        ("f", false) => Action::Find,
        ("g", false) => Action::FindNext,
        // The previous match while a search field is open (`in_search`).
        ("g", true) => Action::ToggleGit,
        ("\\" | "|", true) => Action::ExpandGit,
        ("p", false) => Action::ToggleFinder,
        ("p", true) => Action::TogglePilot,
        ("f", true) => Action::SearchFiles,
        ("h", true) => Action::ToggleHistory,
        ("k", true) => Action::ClearScrollback,
        ("o", true) => Action::ToggleGlass,
        ("r", true) => Action::RenameTab,
        ("b", false) => Action::ToggleSidebar,
        ("b", true) => Action::Bookmarks,
        ("y", false) => Action::WebHistory,
        ("j", true) => Action::Downloads,
        ("m", true) => Action::ToggleVoice,
        ("l", false) => Action::WebPage,
        ("l", true) => Action::ToggleWebPanes,
        ("s", true) => Action::ToggleSwarm,
        ("i", true) => Action::TogglePhone,
        ("u", true) => Action::ToggleCouncil,
        ("e", true) => Action::FocusSidebar,
        ("=" | "+", _) => Action::FontBigger,
        ("-" | "_", _) => Action::FontSmaller,
        ("0", _) => Action::FontReset,
        // Of a web page, and elsewhere of a finding that was followed.
        ("[", false) => Action::WebBack,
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

/// Action for Cmd + Option + `key`: what browsers have there. ⌘D and ⇧⌘N,
/// their keys for a bookmark and a private tab, are taken by panes and
/// windows here, and ⌥⌘D shows or hides the Dock.
pub fn option_shortcut(key: &str) -> Option<Action> {
    let action = match key.to_lowercase().as_str() {
        "b" => Action::Bookmark,
        "n" => Action::PrivateTab,
        "u" => Action::PageSource,
        // ⌘P finds files. The Git panel's own while it has the keys.
        "p" => Action::Print,
        "i" => Action::Inspect,
        // As ⌘L, for a page in Chrome.
        "l" => Action::ChromePage,
        "e" => Action::SwitchEngine,
        _ => return None,
    };
    Some(action)
}

/// The action of a shortcut while a pane's search field has the keys:
/// ⇧⌘G stays the previous match there, as in every macOS search field.
pub fn in_search(action: Action) -> Action {
    match action {
        Action::ToggleGit => Action::FindPrev,
        other => other,
    }
}

/// Action for Cmd + a named key (Cmd + Option + arrows move the focus, and
/// Cmd + Left / Right / Backspace / Delete / Enter go to the shell; neither
/// comes here). Shift makes no difference.
pub fn named_shortcut(key: NamedKey, _shift: bool) -> Option<Action> {
    let action = match key {
        NamedKey::ArrowUp => Action::PromptPrev,
        NamedKey::ArrowDown => Action::PromptNext,
        NamedKey::Home => Action::ScrollTop,
        NamedKey::End => Action::ScrollBottom,
        NamedKey::PageUp => Action::ScrollPageUp,
        NamedKey::PageDown => Action::ScrollPageDown,
        _ => return None,
    };
    Some(action)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts() {
        let shortcut = |key, shift| shortcut(key, shift, false);
        assert_eq!(shortcut("p", false), Some(Action::ToggleFinder));
        assert_eq!(shortcut("P", true), Some(Action::TogglePilot));
        // ⌘K is no command: the Git panel has no command field.
        assert_eq!(shortcut("k", false), None);
        assert_eq!(shortcut("K", true), Some(Action::ClearScrollback));
        assert_eq!(shortcut("d", true), Some(Action::SplitDown));
        assert_eq!(shortcut("1", false), Some(Action::SelectTab(0)));
        assert_eq!(shortcut("8", false), Some(Action::SelectTab(7)));
        assert_eq!(shortcut("9", false), Some(Action::LastTab));
        assert_eq!(shortcut("]", true), Some(Action::NextTab));
        assert_eq!(shortcut("[", false), Some(Action::WebBack));
        assert_eq!(shortcut("]", false), None);
        assert_eq!(shortcut("o", false), None);
        assert_eq!(shortcut("R", true), Some(Action::RenameTab));
        assert_eq!(shortcut("r", false), Some(Action::Reload));
        assert_eq!(shortcut("v", false), Some(Action::Paste));
        assert_eq!(shortcut("V", true), Some(Action::TogglePreview));
        assert_eq!(shortcut("x", false), None);
        assert_eq!(shortcut("a", false), Some(Action::SelectAll));
        assert_eq!(shortcut("a", true), None);
        assert_eq!(shortcut("f", false), Some(Action::Find));
        assert_eq!(shortcut("F", true), Some(Action::SearchFiles));
        assert_eq!(shortcut("g", false), Some(Action::FindNext));
        assert_eq!(shortcut("G", true), Some(Action::ToggleGit));
        assert_eq!(in_search(Action::ToggleGit), Action::FindPrev);
        assert_eq!(in_search(Action::FindNext), Action::FindNext);
        assert_eq!(shortcut("\\", true), Some(Action::ExpandGit));
        assert_eq!(shortcut("|", true), Some(Action::ExpandGit));
        assert_eq!(shortcut("\\", false), None);
        assert_eq!(shortcut("b", false), Some(Action::ToggleSidebar));
        assert_eq!(shortcut("B", true), Some(Action::Bookmarks));
        assert_eq!(shortcut("y", false), Some(Action::WebHistory));
        assert_eq!(shortcut("J", true), Some(Action::Downloads));
        assert_eq!(shortcut("j", false), None);
        assert_eq!(shortcut("M", true), Some(Action::ToggleVoice));
        assert_eq!(shortcut("m", false), None);
        assert_eq!(shortcut("Y", true), None);
        assert_eq!((shortcut("U", true), shortcut("u", false)), (Some(Action::ToggleCouncil), None));
        assert_eq!(shortcut("l", false), Some(Action::WebPage));
        assert_eq!(shortcut("L", true), Some(Action::ToggleWebPanes));
        assert_eq!(shortcut("E", true), Some(Action::FocusSidebar));
        assert_eq!(shortcut("e", false), None);
        assert_eq!(shortcut("H", true), Some(Action::ToggleHistory));
        // ⌘H hides the app.
        assert_eq!(shortcut("h", false), None);
    }

    #[test]
    fn option_shortcuts() {
        assert_eq!(option_shortcut("b"), Some(Action::Bookmark));
        assert_eq!(option_shortcut("N"), Some(Action::PrivateTab));
        assert_eq!(option_shortcut("u"), Some(Action::PageSource));
        assert_eq!(option_shortcut("i"), Some(Action::Inspect));
        assert_eq!(option_shortcut("p"), Some(Action::Print));
        assert_eq!((option_shortcut("l"), option_shortcut("e")), (Some(Action::ChromePage), Some(Action::SwitchEngine)));
        // The system's: ⌥⌘D the Dock, ⌥⌘W all windows.
        for key in ["d", "w", "o", "."] {
            assert_eq!(option_shortcut(key), None, "{key}");
        }
    }

    #[test]
    fn ctrl_cmd_f_is_full_screen() {
        assert_eq!(shortcut("f", false, true), Some(Action::ToggleFullscreen));
        assert_eq!(shortcut("F", true, true), Some(Action::ToggleFullscreen));
        // Ctrl changes nothing else.
        assert_eq!(shortcut("t", false, true), Some(Action::NewTab));
        assert_eq!(shortcut("g", false, true), Some(Action::FindNext));
    }

    #[test]
    fn named_shortcuts() {
        // Cmd+Enter types a new line: it is not a command.
        assert_eq!(named_shortcut(NamedKey::Enter, false), None);
        assert_eq!(named_shortcut(NamedKey::Enter, true), None);
        for shift in [false, true] {
            assert_eq!(named_shortcut(NamedKey::ArrowUp, shift), Some(Action::PromptPrev));
            assert_eq!(named_shortcut(NamedKey::ArrowDown, shift), Some(Action::PromptNext));
            assert_eq!(named_shortcut(NamedKey::Home, shift), Some(Action::ScrollTop));
            assert_eq!(named_shortcut(NamedKey::End, shift), Some(Action::ScrollBottom));
            assert_eq!(named_shortcut(NamedKey::PageUp, shift), Some(Action::ScrollPageUp));
            assert_eq!(named_shortcut(NamedKey::PageDown, shift), Some(Action::ScrollPageDown));
        }
        // Left / Right edit the line, and other keys mean nothing with Cmd.
        for key in [NamedKey::ArrowLeft, NamedKey::ArrowRight, NamedKey::Backspace, NamedKey::Tab, NamedKey::Escape] {
            assert_eq!(named_shortcut(key, false), None, "{key:?}");
        }
    }

    #[test]
    fn only_stepping_actions_repeat() {
        for action in [Action::NextTab, Action::PrevTab, Action::FontBigger, Action::FontSmaller] {
            assert!(action.repeats(), "{action:?}");
        }
        assert!(Action::Focus(Dir::Left).repeats());
        for action in [
            Action::ScrollPageUp,
            Action::ScrollPageDown,
            Action::PromptPrev,
            Action::PromptNext,
            Action::FindNext,
            Action::FindPrev,
        ] {
            assert!(action.repeats(), "{action:?}");
        }
        for action in [
            Action::Quit,
            Action::ClosePane,
            Action::NewTab,
            Action::NewWindow,
            Action::SplitRight,
            Action::SplitDown,
            Action::ToggleFinder,
            Action::SearchFiles,
            Action::ToggleHistory,
            Action::ToggleGlass,
            Action::Paste,
            Action::ClearScrollback,
            Action::FontReset,
            Action::SelectAll,
            Action::ScrollTop,
            Action::ScrollBottom,
            Action::ToggleFullscreen,
            Action::Find,
            Action::ToggleSidebar,
            Action::FocusSidebar,
            Action::TogglePreview,
            Action::Reload,
            Action::ToggleGit,
            Action::ExpandGit,
            Action::WebPage,
            Action::ToggleWebPanes,
            Action::WebHistory,
            Action::Bookmarks,
            Action::Bookmark,
            Action::PrivateTab,
            Action::ChromePage,
            Action::SwitchEngine,
            Action::PageSource,
            Action::Print,
            Action::Downloads,
            Action::Inspect,
            Action::Bigger,
            Action::TakeOver,
            Action::HandBack,
            Action::WaitingPage,
            Action::ToggleVoice,
        ] {
            assert!(!action.repeats(), "{action:?}");
        }
    }

    /// ⌘F, ⌘G and ⇧⌘G in the search field take the keys from the Git
    /// panel; other shortcuts leave them where they are.
    #[test]
    fn the_search_takes_the_keys() {
        for action in [Action::Find, Action::FindNext, Action::FindPrev, in_search(Action::ToggleGit)] {
            assert!(action.searches(), "{action:?}");
        }
        for action in [Action::ToggleGit, Action::ExpandGit, Action::SearchFiles, Action::ToggleFinder, Action::NewTab, Action::Paste] {
            assert!(!action.searches(), "{action:?}");
        }
    }
}
