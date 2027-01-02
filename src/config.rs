//! Config file: ~/.config/nyx/config.toml. Every key is optional.

mod council;
mod remote;
mod voice;

use std::ops::RangeInclusive;
use std::path::PathBuf;

use serde::Deserialize;

use crate::browsing::Engine;
pub use council::{Council, council_preview};
use remote::Remote;
pub use remote::{OwnModels, PORT as REMOTE_PORT, save_remote, save_shown};
use voice::Voice;
pub use voice::save_voice_language;

pub type Rgb = [u8; 3];

/// Allowed font size, in points; the same bounds as zooming with Cmd+/-.
pub const FONT_SIZE_RANGE: RangeInclusive<f32> = 6.0..=72.0;
/// Allowed glass fill (opacity of the window background).
pub const FILL_RANGE: RangeInclusive<f32> = 0.20..=1.0;
/// Allowed background blur radius, in points.
pub const BLUR_RANGE: RangeInclusive<f32> = 0.0..=60.0;
/// Longest `terminal_name`, in bytes.
pub const TERMINAL_NAME_MAX: usize = 64;
/// What XTVERSION reports unless `terminal_name` says otherwise.
pub const DEFAULT_TERMINAL_NAME: &str = concat!("nyx ", env!("CARGO_PKG_VERSION"));

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub font_family: String,
    pub font_size: f32,
    /// Draw the font's programming ligatures (`->`, `!=`, `>=` ...).
    pub ligatures: bool,
    /// Space between a pane's edge and its text, in points.
    pub padding: f32,
    pub scrollback: usize,
    /// Treat the Option key as Alt (sends ESC-prefixed keys).
    pub option_as_alt: bool,
    /// Initial grid size.
    pub cols: u16,
    pub rows: u16,
    /// Shell program; defaults to the user's login shell.
    pub shell: Option<Shell>,
    /// Memory for decoded inline images per terminal, in MiB.
    pub image_memory: u32,
    /// Name and version reported to XTVERSION (`CSI > q`); defaults to
    /// `DEFAULT_TERMINAL_NAME`. Some programs decide which features to use
    /// from this reply.
    pub terminal_name: Option<String>,
    /// Extra environment variables for every shell NyX starts.
    pub env: std::collections::BTreeMap<String, String>,
    /// Reopen the windows, tabs, splits and directories of the last session.
    pub restore_session: bool,
    pub colors: Colors,
    pub glass: Glass,
    pub finder: Finder,
    pub editor: Editor,
    pub preview: Preview,
    pub browser: Browser,
    pub voice: Voice,
    pub remote: Remote,
    pub council: Council,
    /// Problems found while loading the file: settings that were skipped and
    /// why. Everything else in the file still applies.
    #[serde(skip)]
    pub warnings: Vec<String>,
}

/// The `shell` setting: a line split like a shell would split it
/// (`"zsh -c 'tmux new -A -s main'"`), or the words themselves
/// (`["zsh", "-l"]`).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum Shell {
    Line(String),
    Words(Vec<String>),
}

impl Shell {
    /// The command, or `None` when the setting has no program.
    pub fn command(&self) -> Option<nyx_pty::Command> {
        match self {
            Shell::Line(line) => nyx_pty::Command::from_line(line),
            Shell::Words(words) => nyx_pty::Command::from_argv(words),
        }
    }
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Colors {
    pub foreground: String,
    pub background: String,
    pub cursor: String,
    pub selection: String,
    /// The 16 ANSI colors: 8 normal, then 8 bright.
    pub palette: Vec<String>,
}

/// The translucent window background.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Glass {
    /// Opacity of the background, `FILL_RANGE`.
    pub fill: f32,
    /// Blur radius of what shows through, `BLUR_RANGE`.
    pub blur: f32,
    /// Dim panes that do not have focus.
    pub dim_inactive: bool,
    /// Show the NyX mark pressed into the background, behind the text.
    pub watermark: bool,
}

/// The file finder (Cmd+P).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Finder {
    /// The editor a chosen file opens in, as a shell command line
    /// (`"nvim"`, `"zed --wait"`); NyX's own editor when unset or empty.
    pub editor: Option<String>,
}

/// `nyx edit`, NyX's own editor.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Editor {
    /// Wrap long lines: always, never, or for prose only (the default).
    pub wrap: Wrap,
}

/// Previews of Markdown, images, HTML and CSV (see `preview`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Preview {
    /// What a Markdown, HTML or CSV file opened from the finder, the
    /// sidebar or a ⌘-click shows first.
    pub open: PreviewOpen,
    /// Let previewed HTML files load from the network (other previews
    /// never do).
    pub network: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PreviewOpen {
    /// The file's text, in the editor.
    #[default]
    Source,
    Preview,
}

