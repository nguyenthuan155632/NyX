//! The commands as the person sees them: one table with the name, the group
//! and the keys of each action. The menu, the title bar's chips, the tips
//! and the labels of buttons are all drawn from it, and a test presses the
//! keys it shows. The keys themselves are in `actions` and `webpanes`.

use std::borrow::Cow;

use crate::actions::Action;
use crate::browsing::Engine;
use crate::swarm::Counts;
use crate::ui::council::CouncilHit;
use crate::ui::webextras::ListKind;
use crate::ui::{Hit, pilotbar, webextras};

/// The menu's groups, in its order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Web,
    Panes,
    Search,
    Git,
    View,
}

impl Group {
    pub const ALL: [Group; 5] = [Group::Web, Group::Panes, Group::Search, Group::Git, Group::View];

    pub fn name(self) -> &'static str {
        match self {
            Group::Web => "Web",
            Group::Panes => "Tabs and panes",
            Group::Search => "Search",
            Group::Git => "Git",
            Group::View => "View",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Command {
    pub action: Action,
    /// What it is called; `Now::name` says it for how things are now.
    pub name: &'static str,
    /// "" when it has none.
    pub keys: &'static str,
    /// The word on its chip in the title bar, "" when it has no chip.
    pub chip: &'static str,
    /// Where the menu has it; `None` for one that only a button has.
    pub group: Option<Group>,
}

const fn command(action: Action, name: &'static str, keys: &'static str, group: Group) -> Command {
    Command { action, name, keys, chip: "", group: Some(group) }
}

const fn chip(word: &'static str, command: Command) -> Command {
    Command { chip: word, ..command }
}

const fn button(action: Action, name: &'static str, keys: &'static str) -> Command {
    Command { action, name, keys, chip: "", group: None }
}

/// In the menu's order. Not here: scrolling, the numbered tabs, moving the
/// focus or a match on, and copy and paste, which are for the hands.
pub const TABLE: &[Command] = &[
    command(Action::WebPage, "New web page", "⌘L", Group::Web),
    command(Action::PrivateTab, "New private web page", "⌥⌘N", Group::Web),
    command(Action::ChromePage, "New web page in Chrome", "⌥⌘L", Group::Web),
    chip("Web", command(Action::ToggleWebPanes, "Show web pages", "⇧⌘L", Group::Web)),
    command(Action::Bigger, "Page over the whole tab", "⇧⌘↩", Group::Web),
    command(Action::Reload, "Load page again", "⌘R", Group::Web),
    command(Action::SystemBrowser, "Open page in default browser", "⌥⌘O", Group::Web),
    command(Action::Bookmark, "Bookmark this page", "⌥⌘B", Group::Web),
    command(Action::Print, "Print page", "⌥⌘P", Group::Web),
    command(Action::PageSource, "Show page source", "⌥⌘U", Group::Web),
    command(Action::Inspect, "Inspect page", "⌥⌘I", Group::Web),
    command(Action::WebHistory, "History of web pages", "⌘Y", Group::Web),
    command(Action::Bookmarks, "Bookmarks", "⇧⌘B", Group::Web),
    command(Action::Downloads, "Downloads", "⇧⌘J", Group::Web),
    command(Action::TakeOver, "Take page over from agent", "⌘.", Group::Web),
    command(Action::HandBack, "Hand page back to agent", "⇧⌘.", Group::Web),
    command(Action::WaitingPage, "Go to page that waits for you", "⌥⌘.", Group::Web),
    command(Action::SwitchEngine, "Agent pages open in", "⌥⌘E", Group::Web),
    chip("Swarm", command(Action::ToggleSwarm, "Browser workers", "⇧⌘S", Group::Web)),
    command(Action::NewTab, "New tab", "⌘T", Group::Panes),
    command(Action::NewWindow, "New window", "⌘N", Group::Panes),
    command(Action::RenameTab, "Rename tab", "⇧⌘R", Group::Panes),
    command(Action::PrevTab, "Previous tab", "⇧⌘[", Group::Panes),
    command(Action::NextTab, "Next tab", "⇧⌘]", Group::Panes),
    command(Action::SplitRight, "Split right", "⌘D", Group::Panes),
    command(Action::SplitDown, "Split down", "⇧⌘D", Group::Panes),
    command(Action::ClosePane, "Close pane", "⌘W", Group::Panes),
    chip("Files", command(Action::ToggleFinder, "Find a file", "⌘P", Group::Search)),
    command(Action::SearchFiles, "Search in files", "⇧⌘F", Group::Search),
    command(Action::Find, "Search this pane", "⌘F", Group::Search),
    chip("History", command(Action::ToggleHistory, "Command history", "⇧⌘H", Group::Search)),
    chip("Git", command(Action::ToggleGit, "Show Git panel", "⇧⌘G", Group::Git)),
    command(Action::ExpandGit, "Git panel over the whole window", "⇧⌘\\", Group::Git),
    command(Action::ToggleSidebar, "Show sidebar", "⌘B", Group::View),
    command(Action::FocusSidebar, "Keys to the sidebar", "⇧⌘E", Group::View),
    command(Action::TogglePreview, "Show preview", "⇧⌘V", Group::View),
    chip("Pilot", command(Action::TogglePilot, "Point and ask with Pilot", "⇧⌘P", Group::View)),
    chip("Phone", command(Action::TogglePhone, "Pair and manage phones", "⇧⌘I", Group::View)),
    chip("Council", command(Action::ToggleCouncil, "Council of two agents", "⇧⌘U", Group::View)),
    command(Action::ToggleVoice, "Turn voice typing on", "⇧⌘M", Group::View),
    command(Action::ClearScrollback, "Clear scrollback", "⇧⌘K", Group::View),
    command(Action::FontBigger, "Larger terminal text", "⌘=", Group::View),
    command(Action::FontSmaller, "Smaller terminal text", "⌘−", Group::View),
    command(Action::FontReset, "Usual terminal text size", "⌘0", Group::View),
    command(Action::ToggleGlass, "Glass controls", "⇧⌘O", Group::View),
    command(Action::ToggleWatermark, "Show watermark", "", Group::View),
    command(Action::ToggleFullscreen, "Enter full screen", "⌃⌘F", Group::View),
    button(Action::WebBack, "Back", "⌘["),
    button(Action::WebForward, "Forward", "⌘]"),
];

pub fn find(action: Action) -> Option<&'static Command> {
    TABLE.iter().find(|c| c.action == action)
}

/// The keys of `action`, "" when it has none.
pub fn keys(action: Action) -> &'static str {
    find(action).map_or("", |c| c.keys)
}

