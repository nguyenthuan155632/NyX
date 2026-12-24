use super::*;

pub(super) struct Shared {
    pub(super) set: SyntaxSet,
    theme: Theme,
}

pub(super) static SHARED: OnceLock<Shared> = OnceLock::new();
static LOADER: Once = Once::new();

fn load() -> Shared {
    Shared {
        set: two_face::syntax::extra_newlines(),
        theme: theme(),
    }
}

/// Loads the set if needed and the contexts of one syntax, which syntect loads on first use.
pub(super) fn warm(name: &str) {
    let shared = SHARED.get_or_init(load);
    if let Some(syntax) = shared.set.find_syntax_by_name(name) {
        let _ = ParseState::new(syntax).parse_line("\n", &shared.set);
    }
}

/// Starts loading the syntax set in the background, if it has not started yet.
/// Optional: a highlighter starts it anyway.
pub fn preload() {
    LOADER.call_once(|| {
        let spawned = std::thread::Builder::new()
            .name("syntax-load".into())
            .spawn(|| {
                SHARED.get_or_init(load);
            });
        if spawned.is_err() {
            SHARED.get_or_init(load);
        }
    });
}

pub(super) type State = (ParseState, HighlightState);

/// What is ready once the syntax set has loaded.
pub(super) struct Engine {
    pub(super) shared: &'static Shared,
    pub(super) syntax: &'static SyntaxReference,
    hl: ThemeHighlighter<'static>,
    pub(super) initial: Arc<State>,
}

impl Engine {
    pub(super) fn new(shared: &'static Shared, syntax: &'static SyntaxReference) -> Engine {
        let hl = ThemeHighlighter::new(&shared.theme);
        let initial = Arc::new((ParseState::new(syntax), HighlightState::new(&hl, ScopeStack::new())));
        Engine { shared, syntax, hl, initial }
    }

    fn set(&self) -> &'static SyntaxSet {
        &self.shared.set
    }
}

/// One line parsed: its spans, the state after it, and what the parse cost said.
pub(super) struct Parsed {
    pub(super) spans: Vec<Span>,
    pub(super) end: Arc<State>,
    pub(super) slow: u8,
    pub(super) defer: bool,
}

/// Parses `line` from `start`; `slow` is the line's count of slow parses.
pub(super) fn parse(engine: &Engine, buf: &mut String, start: &Arc<State>, line: RopeSlice, slow: u8) -> Parsed {
    let plain = |slow| Parsed { spans: Vec::new(), end: start.clone(), slow, defer: false };
    if slow >= SLOW || line.len_bytes() > MAX_LINE_BYTES + 2 {
        return plain(slow);
    }
    buf.clear();
    for chunk in line.chunks() {
        buf.push_str(chunk);
    }
    if buf.ends_with('\n') {
        buf.pop();
        if buf.ends_with('\r') {
            buf.pop();
        }
    }
    let text_len = buf.len();
    buf.push('\n');
    let buf: &str = buf;
    // Timed twice when slow, the first time maybe compiling.
    let probe_slow = || too_slow(engine, start, buf, text_len) && too_slow(engine, start, buf, text_len);
    if text_len > MAX_LINE_BYTES {
        plain(0)
    } else if text_len > PROBE && probe_slow() {
        plain(SLOW)
    } else {
        let t = cpu_time();
        let (spans, end) = highlight_line(engine, start, buf, text_len);
        let took = cpu_time().saturating_sub(t);
        let slow = if text_len > PROBE && took > SLOW_LINE { slow + 1 } else { 0 };
        Parsed { spans, end, slow, defer: took > DEFER_LINE }
    }
}

/// Spans of each line of `text`, parsed from the top; blocks while the syntax set
/// loads. None when the language has no syntax or `text` is too large to highlight.
/// Lines longer than `MAX_LINE_BYTES` get no spans.
pub fn highlight_text(lang: &'static Language, text: &str) -> Option<Vec<Vec<Span>>> {
    let name = lang.syntax?;
    if text.len() > MAX_FILE_BYTES {
        return None;
    }
    let shared: &'static Shared = SHARED.get_or_init(load);
    let syntax = shared.set.find_syntax_by_name(name)?;
    let engine = Engine::new(shared, syntax);
    let mut state = engine.initial.clone();
    let mut buf = String::new();
    let mut out = Vec::new();
    for line in text.split_inclusive('\n') {
        let line = line.strip_suffix('\n').unwrap_or(line);
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.len() > MAX_LINE_BYTES {
            out.push(Vec::new());
            continue;
        }
        buf.clear();
        buf.push_str(line);
        buf.push('\n');
        let (spans, end) = highlight_line(&engine, &state, &buf, line.len());
        out.push(spans);
        state = end;
    }
    Some(out)
}

/// Whether parsing `line` (of `text_len` bytes and its "\n") would take
/// longer than `PROBE_LIMIT`, judged by the time its first `PROBE` bytes take.
fn too_slow(engine: &Engine, start: &Arc<State>, line: &str, text_len: usize) -> bool {
    let mut cut = PROBE;
    while !line.is_char_boundary(cut) {
        cut -= 1;
    }
    let mut parse = start.0.clone();
    let t = cpu_time();
    let _ = parse.parse_line(&line[..cut], engine.set());
    cpu_time().saturating_sub(t).as_secs_f64() * (text_len as f64 / cut as f64) > PROBE_LIMIT.as_secs_f64()
}

/// CPU time of this thread: what a parse costs, whatever else the machine
/// is doing.
fn cpu_time() -> Duration {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: `ts` is a valid timespec to write to.
    if unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut ts) } != 0 {
        return Duration::ZERO;
    }
    Duration::new(ts.tv_sec as u64, ts.tv_nsec as u32)
}

/// Spans of one line (with its "\n") and the state after it.
fn highlight_line(
    engine: &Engine,
    start: &Arc<State>,
    line: &str,
    text_len: usize,
) -> (Vec<Span>, Arc<State>) {
    let (mut parse, mut hstate) = (**start).clone();
    let Ok(ops) = parse.parse_line(line, engine.set()) else {
        return (Vec::new(), start.clone());
    };
    let mut spans: Vec<Span> = Vec::new();
    for (style, _, range) in RangedHighlightIterator::new(&mut hstate, &ops, line, &engine.hl) {
        let end = range.end.min(text_len);
        if range.start >= end {
            continue;
        }
        let style = to_style(style);
        if style == Style::default() {
            continue;
        }
        match spans.last_mut() {
            Some(last) if last.end == range.start && last.style == style => last.end = end,
            _ => spans.push(Span {
                start: range.start,
                end,
                style,
            }),
        }
    }
    let end = if start.0 == parse && start.1 == hstate {
        start.clone()
    } else {
        Arc::new((parse, hstate))
    };
    (spans, end)
}

fn to_style(s: syntect::highlighting::Style) -> Style {
    let c = s.foreground;
    let fg = (c != DEFAULT_FG).then_some([c.r, c.g, c.b]);
    Style {
        fg,
        bold: s.font_style.contains(FontStyle::BOLD),
        italic: s.font_style.contains(FontStyle::ITALIC),
    }
}