/// Web pages in panes.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Browser {
    /// Where a web link ⌘-clicked in a terminal opens.
    pub links: Links,
    /// What goes before the words typed in the address row to search for
    /// them; starts with `http://` or `https://`.
    pub search: String,
    /// Whose logins the pages of agents have.
    pub agent_profile: AgentProfile,
    /// What draws a page an agent opens in a pane of its own.
    pub agent_engine: Engine,
    /// Refuse what pages load from known ad and tracker hosts.
    pub block_ads: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentProfile {
    /// The person's: an agent is signed in where the person is.
    #[default]
    Shared,
    /// A store of their own.
    Separate,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Links {
    /// The system's default browser.
    #[default]
    System,
    /// A web pane in NyX.
    Nyx,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Wrap {
    #[default]
    Auto,
    On,
    Off,
}

impl Wrap {
    /// As the editor takes it: `None` leaves it to the file's language.
    pub fn on(self) -> Option<bool> {
        match self {
            Wrap::Auto => None,
            Wrap::On => Some(true),
            Wrap::Off => Some(false),
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            font_family: "Menlo".into(),
            font_size: 13.0,
            ligatures: true,
            padding: 14.0,
            scrollback: 10_000,
            option_as_alt: true,
            cols: 160,
            rows: 40,
            shell: None,
            image_memory: 320,
            terminal_name: None,
            env: Default::default(),
            restore_session: true,
            colors: Colors::default(),
            glass: Glass::default(),
            finder: Finder::default(),
            editor: Editor::default(),
            preview: Preview::default(),
            browser: Browser::default(),
            voice: Voice::default(),
            remote: Remote::default(),
            council: Council::default(),
            warnings: Vec::new(),
        }
    }
}

impl Default for Browser {
    fn default() -> Self {
        Self {
            links: Links::default(),
            search: "https://duckduckgo.com/?q=".into(),
            agent_profile: AgentProfile::default(),
            agent_engine: Engine::default(),
            block_ads: true,
        }
    }
}

impl Default for Colors {
    fn default() -> Self {
        let palette = [
            // Normal: black, red (coral), green (mint), yellow (amber),
            // blue (azure), magenta (violet), cyan (teal), white.
            "#1C2233", "#FF8B7A", "#6FE3B6", "#FFC46B", "#7FB0FF", "#D9A6FF", "#7FE3E0", "#C5CCDB",
            // Bright.
            "#4E566B", "#FFA99C", "#93F0CB", "#FFD591", "#A8C9FF", "#E7C4FF", "#A6F0EE", "#ECEFF8",
        ];
        Self {
            foreground: "#DDE3F0".into(),
            background: "#0A0E1C".into(),
            cursor: "#6FE3B6".into(),
            selection: "#26324F".into(),
            palette: palette.iter().map(|s| s.to_string()).collect(),
        }
    }
}

impl Default for Glass {
    fn default() -> Self {
        Self {
            fill: 0.55,
            blur: 36.0,
            dim_inactive: true,
            watermark: true,
        }
    }
}

impl Glass {
    /// Values forced into their allowed ranges (NaN becomes the default).
    pub fn clamped(self) -> Self {
        let def = Self::default();
        let clamp = |v: f32, range: &RangeInclusive<f32>, d: f32| {
            if v.is_nan() {
                d
            } else {
                v.clamp(*range.start(), *range.end())
            }
        };
        Self {
            fill: clamp(self.fill, &FILL_RANGE, def.fill),
            blur: clamp(self.blur, &BLUR_RANGE, def.blur),
            dim_inactive: self.dim_inactive,
            watermark: self.watermark,
        }
    }
}

/// Colors resolved to RGB, including the full 256-color table.
pub struct Theme {
    pub fg: Rgb,
    pub bg: Rgb,
    pub cursor: Rgb,
    pub selection: Rgb,
    pub table: [Rgb; 256],
}

/// `"#RRGGBB"` (the `#` is optional) as RGB.
fn hex(s: &str) -> Option<Rgb> {
    let s = s.trim();
    let s = s.strip_prefix('#').unwrap_or(s);
    // `from_str_radix` alone would also take a sign (`"+12345"`).
    if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(s, 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

impl Colors {
    pub fn theme(&self) -> Theme {
        let def = Colors::default();
        let pick = |s: &str, d: &str| hex(s).unwrap_or_else(|| hex(d).unwrap());
        let mut table = [[0u8; 3]; 256];
        for (i, color) in table.iter_mut().take(16).enumerate() {
            let user = self.palette.get(i).map(String::as_str).unwrap_or("");
            *color = pick(user, &def.palette[i]);
        }
        // 6x6x6 color cube.
        let step = |v: usize| if v == 0 { 0 } else { (55 + 40 * v) as u8 };
        for i in 0..216 {
            table[16 + i] = [step(i / 36), step(i / 6 % 6), step(i % 6)];
        }
        // Grayscale ramp.
        for i in 0..24 {
            let v = (8 + 10 * i) as u8;
            table[232 + i] = [v, v, v];
        }
        Theme {
            fg: pick(&self.foreground, &def.foreground),
            bg: pick(&self.background, &def.background),
            cursor: pick(&self.cursor, &def.cursor),
            selection: pick(&self.selection, &def.selection),
            table,
        }
    }
}

impl Config {
    /// The reply to XTVERSION: `terminal_name`, or the default.
    pub fn version_report(&self) -> String {
        self.terminal_name.clone().unwrap_or_else(|| DEFAULT_TERMINAL_NAME.into())
    }
}

/// A terminal name goes verbatim into a DCS reply, so it must be printable
/// ASCII (no escape or string terminator can sneak in) and short.
fn valid_terminal_name(name: &str) -> bool {
    !name.trim().is_empty() && name.len() <= TERMINAL_NAME_MAX && name.bytes().all(|b| (0x20..0x7F).contains(&b))
}

/// The config in `text`, and what was wrong with it. Settings are checked
/// one by one: a misspelt key or a value of the wrong type skips that
/// setting only, with a warning, instead of discarding the whole file.
fn parse(text: &str) -> (Config, Vec<String>) {
    let mut warnings = Vec::new();
    let table: toml::Table = match text.parse() {
        Ok(table) => table,
        Err(err) => {
            let err: toml::de::Error = err;
            let line = err
                .span()
                .map(|span| text[..span.start.min(text.len())].matches('\n').count() + 1);
            let at = line.map(|l| format!(" (line {l})")).unwrap_or_default();
            let message = printable(err.message().trim());
            warnings.push(format!("not valid TOML{at}: {message}; using the default settings"));
            let mut cfg = Config::default();
            cfg.remote.ask_usage = !remote::forbids_asking(text);
            return (cfg, warnings);
        }
    };
    let mut good = toml::Table::new();
    for (key, value) in table {
        match (key.as_str(), value) {
            ("env", toml::Value::Table(vars)) => {
                let mut env = toml::Table::new();
                for (name, value) in vars {
                    // A NUL cannot be passed to a program, and `=` ends a
                    // variable's name.
                    if name.is_empty() || name.contains(['=', '\0']) {
                        warnings.push(format!("env.{name:?}: not a valid variable name; skipped"));
                        continue;
                    }
                    let text = match value {
                        toml::Value::String(s) => s,
                        toml::Value::Integer(i) => i.to_string(),
                        toml::Value::Float(f) => f.to_string(),
                        toml::Value::Boolean(b) => b.to_string(),
                        other => {
                            let name = printable(&name);
                            warnings.push(format!("env.{name}: expected a string, found {}; skipped", other.type_str()));
                            continue;
                        }
                    };
                    if text.contains('\0') {
                        warnings.push(format!("env.{}: contains a NUL character; skipped", printable(&name)));
                        continue;
                    }
                    env.insert(name, toml::Value::String(text));
                }
                good.insert(key, toml::Value::Table(env));
            }
            (section @ ("colors" | "glass" | "finder" | "editor" | "preview" | "browser" | "voice" | "remote" | "council"), toml::Value::Table(inner)) => {
                let mut kept = toml::Table::new();
                for (name, value) in inner {
                    let mut one = toml::Table::new();
                    one.insert(name.clone(), value.clone());
                    let mut probe = toml::Table::new();
                    probe.insert(section.to_string(), toml::Value::Table(one));
                    match probe.try_into::<Config>() {
                        Ok(_) => {
                            kept.insert(name, value);
                        }
                        Err(err) => warnings.push(problem(&format!("{section}.{name}"), &err)),
                    }
                }
                good.insert(key, toml::Value::Table(kept));
            }
            (_, value) => {
                let mut probe = toml::Table::new();
                probe.insert(key.clone(), value.clone());
                match probe.try_into::<Config>() {
                    Ok(_) => {
                        good.insert(key, value);
                    }
                    Err(err) => warnings.push(problem(&key, &err)),
                }
            }
        }
    }
    let mut cfg: Config = match good.try_into() {
        Ok(cfg) => cfg,
        Err(err) => {
            // Each key passed on its own; this is not expected.
            warnings.push(format!("{}; using the default settings", printable(err.message().trim())));
            Config::default()
        }
    };
    if !warnings.is_empty() && remote::forbids_asking(text) {
        cfg.remote.ask_usage = false;
    }
    cfg.glass = cfg.glass.clamped();
    let size = cfg.font_size;
    if !size.is_finite() {
        cfg.font_size = Config::default().font_size;
        warnings.push(format!("font_size {size} ignored: not a number; using {}", cfg.font_size));
    } else if !FONT_SIZE_RANGE.contains(&size) {
        cfg.font_size = size.clamp(*FONT_SIZE_RANGE.start(), *FONT_SIZE_RANGE.end());
        warnings.push(format!(
            "font_size {size} is outside {} to {}; using {}",
            FONT_SIZE_RANGE.start(),
            FONT_SIZE_RANGE.end(),
            cfg.font_size
        ));
    }
    check_colors(&mut cfg.colors, &mut warnings);
    cfg.padding = if cfg.padding.is_finite() { cfg.padding.clamp(0.0, 64.0) } else { 14.0 };
    if let Some(name) = cfg.terminal_name.take_if(|name| !valid_terminal_name(name)) {
        warnings.push(format!(
            "terminal_name {name:?} ignored: it must be 1 to {TERMINAL_NAME_MAX} printable ASCII characters"
        ));
    }
    // An empty editor means NyX's own; one with a NUL cannot be run.
    if cfg.finder.editor.take_if(|e| e.contains('\0')).is_some() {
        warnings.push("finder.editor: contains a NUL character; using NyX's editor".into());
    }
    cfg.finder.editor.take_if(|e| e.trim().is_empty());
    cfg.voice.check(&mut warnings);
    cfg.remote.check(&mut warnings);
    cfg.council.check(&mut warnings);
    let search = &mut cfg.browser.search;
    if !search.starts_with("http://") && !search.starts_with("https://") {
        let default = Browser::default().search;
        warnings.push(format!(
            "browser.search: {search:?} does not start with http:// or https://; using {default}"
        ));
        *search = default;
    }
    (cfg, warnings)
}

/// Puts the default back for each colour that is not `#RRGGBB`, and drops
/// palette entries past the 16th, with a warning for each.
fn check_colors(colors: &mut Colors, warnings: &mut Vec<String>) {
    let def = Colors::default();
    let extra = colors.palette.len().saturating_sub(def.palette.len());
    if extra > 0 {
        colors.palette.truncate(def.palette.len());
        warnings.push(format!(
            "colors.palette: {extra} entries past the {} ANSI colours ignored",
            def.palette.len()
        ));
    }
    let mut check = |key: String, color: &mut String, default: &str| {
        if hex(color).is_none() {
            warnings.push(format!("colors.{key}: {color:?} is not a colour like \"#1A2B3C\"; skipped"));
            *color = default.to_string();
        }
    };
    check("foreground".into(), &mut colors.foreground, &def.foreground);
    check("background".into(), &mut colors.background, &def.background);
    check("cursor".into(), &mut colors.cursor, &def.cursor);
    check("selection".into(), &mut colors.selection, &def.selection);
    for (i, color) in colors.palette.iter_mut().enumerate() {
        check(format!("palette[{i}]"), color, &def.palette[i]);
    }
}

/// `text` with its control characters written as escapes (`\u{1b}`, `\n`):
/// warnings are shown in a terminal, where a key holding an escape
/// sequence would otherwise act on it.
fn printable(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { c.escape_debug().to_string() } else { c.to_string() })
        .collect()
}

/// A warning for setting `key`, rejected with `err`.
fn problem(key: &str, err: &toml::de::Error) -> String {
    let (key, message) = (printable(key), printable(err.message().trim()));
    let (key, message) = (key.as_str(), message.as_str());
    if message.starts_with("unknown field") {
        let hint = key.replace('-', "_");
        let known = message.contains(&format!("`{}`", hint.rsplit('.').next().unwrap_or(&hint)));
        if known && hint != key {
            return format!("unknown setting `{key}` (did you mean `{hint}`?); skipped");
        }
        return format!("unknown setting `{key}`; skipped");
    }
    format!("{key}: {message}; skipped")
}

fn path() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".config/nyx/config.toml"))
}