/// The word on the title bar's chip of `action`, "" when it has none.
pub fn chip_word(action: Action) -> &'static str {
    find(action).map_or("", |c| c.chip)
}

/// What names and dims the commands: how the window is now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Now {
    /// The web page of the pane asked about, when it is a web pane.
    pub page: Option<PageNow>,
    /// Its file can be previewed, and whether the preview shows.
    pub preview: Option<bool>,
    /// The preview shows, also of a file with no source to go back to.
    pub previewing: bool,
    /// It shows the text of a terminal.
    pub text: bool,
    /// A web page shows in the tab.
    pub web_shown: bool,
    /// They can be shown or hidden: they are not alone in the tab.
    pub web_toggles: bool,
    /// There is a page to take over, to hand back, to go to.
    pub take_over: bool,
    pub hand_back: bool,
    pub waiting: bool,
    /// Where agents open their pages.
    pub engine: Engine,
    pub tabs: usize,
    pub sidebar: bool,
    pub sidebar_keys: bool,
    pub git: bool,
    pub git_expanded: bool,
    pub watermark: bool,
    pub fullscreen: bool,
    /// Voice typing is on.
    pub voice: bool,
    /// How the browser workers of the window's runs stand, while it has a run.
    pub workers: Option<Counts>,
    /// Pilot is open.
    pub pilot: bool,
    /// There is a Council in the tab, or one can be started there.
    pub council: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PageNow {
    /// It has an address, and a view that shows it.
    pub loaded: bool,
    pub bookmarked: bool,
    pub private: bool,
    pub engine: Engine,
    /// An agent drives it.
    pub driven: bool,
    /// It fills its tab; `None` when it is alone there.
    pub bigger: Option<bool>,
    /// The list open over it.
    pub list: Option<ListKind>,
}

