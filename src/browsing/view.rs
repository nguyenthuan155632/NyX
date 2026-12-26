use super::*;

/// The sites the person always allows, until NyX quits. Clones share one set.
#[derive(Clone, Debug, Default)]
pub struct Hosts(Rc<RefCell<BTreeSet<String>>>);

impl Hosts {
    pub fn allow(&self, host: &str) {
        self.0.borrow_mut().insert(host.to_string());
    }

    pub fn contains(&self, host: &str) -> bool {
        self.0.borrow().contains(host)
    }

    /// The same sites in a set of its own: what is allowed later in one is not
    /// in the other.
    pub fn apart(&self) -> Hosts {
        Hosts(Rc::new(RefCell::new(self.0.borrow().clone())))
    }

    pub(super) fn list(&self) -> Vec<String> {
        self.0.borrow().iter().cloned().collect()
    }
}

/// What all pages are given.
#[derive(Clone, Debug)]
pub struct Shared {
    pub hosts: Hosts,
    /// The search URL prefix of the config (see `address`).
    pub search: String,
    /// Hours and minutes for the log (see `local_time`).
    pub clock: fn() -> (u8, u8),
}

impl Default for Shared {
    fn default() -> Self {
        Self { hosts: Hosts::default(), search: SEARCH.to_string(), clock: local_time }
    }
}

/// Hours and minutes of the local time now.
pub fn local_time() -> (u8, u8) {
    // SAFETY: `time` accepts a null pointer and then only returns the time.
    let t = unsafe { libc::time(std::ptr::null_mut()) };
    // SAFETY: `tm` holds numbers and a pointer, for which all zeros is valid.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers are to live locals; localtime_r writes only `tm`.
    unsafe { libc::localtime_r(&t, &mut tm) };
    (tm.tm_hour as u8, tm.tm_min as u8)
}

/// What draws the page of a pane, for as long as the pane is there. The rules
/// go by it, never by the setting: an agent asks the person in a WebKit page,
/// and acts without asking in one of Chrome, whose profile holds only what was
/// done there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Engine {
    #[default]
    WebKit,
    Chrome,
}

impl Engine {
    pub fn name(self) -> &'static str {
        match self {
            Engine::WebKit => "WebKit",
            Engine::Chrome => "Chrome",
        }
    }
}

/// Who acts on the page.
#[derive(Clone, Debug, PartialEq)]
pub enum Driver {
    Person,
    /// The program in the terminal pane that sent the commands (`claude`, `codex`).
    Agent(String),
    /// The person took over from this program.
    Paused(String),
}

/// What the person is asked.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// Open a site that was not allowed yet. `link`: the element followed, if any.
    Site { link: Option<(u32, String)>, from: String, url: String },
    /// `key`: it is pressed in that element, which is no button then.
    Submit { id: u32, name: String, key: Option<Key>, submit: Submit },
    /// `key`: that is pressed there, and nothing typed.
    Password { id: u32, name: String, key: Option<Key>, chars: usize, host: String },
    /// Keep a file the page sends. `name`: the file's, as it will be saved.
    /// `by_page`: the page sends it by itself, and no agent waits for it.
    Download { name: String, host: String, by_page: bool },
    /// Give the page these files, should it ask for any when that element is
    /// clicked. `at`: what is clicked, when it has no reference.
    Files { id: u32, name: String, at: Option<String>, files: Vec<PathBuf>, host: String },
    /// The page wants to use something of this Mac. `what` follows "wants
    /// to": "use your camera".
    Permission { host: String, what: &'static str },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Prompt {
    /// `p<id>`
    pub id: u32,
    pub ask: Ask,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Deny,
    Once,
    /// Only offered for `Ask::Site`, where it lasts until NyX quits, and for
    /// `Ask::Permission`, where whoever asked keeps it.
    Always,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verb {
    Open,
    Click,
    Hover,
    Drag,
    Type,
    Press,
    Read,
    Wait,
    Ask,
    You,
    Back,
    Forward,
    Reload,
    Shot,
    Scroll,
    Point,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LogLine {
    /// Hours and minutes, local time.
    pub at: (u8, u8),
    pub verb: Verb,
    pub text: String,
    /// Right-hand note: `ok`, `waiting for you`, `not pressed`, `now`.
    pub note: String,
}

/// What the page band shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Shown {
    Blank,
    Page,
    Failed { url: String, failure: Failure },
}

/// What the pane's chrome draws. Borrowed from `Page`.
pub struct View<'a> {
    pub url: &'a str,
    pub title: &'a str,
    pub secure: bool,
    pub loading: bool,
    pub progress: f64,
    pub can_back: bool,
    pub can_forward: bool,
    /// The address while the person edits it.
    pub editing: Option<&'a Rename>,
    pub driver: &'a Driver,
    pub profile: Profile,
    pub engine: Engine,
    /// The driver bar's second line: the step that finished, and the one
    /// under way. While the person has the page, `now` is what they edited
    /// so far (`you edited e4`), or empty.
    pub last: &'a str,
    pub now: &'a str,
    pub prompt: Option<&'a Prompt>,
    /// Oldest first; the chrome shows the last three.
    pub log: &'a [LogLine],
    pub shown: &'a Shown,
    /// Left text of the pane's status line: `Loaded`, `Loading`, an error
    /// name, or where the link about to be clicked leads.
    pub status: &'a str,
    /// The page said or asked something, and stands still until the person
    /// answers it.
    pub dialog: bool,
}

/// What becomes of a window a page wants (see `Page::new_window`).
#[derive(Clone, Debug, PartialEq)]
pub enum Window {
    /// The app opens it as a tab (see `Page::go_from`).
    Tab(Opener),
    /// It is not one: what to carry out instead.
    Here(Vec<Effect>),
}

/// What a tab gets from the page that opened it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opener {
    /// The click of the person that opened it.
    pub(super) clicked: bool,
    /// The files the page sent by itself (see `Page::sent`).
    pub(super) sent: u32,
}

/// How much of the page's text a reading gives.
#[derive(Clone, Debug, PartialEq)]
pub enum Show {
    /// All of it, in parts.
    All,
    /// The main content, in parts.
    Main,
    /// What changed since the agent was last given it. It may say which text it
    /// has (see `Numbers`).
    Changes(Option<u32>),
    /// The lines around this.
    Find(String),
}