/// The config file, or the defaults when there is none. Problems with the
/// file are in `Config::warnings` (and printed to stderr); the app shows
/// them, since stderr goes nowhere when it is started from the Dock.
pub fn load() -> Config {
    load_reporting(true)
}

/// The config without a word on stderr, for `nyx edit`, which takes only
/// its colours and has the terminal to itself.
pub fn load_quiet() -> Config {
    load_reporting(false)
}

fn load_reporting(report: bool) -> Config {
    let Some(path) = path() else {
        return Config::default();
    };
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Config::default(),
        Err(err) => {
            let mut cfg = Config::default();
            // It may say so, and nobody knows.
            cfg.remote.ask_usage = false;
            cfg.warnings.push(format!("cannot read it ({err}); using the default settings"));
            if report {
                eprintln!("nyx: {}: {}", path.display(), cfg.warnings[0]);
            }
            return cfg;
        }
    };
    let (mut cfg, warnings) = parse(&text);
    for warning in warnings.iter().filter(|_| report) {
        eprintln!("nyx: {}: {warning}", path.display());
    }
    cfg.warnings = warnings;
    cfg
}

/// Stores the glass fill and blur in the `[glass]` table of the config file.
/// Only those two values change: comments, other keys and their order stay
/// as they are. Refuses (with a reason) when the file is not plain enough to
/// edit that way.
pub fn save_glass(glass: Glass) -> Result<(), String> {
    save_glass_to(path().ok_or("no home directory")?, glass)
}