impl Now {
    /// The name of `command` with its state.
    pub fn name(&self, command: &Command) -> Cow<'static, str> {
        let bookmarked = self.page.is_some_and(|p| p.bookmarked);
        let bigger = self.page.is_some_and(|p| p.bigger == Some(true));
        Cow::Borrowed(match command.action {
            Action::SwitchEngine => return Cow::Owned(format!("{}: {}", command.name, self.engine.name())),
            Action::ToggleSwarm if let Some(counts) = self.workers => return Cow::Owned(format!("{}: {}", command.name, counts.told())),
            Action::ToggleWebPanes if self.web_shown => "Hide web pages",
            Action::WebHistory if self.lists(ListKind::History) => "Close history of web pages",
            Action::Bookmarks if self.lists(ListKind::Bookmarks) => "Close bookmarks",
            Action::Downloads if self.lists(ListKind::Downloads) => "Close downloads",
            Action::ToggleGit if self.git => "Hide Git panel",
            Action::ToggleSidebar if self.sidebar => "Hide sidebar",
            Action::ToggleWatermark if self.watermark => "Hide watermark",
            Action::Bookmark if bookmarked => "Remove this bookmark",
            Action::Bigger if bigger => "Page back in its place",
            Action::ExpandGit if self.git && self.git_expanded => "Git panel beside the panes",
            Action::FocusSidebar if self.sidebar_keys => "Keys back to the pane",
            Action::TogglePreview if self.preview == Some(true) => "Show source",
            Action::ToggleFullscreen if self.fullscreen => "Leave full screen",
            Action::ToggleVoice if self.voice => "Turn voice typing off",
            Action::TogglePilot if self.pilot => "Close Pilot",
            _ => command.name,
        })
    }

    fn lists(&self, kind: ListKind) -> bool {
        self.page.is_some_and(|p| p.list == Some(kind))
    }

    /// The chip of the web pages: lit while they show, `None` when it does
    /// nothing.
    pub fn web_chip(&self) -> Option<bool> {
        self.web_toggles.then_some(self.web_shown)
    }

    /// Whether `action` does something now.
    pub fn acts(&self, action: Action) -> bool {
        let page = |able: fn(PageNow) -> bool| self.page.is_some_and(able);
        match action {
            Action::ToggleWebPanes => self.web_toggles,
            Action::Bigger => page(|p| p.bigger.is_some()),
            Action::Reload => page(|p| p.loaded) || self.previewing,
            Action::SystemBrowser | Action::Bookmark => page(|p| p.loaded),
            Action::PageSource => page(|p| p.loaded && !p.private),
            Action::Print | Action::Inspect => page(|p| p.loaded && !p.driven && p.engine == Engine::WebKit),
            Action::Find => page(|p| p.loaded) || self.text,
            Action::TakeOver => self.take_over,
            Action::HandBack => self.hand_back,
            Action::WaitingPage => self.waiting,
            Action::PrevTab | Action::NextTab => self.tabs > 1,
            Action::TogglePreview => self.preview.is_some(),
            Action::ClearScrollback => self.text,
            Action::ToggleCouncil => self.council,
            _ => true,
        }
    }
}

/// What a button of the title bar, an address row or the status bar says of itself.
enum Tip {
    Does(Action),
    Says(&'static str),
}

fn tip_of(hit: Hit) -> Option<Tip> {
    use Tip::{Does, Says};
    Some(match hit {
        Hit::MenuButton => Says("Menu of all commands"),
        Hit::SidebarButton => Does(Action::ToggleSidebar),
        Hit::GlassButton => Does(Action::ToggleGlass),
        Hit::SplitButton => Does(Action::SplitRight),
        Hit::WatermarkButton => Does(Action::ToggleWatermark),
        Hit::FinderButton | Hit::NewFile => Does(Action::ToggleFinder),
        Hit::HistoryButton => Does(Action::ToggleHistory),
        Hit::GitButton => Does(Action::ToggleGit),
        Hit::ReviewButton => Says("What agents found in this repository"),
        Hit::WebButton => Does(Action::ToggleWebPanes),
        Hit::SwarmButton => Does(Action::ToggleSwarm),
        Hit::PilotToggle => Does(Action::TogglePilot),
        Hit::PhoneButton => Does(Action::TogglePhone),
        Hit::Council(CouncilHit::Chip) => Does(Action::ToggleCouncil),
        Hit::NewTab => Does(Action::NewTab),
        Hit::NewWebTab => Does(Action::WebPage),
        Hit::TabClose(_) => Says("Close tab"),
        Hit::WebBack(_) => Does(Action::WebBack),
        Hit::WebForward(_) => Does(Action::WebForward),
        Hit::WebReload(_) => Does(Action::Reload),
        Hit::WebSystem(_) => Does(Action::SystemBrowser),
        Hit::WebClose(_) => Says("Close this page"),
        Hit::WebEngine(_) => Says("Show this page in WebKit or Chrome"),
        Hit::VoiceLanguage => Says("Voice language"),
        Hit::PilotRemove(_) | Hit::PilotDropRequest => Says("Take this out"),
        Hit::PilotRequest => Says("Read the request, and change it"),
        Hit::PilotCancel => Says("Cancel: Esc"),
        Hit::PilotTalk => Says("Hold this or Fn and talk. Only the sound goes to ElevenLabs"),
        Hit::PilotHush => Says("Drop what is being said: Esc"),
        Hit::PilotButton(pilotbar::Button::To) => Says("The agent this is for"),
        Hit::PilotButton(pilotbar::Button::Insert) => Says("Shows all of it, then puts it in the prompt: ↩"),
        Hit::PilotButton(pilotbar::Button::Copy) => Says("Copy all of it as plain text"),
        Hit::WebExtra(_, webextras::Hit::Star) => Does(Action::Bookmark),
        Hit::WebExtra(_, webextras::Hit::Bigger) => Does(Action::Bigger),
        Hit::WebExtra(_, webextras::Hit::Shield) => Says("Block ads here, or let them through"),
        _ => return None,
    })
}

/// Whether resting the pointer on `hit` shows a tip.
pub fn has_tip(hit: Hit) -> bool {
    tip_of(hit).is_some()
}

/// The name and the keys of the button `hit`.
pub fn tip(hit: Hit, now: &Now) -> Option<(Cow<'static, str>, &'static str)> {
    match tip_of(hit)? {
        Tip::Does(Action::ToggleWebPanes) if !now.web_toggles => Some((Cow::Borrowed("Only web pages in this tab: nothing to hide them for"), "")),
        Tip::Says(name) => Some((Cow::Borrowed(name), "")),
        Tip::Does(action) => find(action).map(|c| (now.name(c), c.keys)),
    }
}

#[cfg(test)]
mod tests {
    use winit::keyboard::{Key, ModifiersState, NamedKey};

    use super::*;
    use crate::actions::{named_shortcut, option_shortcut, shortcut};
    use crate::webpanes::{KeyUse, Offers, PageKey, key_use, page_key};

    /// What the keys written as `text` do, as `main` hands them out: the
    /// modifiers in the order macOS writes them, then the key.
    fn pressed(text: &str) -> Option<Action> {
        let mut mods = ModifiersState::empty();
        let mut rest = text;
        for (sign, held) in
            [('⌃', ModifiersState::CONTROL), ('⌥', ModifiersState::ALT), ('⇧', ModifiersState::SHIFT), ('⌘', ModifiersState::SUPER)]
        {
            if let Some(after) = rest.strip_prefix(sign) {
                mods |= held;
                rest = after;
            }
        }
        assert!(mods.super_key(), "{text}: every shortcut has ⌘");
        let (shift, alt, ctrl) = (mods.shift_key(), mods.alt_key(), mods.control_key());
        let named = match rest {
            "↩" => Some(NamedKey::Enter),
            "↑" => Some(NamedKey::ArrowUp),
            "↓" => Some(NamedKey::ArrowDown),
            _ => None,
        };
        assert!(named.is_some() || rest.chars().count() == 1, "{text}: {rest:?} is no key");
        let key = if rest == "−" { "-" } else { rest };
        // From any pane, before all else.
        if let Some(page) = page_key(Some(key), mods) {
            return Some(match page {
                PageKey::TakeOver => Action::TakeOver,
                PageKey::HandBack => Action::HandBack,
                PageKey::GoTo => Action::WaitingPage,
            });
        }
        let action = match named {
            Some(named) => named_shortcut(named, shift),
            None if alt => option_shortcut(key).filter(|_| !shift && !ctrl),
            None => shortcut(key, shift, ctrl),
        };
        // What only a web pane has.
        action.or_else(|| {
            let logical = named.map_or_else(|| Key::Character(key.into()), Key::Named);
            match key_use(&logical, named.is_none().then_some(key), mods, None, Offers::default()) {
                KeyUse::Back => Some(Action::WebBack),
                KeyUse::Forward => Some(Action::WebForward),
                KeyUse::System => Some(Action::SystemBrowser),
                KeyUse::Run(action) => Some(action),
                _ => None,
            }
        })
    }