/// `save_glass`, for the config file at `path`.
fn save_glass_to(path: PathBuf, glass: Glass) -> Result<(), String> {
    save_to(path, "glass", |text| {
        // The watermark is written once it is off, and from then on: a file
        // that never mentioned it keeps saying nothing while it has the default.
        let mentioned = text.parse::<toml::Table>().is_ok_and(|t| {
            t.get("glass").and_then(|g| g.as_table()).is_some_and(|g| g.contains_key("watermark"))
        });
        let watermark = (mentioned || glass.watermark != Glass::default().watermark).then_some(glass.watermark);
        with_glass_keys(text, glass.fill, glass.blur, watermark)
    })
}

/// Stores which engine agents open pages in, as `save_glass` does.
pub fn save_agent_engine(engine: Engine) -> Result<(), String> {
    save_agent_engine_to(path().ok_or("no home directory")?, engine)
}

fn save_agent_engine_to(path: PathBuf, engine: Engine) -> Result<(), String> {
    let value = format!("\"{}\"", engine.name().to_lowercase());
    save_to(path, "browser", |text| with_keys(text, "browser", &[("agent_engine", value)]))
}

/// Has `edit` change the config file at `path`, in its table `table`.
fn save_to(path: PathBuf, table: &str, edit: impl FnOnce(&str) -> Option<String>) -> Result<(), String> {
    // Edit the file a symlink points to, not the link. A link to nothing is
    // left alone rather than replaced by a file.
    let path = match path.canonicalize() {
        Ok(real) => real,
        Err(_) if std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_symlink()) => {
            let to = std::fs::read_link(&path).map_or_else(|_| "?".into(), |t| t.display().to_string());
            return Err(format!("{} is a symlink to {to}, which does not exist", path.display()));
        }
        Err(_) => path,
    };
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(err) => return Err(err.to_string()),
    };
    let Some(edited) = edit(&text) else {
        return Err(format!("[{table}] is not written so that it can be changed safely; edit its settings by hand"));
    };
    if edited == text {
        return Ok(());
    }
    let dir = path.parent().ok_or("config path has no directory")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    // Write a sibling file and rename it over the config, so a crash never
    // leaves half a file behind.
    let tmp = dir.join(".config.toml.nyx-tmp");
    std::fs::write(&tmp, &edited).map_err(|e| e.to_string())?;
    if let Ok(meta) = std::fs::metadata(&path) {
        let _ = std::fs::set_permissions(&tmp, meta.permissions());
    }
    std::fs::rename(&tmp, &path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

/// Number as written to the config: an integer when whole, else at most two
/// decimals.
fn number(v: f32) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Glass fill and blur as floats, whether written as integers or not.
fn normalize(mut table: toml::Table) -> toml::Table {
    if let Some(toml::Value::Table(glass)) = table.get_mut("glass") {
        for (_, value) in glass.iter_mut() {
            if let toml::Value::Integer(i) = *value {
                *value = toml::Value::Float(i as f64);
            }
        }
    }
    table
}

/// `text` with `fill` and `blur` set in its `[glass]` table, changing as
/// little as possible. `None` when that cannot be done safely, e.g. the
/// table is written inline or with dotted keys.
#[cfg(test)]
fn with_glass(text: &str, fill: f32, blur: f32) -> Option<String> {
    with_glass_keys(text, fill, blur, None)
}

/// `with_glass`, which also sets `watermark` when one is given.
fn with_glass_keys(text: &str, fill: f32, blur: f32, watermark: Option<bool>) -> Option<String> {
    let mut values = vec![("fill", number(fill)), ("blur", number(blur))];
    if let Some(on) = watermark {
        values.push(("watermark", on.to_string()));
    }
    with_keys(text, "glass", &values)
}

/// `text` with `values`, each a key and what is written for it, set in its
/// table `name`.
fn with_keys(text: &str, name: &str, values: &[(&str, String)]) -> Option<String> {
    let mut expected: toml::Table = text.parse().ok()?;
    match expected.entry(name).or_insert_with(|| toml::Table::new().into()) {
        toml::Value::Table(table) => {
            for (key, value) in values {
                let value = format!("v = {value}").parse::<toml::Table>().ok()?.remove("v")?;
                table.insert(key.to_string(), value);
            }
        }
        _ => return None,
    }

    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    let header_of = format!("[{name}]");
    let code = |line: &str| line.split('#').next().unwrap_or("").trim().to_string();
    match lines.iter().position(|l| code(l) == header_of) {
        Some(header) => {
            for (key, value) in values {
                let end = lines[header + 1..]
                    .iter()
                    .position(|l| code(l).starts_with('['))
                    .map_or(lines.len(), |i| header + 1 + i);
                let found = (header + 1..end).find(|&i| {
                    let c = code(&lines[i]);
                    c.strip_prefix(key).is_some_and(|rest| rest.trim_start().starts_with('='))
                });
                match found {
                    Some(i) => lines[i] = replace_value(&lines[i], value)?,
                    None => {
                        // After the table's last key, before comments that
                        // introduce whatever follows.
                        let at = (header + 1..end)
                            .rev()
                            .find(|&i| !code(&lines[i]).is_empty())
                            .unwrap_or(header);
                        lines.insert(at + 1, format!("{key} = {value}"));
                    }
                }
            }
        }
        None => {
            if lines.last().is_some_and(|l| !l.trim().is_empty()) {
                lines.push(String::new());
            }
            lines.push(header_of);
            lines.extend(values.iter().map(|(key, value)| format!("{key} = {value}")));
        }
    }
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out = lines.join(newline);
    if text.ends_with('\n') || text.is_empty() {
        out.push_str(newline);
    }
    // Only accept the edit if it means exactly what was intended.
    let parsed: toml::Table = out.parse().ok()?;
    (normalize(parsed) == normalize(expected)).then_some(out)
}

/// `line` (`key = value  # comment`) with its value replaced; keeps the
/// spacing and any comment. `None` if the value is not a plain number, a plain
/// word in quotes that another one replaces, or `true` or `false`.
fn replace_value(line: &str, value: &str) -> Option<String> {
    let eq = line.find('=')?;
    let rest = &line[eq + 1..];
    let start = rest.len() - rest.trim_start().len();
    let old = rest[start..].split('#').next()?.trim_end();
    let quoted = |q: char| old.strip_prefix(q).and_then(|o| o.strip_suffix(q));
    let plain = old == "true"
        || old == "false"
        || value.starts_with('"') && quoted('"').or_else(|| quoted('\'')).is_some_and(|word| word.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        || (!old.is_empty() && old.chars().all(|c| c.is_ascii_digit() || "+-._eE".contains(c)));
    if !plain {
        return None;
    }
    let tail = &rest[start + old.len()..];
    Some(format!("{}{}{value}{tail}", &line[..eq + 1], &rest[..start]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The config, or the warnings when there were any.
    fn parse(text: &str) -> Result<Config, Vec<String>> {
        match super::parse(text) {
            (cfg, warnings) if warnings.is_empty() => Ok(cfg),
            (_, warnings) => Err(warnings),
        }
    }

    #[test]
    fn defaults_are_valid() {
        let theme = Colors::default().theme();
        assert_eq!(theme.bg, [0x0A, 0x0E, 0x1C]);
        assert_eq!(theme.cursor, [0x6F, 0xE3, 0xB6]);
        assert_eq!(theme.table[1], [0xFF, 0x8B, 0x7A]);
        let def = Colors::default();
        assert!(def.palette.iter().all(|c| hex(c).is_some()));
        assert_eq!(Glass::default().clamped(), Glass::default());
    }

    #[test]
    fn old_keys_still_load() {
        let cfg = parse(
            "font_family = \"Monaco\"\nfont_size = 14\npadding = 4\nscrollback = 5\n\
             option_as_alt = false\ncols = 80\nrows = 24\nshell = \"/bin/zsh -l\"\n\
             [colors]\nforeground = \"#ffffff\"\npalette = [\"#000000\"]\n",
        )
        .unwrap();
        assert_eq!(cfg.font_family, "Monaco");
        assert_eq!(cfg.cols, 80);
        assert_eq!(cfg.padding, 4.0);
        assert_eq!(cfg.glass, Glass::default());
        assert!(cfg.ligatures);
        assert!(!parse("ligatures = false\n").unwrap().ligatures);
        assert!(cfg.restore_session);
        assert!(!parse("restore_session = false\n").unwrap().restore_session);
        let theme = cfg.colors.theme();
        assert_eq!(theme.fg, [255, 255, 255]);
        assert_eq!(theme.table[0], [0, 0, 0]);
        assert_eq!(theme.table[1], [0xFF, 0x8B, 0x7A]);
    }

    #[test]
    fn glass_is_saved_in_place() {
        // No [glass] table yet (only a commented-out one): one is appended.
        let text = "# NyX config.\nfont_size = 14.0\n\n# [glass]\n# fill = 0.55  # 0.20 - 1.0\n";
        let out = with_glass(text, 0.62, 40.0).unwrap();
        assert_eq!(out, format!("{text}\n[glass]\nfill = 0.62\nblur = 40\n"));
        assert_eq!(parse(&out).unwrap().glass.fill, 0.62);

        // Existing values are replaced, keeping comments and spacing.
        let text = "[glass]\nfill   = 0.55 # opacity\nblur = 36\ndim_inactive = false\n\n# colors\n[colors]\nforeground = \"#ffffff\" # [glass]\n";
        let out = with_glass(text, 1.0, 12.5).unwrap();
        assert_eq!(out, text.replace("0.55 #", "1 #").replace("36", "12.5"));
        let cfg = parse(&out).unwrap();
        assert_eq!((cfg.glass.fill, cfg.glass.blur, cfg.glass.dim_inactive), (1.0, 12.5, false));

        // A missing key goes after the table's last key, not after the
        // comment that belongs to the next table.
        let text = "[glass]\ndim_inactive = true\n\n# next\n[colors]\n";
        let out = with_glass(text, 0.3, 0.0).unwrap();
        assert_eq!(out, "[glass]\ndim_inactive = true\nfill = 0.3\nblur = 0\n\n# next\n[colors]\n");

        // Same values: nothing changes. Empty file: a table is created.
        assert_eq!(with_glass(&out, 0.3, 0.0).unwrap(), out);
        assert_eq!(with_glass("", 0.55, 36.0).unwrap(), "[glass]\nfill = 0.55\nblur = 36\n");

        // Shapes that cannot be edited line by line are refused.
        assert_eq!(with_glass("glass = { fill = 0.5 }\n", 0.6, 1.0), None);
        assert_eq!(with_glass("glass.fill = 0.5\n", 0.6, 1.0), None);
        assert_eq!(with_glass("[ glass ]\nfill = 0.5\n", 0.6, 1.0), None);
        assert_eq!(with_glass("[glass]\nfill = \"x\"\n", 0.6, 1.0), None);
        assert_eq!(with_glass("not toml [", 0.6, 1.0), None);
        // CRLF files stay CRLF.
        // The watermark is written when asked, and replaced where it is.
        let out = with_glass_keys("[glass]\nfill = 0.5\n", 0.5, 2.0, Some(false)).unwrap();
        assert_eq!(out, "[glass]\nfill = 0.5\nblur = 2\nwatermark = false\n");
        let out = with_glass_keys(&out, 0.5, 2.0, Some(true)).unwrap();
        assert_eq!(out, "[glass]\nfill = 0.5\nblur = 2\nwatermark = true\n");
        assert!(parse(&out).unwrap().glass.watermark);
        assert!(!parse("[glass]\nwatermark = false\n").unwrap().glass.watermark);
        assert!(parse("").unwrap().glass.watermark);
        let out = with_glass("a = 1\r\n[glass]\r\nfill = 1\r\n", 0.5, 2.0).unwrap();
        assert_eq!(out, "a = 1\r\n[glass]\r\nfill = 0.5\r\nblur = 2\r\n");
    }

    #[test]
    fn terminal_name_is_validated() {
        let cfg = parse("").unwrap();
        assert_eq!(cfg.terminal_name, None);
        assert_eq!(cfg.version_report(), DEFAULT_TERMINAL_NAME);
        assert!(DEFAULT_TERMINAL_NAME.starts_with("nyx "));
        let cfg = parse("terminal_name = \"myterm 1.2\"\n").unwrap();
        assert_eq!(cfg.version_report(), "myterm 1.2");
        let longest = "x".repeat(TERMINAL_NAME_MAX);
        let cfg = parse(&format!("terminal_name = \"{longest}\"\n")).unwrap();
        assert_eq!(cfg.version_report(), longest);
        // Anything that could break out of the reply, or is unreasonable,
        // falls back to the default.
        for bad in ["", "   ", "a\\u001b\\\\", "caf\u{e9}", "tab\\there", &"x".repeat(TERMINAL_NAME_MAX + 1)] {
            // (It is reported as well.)
            let (cfg, warnings) = super::parse(&format!("terminal_name = \"{bad}\"\n"));
            assert_eq!(cfg.version_report(), DEFAULT_TERMINAL_NAME, "{bad:?}");
            assert_eq!(warnings.len(), 1, "{bad:?}");
        }
        assert!(parse("terminal_name = 5\n").is_err());
    }

    #[test]
    fn glass_table_is_clamped() {
        let cfg = parse("[glass]\nfill = 0.1\nblur = 99\ndim_inactive = false\n").unwrap();
        assert_eq!(cfg.glass.fill, 0.2);
        assert_eq!(cfg.glass.blur, 60.0);
        assert!(!cfg.glass.dim_inactive);
        let cfg = parse("[glass]\nfill = 1\n").unwrap();
        assert_eq!(cfg.glass.fill, 1.0);
        assert_eq!(cfg.glass.blur, 36.0);
        assert!(parse("[glass]\nopacity = 1\n").is_err());
    }

    #[test]
    fn editor_wrap() {
        assert_eq!(parse("").unwrap().editor.wrap.on(), None);
        assert_eq!(parse("[editor]\nwrap = \"on\"\n").unwrap().editor.wrap.on(), Some(true));
        assert_eq!(parse("[editor]\nwrap = \"off\"\n").unwrap().editor.wrap.on(), Some(false));
        assert_eq!(parse("[editor]\nwrap = \"auto\"\n").unwrap().editor.wrap.on(), None);
        let (cfg, warnings) = super::parse("cols = 90\n[editor]\nwrap = \"yes\"\n");
        assert_eq!((cfg.cols, cfg.editor.wrap.on()), (90, None));
        assert!(warnings[0].starts_with("editor.wrap"), "{warnings:?}");
    }

    #[test]
    fn preview_table() {
        let cfg = parse("").unwrap();
        assert_eq!(cfg.preview, Preview { open: PreviewOpen::Source, network: false });
        let cfg = parse("[preview]\nopen = \"preview\"\nnetwork = true\n").unwrap();
        assert_eq!(cfg.preview, Preview { open: PreviewOpen::Preview, network: true });
        assert_eq!(parse("[preview]\nopen = \"source\"\n").unwrap().preview.open, PreviewOpen::Source);
        // A bad value costs only that value.
        let (cfg, warnings) = super::parse("cols = 90\n[preview]\nopen = \"both\"\nnetwork = true\n");
        assert_eq!((cfg.cols, cfg.preview.open, cfg.preview.network), (90, PreviewOpen::Source, true));
        assert!(warnings[0].starts_with("preview.open"), "{warnings:?}");
        let (cfg, warnings) = super::parse("[preview]\nnetwork = \"yes\"\n");
        assert!(!cfg.preview.network);
        assert!(warnings[0].starts_with("preview.network"), "{warnings:?}");
    }

    #[test]
    fn browser_table() {
        let default = "https://duckduckgo.com/?q=";
        let cfg = parse("").unwrap();
        assert_eq!(
            cfg.browser,
            Browser { links: Links::System, search: default.into(), agent_profile: AgentProfile::Shared, agent_engine: Engine::WebKit, block_ads: true }
        );
        let cfg = parse("[browser]\nlinks = \"nyx\"\nsearch = \"http://localhost:8080/?q=\"\n").unwrap();
        assert_eq!(cfg.browser, Browser { links: Links::Nyx, search: "http://localhost:8080/?q=".into(), ..Browser::default() });
        let cfg = parse("[browser]\nagent_profile = \"separate\"\nblock_ads = false\n").unwrap();
        assert_eq!((cfg.browser.agent_profile, cfg.browser.block_ads), (AgentProfile::Separate, false));
        let (cfg, warnings) = super::parse("[browser]\nagent_profile = \"mine\"\nblock_ads = 0\n");
        assert_eq!((cfg.browser.agent_profile, cfg.browser.block_ads), (AgentProfile::Shared, true));
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert_eq!(parse("[browser]\nagent_engine = \"chrome\"\n").unwrap().browser.agent_engine, Engine::Chrome);
        let (cfg, warnings) = super::parse("[browser]\nagent_engine = \"firefox\"\nblock_ads = false\n");
        assert_eq!((cfg.browser.agent_engine, cfg.browser.block_ads), (Engine::WebKit, false));
        assert!(warnings.len() == 1 && warnings[0].starts_with("browser.agent_engine"), "{warnings:?}");
        assert_eq!(parse("[browser]\nlinks = \"system\"\n").unwrap().browser.links, Links::System);
        // A bad value costs only that value.
        let (cfg, warnings) = super::parse("cols = 90\n[browser]\nlinks = \"safari\"\nsearch = \"https://s.test/?q=\"\n");
        assert_eq!((cfg.cols, cfg.browser.links, cfg.browser.search.as_str()), (90, Links::System, "https://s.test/?q="));
        assert!(warnings.len() == 1 && warnings[0].starts_with("browser.links"), "{warnings:?}");
        for bad in ["", "duckduckgo.com/?q=", "file:///etc/", "javascript:https://", "\\u001b[31m"] {
            let (cfg, warnings) = super::parse(&format!("[browser]\nlinks = \"nyx\"\nsearch = \"{bad}\"\n"));
            assert_eq!(cfg.browser, Browser { links: Links::Nyx, ..Browser::default() });
            assert!(warnings.len() == 1 && warnings[0].starts_with("browser.search"), "{warnings:?}");
            assert!(!warnings[0].contains('\u{1b}'), "{warnings:?}");
        }
        let (cfg, warnings) = super::parse("[browser]\nsearch = 3\n");
        assert_eq!(cfg.browser.search, default);
        assert!(warnings[0].starts_with("browser.search"), "{warnings:?}");
    }

    #[test]
    fn finder_editor() {
        assert_eq!(parse("").unwrap().finder.editor, None);
        let cfg = parse("[finder]\neditor = \"zed --wait\"\n").unwrap();
        assert_eq!(cfg.finder.editor.as_deref(), Some("zed --wait"));
        // Empty means NyX's own editor.
        assert_eq!(parse("[finder]\neditor = \"\"\n").unwrap().finder.editor, None);
        assert_eq!(parse("[finder]\neditor = \"  \"\n").unwrap().finder.editor, None);
        let (cfg, warnings) = super::parse("[finder]\neditor = \"vi\\u0000\"\n");
        assert_eq!(cfg.finder.editor, None);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        // A bad value or key skips that one only.
        let (cfg, warnings) = super::parse("cols = 90\n[finder]\neditor = 3\n");
        assert_eq!((cfg.cols, cfg.finder.editor), (90, None));
        assert!(warnings[0].starts_with("finder.editor"), "{warnings:?}");
        let (_, warnings) = super::parse("[finder]\neditr = \"vi\"\n");
        assert!(warnings[0].contains("editr"), "{warnings:?}");
    }

    #[test]
    fn shell_as_a_line_or_as_words() {
        let cfg = parse("shell = \"zsh -c 'tmux new -A -s main'\"\n").unwrap();
        assert!(matches!(cfg.shell, Some(Shell::Line(_))));
        assert!(cfg.shell.unwrap().command().is_some());
        let cfg = parse("shell = [\"/opt/homebrew/bin/fish\", \"-l\"]\n").unwrap();
        assert_eq!(cfg.shell, Some(Shell::Words(vec!["/opt/homebrew/bin/fish".into(), "-l".into()])));
        assert!(parse("shell = []\n").unwrap().shell.unwrap().command().is_none());
        assert!(parse("shell = 1\n").is_err());
    }

    #[test]
    fn font_size_is_kept_in_range() {
        assert_eq!(parse("font_size = 14.5\n").unwrap().font_size, 14.5);
        for (text, size) in [("0", 6.0), ("-3", 6.0), ("200", 72.0), ("nan", 13.0), ("inf", 13.0), ("-inf", 13.0)] {
            let (cfg, warnings) = super::parse(&format!("font_size = {text}\n"));
            assert_eq!(cfg.font_size, size, "{text}");
            assert_eq!(warnings.len(), 1, "{text}: {warnings:?}");
            assert!(warnings[0].starts_with("font_size"), "{warnings:?}");
        }
    }

    #[test]
    fn bad_colors_are_reported() {
        let cfg = parse("[colors]\nforeground = \"123456\"\nbackground = \" #ABCDEF \"\n").unwrap();
        assert_eq!(cfg.colors.theme().fg, [0x12, 0x34, 0x56]);
        assert_eq!(cfg.colors.theme().bg, [0xAB, 0xCD, 0xEF]);
        let def = Colors::default();
        let text = "[colors]\nforeground = \"red\"\nbackground = \"#12345\"\ncursor = \"+12345\"\nselection = \"#1234567\"\n\
                    palette = [\"#000000\", \"-00001\", \"##000000\"]\n";
        let (cfg, warnings) = super::parse(text);
        assert_eq!(warnings.len(), 6, "{warnings:?}");
        for key in ["foreground", "background", "cursor", "selection", "palette[1]", "palette[2]"] {
            assert!(warnings.iter().any(|w| w.starts_with(&format!("colors.{key}:"))), "{key} in {warnings:?}");
        }
        assert_eq!(cfg.colors.foreground, def.foreground);
        assert_eq!(cfg.colors.cursor, def.cursor);
        assert_eq!(cfg.colors.palette, ["#000000", &def.palette[1], &def.palette[2]]);
        assert_eq!(hex("+12345"), None);
        // More than 16 entries: the rest are dropped, with one warning.
        let palette = vec!["\"#000000\""; 18].join(", ");
        let (cfg, warnings) = super::parse(&format!("[colors]\npalette = [{palette}]\n"));
        assert_eq!(cfg.colors.palette.len(), 16);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].starts_with("colors.palette: 2 entries"), "{warnings:?}");
    }

    #[test]
    fn env_names_and_values_are_checked() {
        // TOML lets a NUL through as an escape.
        let (cfg, warnings) = super::parse("[env]\nA = \"a\\u0000b\"\nB = \"b\"\n");
        assert!(!cfg.env.contains_key("A"));
        assert_eq!(cfg.env["B"], "b");
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].starts_with("env.A:"), "{warnings:?}");
        let (cfg, warnings) = super::parse("[env]\n\"\" = \"x\"\n\"A=B\" = \"x\"\n\"C\\u0000\" = \"x\"\nD = \"x=y\"\n");
        assert_eq!(cfg.env.keys().collect::<Vec<_>>(), ["D"]);
        assert_eq!(cfg.env["D"], "x=y");
        assert_eq!(warnings.len(), 3, "{warnings:?}");
    }

    #[test]
    fn warnings_hold_no_control_characters() {
        // Quoted keys may hold any character as an escape; the warnings
        // are shown in a terminal.
        let text = concat!(
            "\"a\\u001b]0;x\\u0007\\nb\" = 1\n",
            "[glass]\n\"c\\u001b[2J\" = 1\n",
            "[colors]\n\"d\\r\" = 1\n",
            "[env]\n\"E\\u001b[31m\" = [1]\n\"F\\u0085\" = \"a\\u0000\"\n\"G\\n\" = \"=\\u0000\"\n",
        );
        let (_, warnings) = super::parse(text);
        assert_eq!(warnings.len(), 6, "{warnings:?}");
        for w in &warnings {
            assert!(!w.chars().any(char::is_control), "{w:?}");
        }
        assert!(warnings.iter().any(|w| w.contains("`a\\u{1b}]0;x\\u{7}\\nb`")), "{warnings:?}");
        assert!(warnings.iter().any(|w| w.starts_with("env.E\\u{1b}[31m: expected a string")), "{warnings:?}");
        // Ordinary names read as before.
        let (_, warnings) = super::parse("font-size = 15\n[env]\nX = [1]\n");
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert!(warnings.iter().any(|w| w == "unknown setting `font-size` (did you mean `font_size`?); skipped"));
        assert!(warnings.iter().any(|w| w.starts_with("env.X: expected a string")), "{warnings:?}");
    }

    #[test]
    fn toml_error_line_is_where_it_starts() {
        for (text, line) in [("cols = 90\n= 1\n", 2), ("= 1\n", 1), ("a = 1\n\nb = = 2\n", 3)] {
            let (_, warnings) = super::parse(text);
            assert!(warnings[0].starts_with(&format!("not valid TOML (line {line})")), "{text:?}: {warnings:?}");
        }
    }

    #[test]
    fn a_word_in_single_quotes_is_replaced_too() {
        let set = |text: &str| with_keys(text, "browser", &[("agent_engine", "\"webkit\"".into())]);
        assert_eq!(set("[browser]\nagent_engine = 'chrome' # for now\n").as_deref(), Some("[browser]\nagent_engine = \"webkit\" # for now\n"));
        assert_eq!(set("[browser]\nagent_engine = 'chrome\"\n"), None, "not a config");
        assert_eq!(set("[browser]\nagent_engine = \"\"\"chrome\"\"\"\n"), None);
    }

    #[test]
    fn what_cannot_be_changed_is_not_said_to_be_a_table() {
        let path = std::env::temp_dir().join(format!("nyx-config-odd-{}.toml", std::process::id()));
        std::fs::write(&path, "[browser]\nagent_engine = \"\"\"chrome\"\"\"\n").unwrap();
        let why = save_agent_engine_to(path.clone(), Engine::WebKit).unwrap_err();
        std::fs::remove_file(&path).unwrap();
        assert!(why.contains("by hand") && !why.contains("not a plain table"), "{why}");
    }

    #[test]
    fn the_engine_of_agents_is_saved_and_nothing_else_changes() {
        let dir = std::env::temp_dir().join(format!("nyx-config-{}-engine", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("config.toml");
        let read = || std::fs::read_to_string(&path).unwrap();
        save_agent_engine_to(path.clone(), Engine::Chrome).unwrap();
        assert_eq!(read(), "[browser]\nagent_engine = \"chrome\"\n");
        std::fs::write(&path, "cols = 90\n[browser] # pages\nagent_engine = \"chrome\" # for now\nlinks = \"nyx\"\n\n[glass]\nfill = 1\n").unwrap();
        save_agent_engine_to(path.clone(), Engine::WebKit).unwrap();
        assert_eq!(read(), "cols = 90\n[browser] # pages\nagent_engine = \"webkit\" # for now\nlinks = \"nyx\"\n\n[glass]\nfill = 1\n");
        std::fs::write(&path, "browser = { links = \"nyx\" }\n").unwrap();
        assert!(save_agent_engine_to(path.clone(), Engine::Chrome).unwrap_err().contains("by hand"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn glass_is_not_saved_over_a_dangling_symlink() {
        let dir = std::env::temp_dir().join(format!("nyx-config-{}-dangling", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let link = dir.join("config.toml");
        let target = dir.join("dotfiles/nyx.toml");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let err = save_glass_to(link.clone(), Glass::default()).unwrap_err();
        assert!(err.contains("does not exist"), "{err}");
        assert_eq!(std::fs::read_link(&link).unwrap(), target);
        assert!(!target.exists());
        // A link to a file that exists edits that file.
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(&target, "cols = 90\n").unwrap();
        save_glass_to(link.clone(), Glass::default()).unwrap();
        assert_eq!(std::fs::read_link(&link).unwrap(), target);
        assert!(std::fs::read_to_string(&target).unwrap().contains("[glass]"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod repro {
    use super::*;

    /// One mistake anywhere used to throw the whole file away: the user's
    /// shell, font, colours and [env] all silently reverted to defaults (the
    /// error went to stderr, which nobody sees when NyX starts from the
    /// Dock). Now only the bad setting is skipped, and it is reported.
    #[test]
    fn one_bad_key_keeps_the_rest_of_the_config() {
        let text = "font_family = \"JetBrains Mono\"\nshell = \"/opt/homebrew/bin/fish -l\"\nfont-size = 15\n";
        let (cfg, warnings) = parse(text);
        assert_eq!(cfg.font_family, "JetBrains Mono");
        assert_eq!(cfg.shell, Some(Shell::Line("/opt/homebrew/bin/fish -l".into())));
        assert_eq!(warnings, ["unknown setting `font-size` (did you mean `font_size`?); skipped"]);

        let text = "font_family = \"JetBrains Mono\"\n[env]\nNODE_OPTIONS = \"--max-old-space-size=8192\"\nDEBUG = 1\n";
        let (cfg, warnings) = parse(text);
        assert_eq!(cfg.font_family, "JetBrains Mono");
        assert_eq!(cfg.env["NODE_OPTIONS"], "--max-old-space-size=8192");
        assert_eq!(cfg.env["DEBUG"], "1");
        assert!(warnings.is_empty(), "{warnings:?}");

        // A value of the wrong type skips that value only, nested ones too.
        let text = "font_size = \"big\"\ncols = 90\n[glass]\nfill = 0.5\nblur = \"x\"\n[colors]\nforeground = 3\nbackground = \"#000000\"\n[env]\nX = [1]\nY = \"y\"\n";
        let (cfg, warnings) = parse(text);
        assert_eq!(cfg.font_size, Config::default().font_size);
        assert_eq!(cfg.cols, 90);
        assert_eq!((cfg.glass.fill, cfg.glass.blur), (0.5, Glass::default().blur));
        assert_eq!(cfg.colors.background, "#000000");
        assert_eq!(cfg.colors.foreground, Colors::default().foreground);
        assert_eq!(cfg.env.get("Y").map(String::as_str), Some("y"));
        assert!(!cfg.env.contains_key("X"));
        assert_eq!(warnings.len(), 4, "{warnings:?}");
        for key in ["font_size", "glass.blur", "colors.foreground", "env.X"] {
            assert!(warnings.iter().any(|w| w.starts_with(key)), "{key} in {warnings:?}");
        }

        // Only a file that is not TOML at all falls back to the defaults.
        let (cfg, warnings) = parse("cols = 90\nrows = [\n");
        assert_eq!(cfg.cols, Config::default().cols);
        assert!(warnings[0].starts_with("not valid TOML (line "), "{warnings:?}");
    }
}