    #[test]
    fn the_keys_shown_run_what_they_stand_beside() {
        for c in TABLE {
            if c.action == Action::ToggleWatermark {
                assert_eq!(c.keys, "", "it has no shortcut");
                continue;
            }
            assert_eq!(pressed(c.keys), Some(c.action), "{} {}", c.name, c.keys);
        }
        assert_eq!(pressed("⌘K"), None);
    }

    #[test]
    fn each_action_name_and_key_is_there_once() {
        for (i, a) in TABLE.iter().enumerate() {
            assert!(!a.name.is_empty());
            for b in &TABLE[i + 1..] {
                assert!(a.action != b.action && a.name != b.name && (a.keys != b.keys || a.keys.is_empty()), "{a:?} {b:?}");
            }
        }
        for group in Group::ALL {
            assert!(TABLE.iter().any(|c| c.group == Some(group)), "{group:?} is empty");
        }
        assert_eq!((keys(Action::ToggleWebPanes), keys(Action::ScrollTop)), ("⇧⌘L", ""));
    }

    #[test]
    fn names_say_how_things_are() {
        let name = |now: &Now, action| now.name(find(action).unwrap()).into_owned();
        let page = PageNow { bookmarked: true, bigger: Some(true), ..PageNow::default() };
        let on = Now {
            page: Some(page),
            preview: Some(true),
            web_shown: true,
            engine: Engine::Chrome,
            sidebar: true,
            sidebar_keys: true,
            git: true,
            git_expanded: true,
            watermark: true,
            fullscreen: true,
            voice: true,
            pilot: true,
            ..Now::default()
        };
        let off = Now::default();
        assert_eq!(name(&off, Action::SwitchEngine), "Agent pages open in: WebKit");
        assert_eq!(name(&on, Action::SwitchEngine), "Agent pages open in: Chrome");
        for (action, is_off, is_on) in [
            (Action::ToggleSidebar, "Show sidebar", "Hide sidebar"),
            (Action::ToggleGit, "Show Git panel", "Hide Git panel"),
            (Action::ToggleWebPanes, "Show web pages", "Hide web pages"),
            (Action::ToggleWatermark, "Show watermark", "Hide watermark"),
            (Action::Bookmark, "Bookmark this page", "Remove this bookmark"),
            (Action::Bigger, "Page over the whole tab", "Page back in its place"),
            (Action::ExpandGit, "Git panel over the whole window", "Git panel beside the panes"),
            (Action::FocusSidebar, "Keys to the sidebar", "Keys back to the pane"),
            (Action::TogglePreview, "Show preview", "Show source"),
            (Action::ToggleFullscreen, "Enter full screen", "Leave full screen"),
            (Action::ToggleVoice, "Turn voice typing on", "Turn voice typing off"),
            (Action::TogglePilot, "Point and ask with Pilot", "Close Pilot"),
            (Action::NewTab, "New tab", "New tab"),
        ] {
            assert_eq!((name(&off, action).as_str(), name(&on, action).as_str()), (is_off, is_on));
        }
    }

    #[test]
    fn the_workers_are_told_with_how_they_stand() {
        let counts = Counts { active: 2, asking: 1, queued: 3, ..Counts::default() };
        let now = Now { workers: Some(counts), ..Now::default() };
        assert_eq!(tip(Hit::SwarmButton, &now), Some(("Browser workers: 1 needs you, 2 active, 3 queued".into(), "⇧⌘S")));
        assert_eq!(tip(Hit::SwarmButton, &Now::default()).unwrap().0, "Browser workers");
    }

    #[test]
    fn what_cannot_act_now_is_known() {
        let bare = Now { text: true, tabs: 1, web_toggles: true, ..Now::default() };
        for action in [
            Action::HandBack,
            Action::TakeOver,
            Action::WaitingPage,
            Action::Reload,
            Action::Bookmark,
            Action::Print,
            Action::Bigger,
            Action::NextTab,
            Action::TogglePreview,
        ] {
            assert!(!bare.acts(action), "{action:?}");
        }
        for action in [Action::WebPage, Action::ToggleWebPanes, Action::Find, Action::ClearScrollback, Action::NewTab, Action::SwitchEngine] {
            assert!(bare.acts(action), "{action:?}");
        }
        let on = |page| Now { page: Some(PageNow { loaded: true, ..page }), ..Now::default() };
        let own = on(PageNow::default());
        assert!(own.acts(Action::Print) && own.acts(Action::Find) && own.acts(Action::PageSource) && !own.acts(Action::ClearScrollback));
        let chrome = on(PageNow { engine: Engine::Chrome, ..PageNow::default() });
        assert!(!chrome.acts(Action::Print) && !chrome.acts(Action::Inspect) && chrome.acts(Action::Reload));
        assert!(!on(PageNow { driven: true, ..PageNow::default() }).acts(Action::Inspect));
        assert!(!on(PageNow { private: true, ..PageNow::default() }).acts(Action::PageSource));
        assert!(Now { hand_back: true, ..Now::default() }.acts(Action::HandBack));
    }

    #[test]
    fn the_button_of_pilot_says_what_it_does_and_its_keys() {
        let off = Now::default();
        assert_eq!(tip(Hit::PilotToggle, &off), Some(("Point and ask with Pilot".into(), "⇧⌘P")));
        assert_eq!(tip(Hit::PilotToggle, &Now { pilot: true, ..off }), Some(("Close Pilot".into(), "⇧⌘P")));
    }

    #[test]
    fn web_pages_alone_in_their_tab_are_not_said_to_hide() {
        let alone = Now { web_shown: true, web_toggles: false, ..Now::default() };
        assert_eq!(tip(Hit::WebButton, &alone), Some(("Only web pages in this tab: nothing to hide them for".into(), "")));
        assert_eq!(alone.web_chip(), None, "neither lit nor to press");
        let beside = Now { web_toggles: true, ..alone };
        assert_eq!(tip(Hit::WebButton, &beside), Some(("Hide web pages".into(), "⇧⌘L")));
        assert_eq!((beside.web_chip(), Now { web_shown: false, ..beside }.web_chip()), (Some(true), Some(false)));
    }

    #[test]
    fn an_open_list_is_closed_by_name() {
        for (list, action, shut) in [
            (ListKind::History, Action::WebHistory, "Close history of web pages"),
            (ListKind::Bookmarks, Action::Bookmarks, "Close bookmarks"),
            (ListKind::Downloads, Action::Downloads, "Close downloads"),
        ] {
            let now = |list| Now { page: Some(PageNow { list, ..PageNow::default() }), ..Now::default() };
            let command = find(action).unwrap();
            assert_eq!(now(Some(list)).name(command), shut);
            assert_eq!(now(None).name(command), command.name);
            let other = if list == ListKind::History { ListKind::Bookmarks } else { ListKind::History };
            assert_eq!(now(Some(other)).name(command), command.name, "it shows instead");
        }
    }

    #[test]
    fn a_tip_is_the_commands_own_name_and_keys() {
        let now = Now { sidebar: true, ..Now::default() };
        assert_eq!(tip(Hit::SidebarButton, &now), Some(("Hide sidebar".into(), "⌘B")));
        assert_eq!(tip(Hit::WebBack(2), &now), Some(("Back".into(), "⌘[")));
        assert_eq!(tip(Hit::MenuButton, &now).unwrap().1, "");
        assert!(!has_tip(Hit::TitleBar) && !has_tip(Hit::Tab(0)) && !has_tip(Hit::None));
    }
}
