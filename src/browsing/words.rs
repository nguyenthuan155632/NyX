use super::dialogs::ONLY_CHROME;
use super::mouse::told;
use super::*;
use crate::pagescript::mouse as script;

/// Answers these tickets. Every reply goes through here: it is printed in a
/// terminal as it is, so nothing in it may act on that terminal.
pub(super) fn reply(out: &mut Vec<Effect>, tickets: &[u64], text: &str) {
    if tickets.is_empty() {
        return;
    }
    let text = printable(text);
    out.extend(tickets.iter().map(|&ticket| Effect::Reply { ticket, text: text.clone() }));
}

/// `text` without control characters other than line breaks and tabs, and no
/// longer than a reply may be.
pub(super) fn printable(text: &str) -> String {
    let mut text: String = text.chars().filter(|&c| !c.is_control() || c == '\n' || c == '\t').collect();
    if text.len() > REPLY {
        text.truncate(text.floor_char_boundary(REPLY));
        text.push_str("\ncut here, the page is longer; nyx web read e<id> reads a part of it");
    }
    text
}

pub(super) fn needs_permission(prompt: &Prompt) -> String {
    format!("needs-permission p{}  {}", prompt.id, wanted(&prompt.ask))
}

/// What the person is asked to allow.
pub fn wanted(ask: &Ask) -> String {
    match ask {
        Ask::Site { url, .. } => format!("open {}", host(url).unwrap_or_default()),
        Ask::Submit { .. } => "submit form".into(),
        Ask::Password { key: Some(key), .. } => format!("press {} in a password field", key.name()),
        Ask::Password { .. } => "type into a password field".into(),
        Ask::Download { name, host, .. } => format!("download {} from {}", quoted(&tidy(name)), tidy(host)),
        Ask::Files { files, host, .. } => gives(files, host),
        Ask::Permission { what, .. } => (*what).to_string(),
    }
}

/// Whether `reply` says that its step did not happen, so that it can be asked for
/// again as it is.
pub fn undone(reply: &str) -> bool {
    let mut lines = reply.lines();
    let head = lines.next().unwrap_or_default();
    head.starts_with(NOTHING) || head.ends_with(ONLY_CHROME) || [THEIRS, NOT_YOURS, GOES_ON].contains(&head) || lines.any(|l| l == NOT_DONE)
}

/// `give “a.png”, “b.png” to docs.rs`.
pub(super) fn gives(files: &[PathBuf], host: &str) -> String {
    format!("give {} to {}", file_names(files), tidy(host))
}

/// The names of `files` without their folders.
pub(super) fn file_names(files: &[PathBuf]) -> String {
    let name = |f: &PathBuf| quoted(&tidy(&f.file_name().unwrap_or_default().to_string_lossy()));
    files.iter().map(name).collect::<Vec<_>>().join(", ")
}

pub(super) fn no_answer(e: &str) -> String {
    match e.strip_prefix(pagescript::OTHER) {
        Some(what) => format!("{}{}", pagescript::OTHER, tidy(what)),
        None => format!("error  {}", tidy(e)),
    }
}

/// The elements whose marks are in what an agent is given of a page. `changes`:
/// the lines begin with `+ ` or `- `, and what is gone is not given.
pub(super) fn given_in(text: &str, changes: bool) -> HashSet<u32> {
    let lines = text.lines().filter(|line| !changes || !line.starts_with("- "));
    let marks = lines.flat_map(|line| line.match_indices("[e").map(move |(at, _)| &line[at..]).filter(|mark| webreading::is_mark(mark)));
    marks.filter_map(|mark| mark[2..].split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()).collect()
}

/// What an agent is told of a page that did not load.
pub(super) fn failure_reply(url: &str, failure: &Failure) -> String {
    let site = host(url).unwrap_or_else(|| tidy(url));
    match failure {
        Failure::HostNotFound => format!("host-not-found  no site is named {site}"),
        Failure::Offline => "offline  this Mac has no network".into(),
        Failure::Refused => match local_port(url) {
            Some(port) => format!("port-closed  nothing answers on port {port} of this Mac"),
            None => format!("error  {site} refused the connection"),
        },
        Failure::Certificate(why) => format!("bad-certificate  {site} can’t prove who it is: {}", tidy(why)),
        Failure::Other(why) => format!("error  {}", tidy(why)),
    }
}

/// The port of a URL on this Mac.
pub(super) fn local_port(url: &str) -> Option<u16> {
    let (host, port) = authority(url)?;
    let default = if url.to_ascii_lowercase().starts_with("https:") { 443 } else { 80 };
    LOOPBACK.contains(&host.as_str()).then_some(port.unwrap_or(default))
}

/// Why `want` is not found, with what comes nearest to it.
pub(super) fn not_it(want: &webfit::Element, not: &webfit::Not, sought: &webfit::Sought) -> String {
    let what = tidy(&want.words());
    let why = match not {
        webfit::Not::None => format!("there is no {what}"),
        webfit::Not::Several(n) => format!("{n} fit {what}, and nothing tells which is meant"),
        webfit::Not::Alike(n) => format!("{what} was one of {n} when this was saved, and nothing told them apart"),
        webfit::Not::Elsewhere { was, is } => format!("{what} goes to {} now, and went to {} when this was saved", tidy(is), tidy(was)),
    };
    let near: String = webfit::nearest(want, sought).into_iter().map(|t| format!("\nnearest  {}", tidy(&webfit::line(t)))).collect();
    why + &near
}

/// Why `target`, about to be acted on, is not what `step` of a flow means, if
/// it is not: the page had time to change it since it was found.
pub(super) fn differs(step: &webflow::Step, target: &Target) -> Option<String> {
    let form = |to: &Option<String>| match to.as_deref() {
        None => "no form".to_string(),
        Some("") => "a form to no site".into(),
        Some(to) => format!("a form to {to}"),
    };
    let to = target.submit.as_ref().map(goes_to);
    let Some(want) = &step.element else {
        // A key for the page: the focus was nowhere when this was saved.
        let name = quoted(&tidy(&target.name));
        return if target.id.is_some() {
            Some(format!("{name} has the focus now, and nothing had it when this was saved"))
        } else {
            (step.submits != to).then(|| format!("the key sends {} now, and sent {} when this was saved", form(&to), form(&step.submits)))
        };
    };
    let other = is_other(want, target).or_else(|| is_other(step.to.as_ref()?, target.to.as_deref()?));
    if other.is_some() {
        return other;
    }
    (step.submits != to).then(|| format!("{} sends {} now, and sent {} when this was saved", tidy(&want.words()), form(&to), form(&step.submits)))
}

/// Why `target` is not `want`, if it is not.
fn is_other(want: &webfit::Element, target: &Target) -> Option<String> {
    let Some(seen) = &target.seen else { return Some("what was found is no longer what it was".into()) };
    let mut found = vec![seen.it.clone()];
    found.extend(seen.others.iter().cloned());
    let sought = webfit::Sought { found, ..webfit::Sought::default() };
    match webfit::choose(want, &sought) {
        Ok(0) => None,
        Ok(_) => Some(format!("{} is another element now", tidy(&want.words()))),
        Err(not) => Some(not_it(want, &not, &sought)),
    }
}

/// The site a form goes to, as a flow keeps it.
pub(super) fn goes_to(submit: &Submit) -> String {
    webflow::origin(&submit.action).unwrap_or_default()
}

/// The script of what lands on the page: what the mouse does, or a key.
pub(super) fn lands(act: &Act) -> Option<String> {
    match act {
        Act::Click { id, at, how, .. } if !how.is_plain() => Some(script::click_as(*id, at.as_ref().map(|at| (at.x, at.y)), how)),
        Act::Hover(end) => Some(script::hover(end.id?, end.point())),
        Act::Drag { from, to } => Some(script::drag(from.told(), &told(to))),
        Act::Click { id, at: Some(at), .. } => Some(pagescript::click_at(*id, at.x, at.y)),
        Act::Click { id, .. } => Some(pagescript::click(*id)),
        Act::Press { key, id, password, .. } => Some(pagescript::press(*id, *key, *password)),
        _ => None,
    }
}

/// The result `told` of a step together with `read`, that of the reading after
/// it: one first line, the page, and what is to be noted. A page that could
/// not be read takes nothing from the step, which was done.
pub(super) fn with_page(told: &str, read: &str) -> String {
    let head = told.lines().next().unwrap_or_default();
    let notes: String = told.lines().skip(1).filter(|l| l.starts_with("note  ")).map(|l| format!("\n{l}")).collect();
    let Some(read) = read.strip_prefix("ok  ") else {
        return format!("{head}{notes}\nnote  the page was not read: {}", read.lines().next().unwrap_or_default());
    };
    let (holds, page) = read.split_once('\n').unwrap_or((read, ""));
    // An `open` says it already but for the number of the text, and one that typed
    // says nothing else.
    let (what, number) = holds.split_at(holds.rfind(", text ").unwrap_or(holds.len()));
    let holds = match head {
        "ok" => format!("  {holds}"),
        head if head.ends_with(&format!(", {what}")) => number.to_string(),
        _ => format!(", {holds}"),
    };
    format!("{head}{holds}\n{page}{notes}")
}

/// Which lines of `page` are whole within `parts` of it.
pub(super) fn whole_lines(page: &str, parts: &[std::ops::Range<usize>]) -> Vec<Given> {
    let within = |&(at, line): &(usize, &str)| parts.iter().any(|p| p.start <= at && at + line.len() <= p.end);
    webreading::lines(page).iter().map(|line| if within(line) { Given::All } else { Given::Nothing }).collect()
}

/// Whether a scroll reached an end.
pub(super) fn edge_note(edge: Option<Edge>) -> &'static str {
    match edge {
        Some(Edge::Bottom) => "\nnote  at the bottom",
        Some(Edge::Top) => "\nnote  at the top",
        Some(Edge::All) => "\nnote  nothing to scroll: all of it is in view",
        None => "",
    }
}

/// How large the page in a picture is, which is what `click --at` counts in.
/// `wide`: the picture's own dots.
pub(super) fn size_note(look: &Look, wide: u32) -> String {
    if look.width <= 0.0 {
        return String::new();
    }
    let (width, height) = (look.width.round(), look.height.round());
    let dots = (f64::from(wide) / look.width * 100.0).round() / 100.0;
    let scale = if dots == 1.0 || wide == 0 { String::new() } else { format!("; the picture has {dots} dots to a px, so divide what you measure in it by {dots} for click --at") };
    format!("\nnote  {width}x{height} px, page scrolled to y={}{scale}", look.y)
}

/// What follows a text that lacks what the largest thing in view may say.
pub(super) fn wordless_note(Wordless { id, canvas }: Wordless) -> String {
    let what = if canvas { "a canvas" } else { "a picture without a description" };
    format!("\nnote  e{id}, {what}, takes much of the view and its words are not in this text; nyx web read --ocr e{id} reads them, nyx web shot e{id} FILE shows it")
}

/// What an agent is told of the pictures it was given, `file` the first. `why`:
/// they are not what it asked for. `number`: what it holds with them.
pub(super) fn given_note(file: &Path, order: Order, list: &[webpictures::Picture], why: Option<&str>, look: &Look, number: &str) -> String {
    let line = |p: &webpictures::Picture| format!("{}, {}", webpictures::shows(&p.map), webpictures::way(&p.map));
    let [one] = list else {
        let lines: Vec<String> = list.iter().enumerate().map(|(n, p)| format!("{}  {}", webpictures::file(file, n).display(), line(p))).collect();
        return format!("ok  {} of what changed{number}\n{}", count(list.len(), "picture"), lines.join("\n"));
    };
    if order.of == Of::View {
        return format!("ok  {}{number}{}", file.display(), size_note(look, one.map.width));
    }
    let what = if matches!(order.of, Of::Changes(_)) && why.is_none() { ", what changed" } else { "" };
    let mut text = format!("ok  {}{what}{number}", file.display());
    if let Some(why) = why {
        text.push_str(&format!("\nnote  {why}, so this is all that is in view, reduced"));
    }
    if look.part.as_ref().is_some_and(|part| part.cut) {
        text.push_str("\nnote  only a part of it is in view, and in the picture");
    }
    let at = if one.map.part.x == 0 && one.map.part.y == 0 && matches!(order.of, Of::Small | Of::Changes(_)) { format!(", page scrolled to y={}", look.y) } else { String::new() };
    format!("{text}\nnote  {}{at}", line(one))
}

/// Where something keeps moving that no picture of what changed is of.
pub(super) fn moves_note(moves: &[Rect<f64>]) -> String {
    let place = |r: &Rect<f64>| format!("{}x{} px at {},{}", r.width.round(), r.height.round(), r.x.round(), r.y.round());
    let more = if moves.len() > 3 { format!(" and {} more", moves.len() - 3) } else { String::new() };
    let places: Vec<String> = moves.iter().take(3).map(place).collect();
    if moves.is_empty() { String::new() } else { format!("\nnote  something keeps moving in {}{more}, so that is no change here; nyx web shot FILE shows it", places.join(", ")) }
}

/// Most lines of recognised text in a reply.
const MOST_LINES: usize = 400;

/// The text recognised in what is in view, or in element `id`.
pub(super) fn recognised(lines: &[webpictures::Read], unknown: &[String], id: Option<u32>, cut: bool) -> String {
    let what = id.map_or_else(|| "what is in view".into(), |id| format!("e{id}"));
    let mut text = if lines.is_empty() {
        format!("ok  no text recognised in the picture of {what}")
    } else {
        format!("ok  {} recognised in the picture of {what}, which may be wrong; each after its point for click --at", count(lines.len(), "line"))
    };
    for line in lines.iter().take(MOST_LINES) {
        // It must not pass for a reference.
        let words = tidy(&line.text).replace("[e", "[ e");
        let unsure = if line.sure { "" } else { "  (unsure)" };
        text.push_str(&format!("\n{},{}  {words}{unsure}", line.at.x.max(0.0).round(), line.at.y.max(0.0).round()));
    }
    if lines.len() > MOST_LINES {
        text.push_str(&format!("\nnote  {} more lines are left out", lines.len() - MOST_LINES));
    }
    if cut {
        text.push_str("\nnote  only the part of it in view was read");
    }
    if !unknown.is_empty() {
        text.push_str(&format!("\nnote  this Mac does not recognise {}", unknown.iter().map(|l| tidy(l)).collect::<Vec<_>>().join(", ")));
    }
    text
}

/// Most elements named for one place that changed.
const MOST_NEAR: usize = 3;

/// `120,340 300x40 px  e14 “Total”`: where something changed, and what of
/// `things` is there, or the nearest of them.
pub(super) fn place(part: &Rect<f64>, things: &[Thing]) -> String {
    let at = format!("{},{} {}x{} px", part.x.round(), part.y.round(), part.width.round(), part.height.round());
    let area = [part.x, part.y, part.width, part.height];
    // How much of an element changed; one that is larger than the change is
    // around it, and says less.
    let share = |t: &Thing| {
        let own: f64 = t.boxes.iter().map(|b| b[2] * b[3]).sum();
        t.boxes.iter().map(|b| webmarks::overlap(b, &area)).sum::<f64>() / own.max(1.0)
    };
    let mut there: Vec<(f64, &Thing)> = things.iter().map(|t| (share(t), t)).filter(|(share, _)| *share > 0.0).collect();
    there.sort_by(|a, b| b.0.total_cmp(&a.0));
    if !there.is_empty() {
        let names: Vec<String> = there.iter().take(MOST_NEAR).map(|(_, t)| named(t.id, &tidy(&t.name))).collect();
        let more = if there.len() > MOST_NEAR { format!(" and {} more", there.len() - MOST_NEAR) } else { String::new() };
        return format!("{at}  {}{more}", names.join(", "));
    }
    let far = |t: &Thing| {
        let gap = |i: usize, b: &[f64; 4]| (b[i] - (area[i] + area[i + 2])).max(area[i] - (b[i] + b[i + 2])).max(0.0);
        t.boxes.iter().map(|b| gap(0, b).hypot(gap(1, b))).fold(f64::INFINITY, f64::min)
    };
    match things.iter().min_by(|a, b| far(a).total_cmp(&far(b))) {
        Some(near) => format!("{at}  near {}", named(near.id, &tidy(&near.name))),
        None => at,
    }
}

/// `Return in e4`, or only the key when it is for the page.
pub(super) fn key_in(key: Key, id: Option<u32>) -> String {
    id.map_or_else(|| key.name().to_string(), |id| format!("{} in e{id}", key.name()))
}

/// How many references a page has.
pub(super) fn references(s: &Snapshot) -> usize {
    s.elements.len() + s.more as usize
}

/// A part as it is given: it can begin within a line of the page, and what then
/// stands first is no line of NyX's either.
pub(super) fn own(part: &str) -> String {
    pagescript::its_own(part.to_string())
}

/// The line after part `n` of `parts` that says how to read on, or that it is
/// the last. Nothing for a page in one part. `over`: NyX reads no further.
pub(super) fn part_note(n: usize, parts: usize, over: bool) -> String {
    match n {
        _ if parts < 2 => String::new(),
        n if n < parts => format!("\nnote  part {n} of {parts}; nyx web read --part {} reads on", n + 1),
        _ if over => format!("\nnote  part {n} of {parts}, the last NyX reads, though the page goes on"),
        _ => format!("\nnote  part {n} of {parts}, the last"),
    }
}

/// `1 table, 1 code block`: what a page read holds.
pub(super) fn contents(s: &Snapshot) -> String {
    let parts = [(s.tables, "table"), (s.code_blocks, "code block"), (s.forms, "form")];
    let parts: Vec<String> = parts.iter().filter(|p| p.0 > 0).map(|&(n, what)| count(n as usize, what)).collect();
    if parts.is_empty() { count(references(s), "reference") } else { parts.join(", ") }
}

/// The elements of a page, one a line in columns, each line after a break.
pub(super) fn listing(s: &Snapshot) -> String {
    let shown = &s.elements[..s.elements.len().min(LISTED)];
    let ids: Vec<String> = shown.iter().map(|e| format!("e{}", e.id)).collect();
    let id_w = ids.iter().map(String::len).max().unwrap_or(0);
    let kind_w = shown.iter().map(|e| kind_word(e.kind).len()).max().unwrap_or(0);
    let mut out = String::new();
    for (id, e) in ids.iter().zip(shown) {
        let name: String = tidy(&e.name).chars().take(NAME).collect();
        let row = format!("\n{id:id_w$}  {:kind_w$}  {name}", kind_word(e.kind));
        out.push_str(row.trim_end_matches(' '));
    }
    if references(s) > shown.len() {
        out.push_str(&format!("\n{} more, in nyx web read", references(s) - shown.len()));
    }
    out
}

fn kind_word(kind: ElementKind) -> &'static str {
    match kind {
        ElementKind::Link => "link",
        ElementKind::Button => "button",
        ElementKind::Field | ElementKind::Area => "field",
        ElementKind::Select => "select",
        ElementKind::Check => "checkbox",
        ElementKind::Radio => "radio",
        ElementKind::Other => "element",
    }
}

pub(super) fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

pub(super) fn list(ids: &[u32]) -> String {
    ids.iter().map(|id| format!("e{id}")).collect::<Vec<_>>().join(", ")
}

/// A field the person edited: `e4`, or its name when it has no number.
pub(super) fn edit(id: u32, name: &str) -> String {
    match (id, tidy(name)) {
        (0, name) if name.is_empty() => "a field".into(),
        (0, name) => quoted(&name),
        _ => format!("e{id}"),
    }
}

pub(super) fn edits(all: &[(u32, String)]) -> String {
    all.iter().map(|(id, name)| edit(*id, name)).collect::<Vec<_>>().join(", ")
}

pub(super) fn quoted(text: &str) -> String {
    format!("“{}”", tidy(text))
}

/// `e14 “Fallback order”`, or `e14` for an element without a name.
pub(super) fn named(id: u32, name: &str) -> String {
    if name.is_empty() { format!("e{id}") } else { format!("e{id} {}", quoted(name)) }
}

/// A page's own words on one line: they must not pass for a line of NyX's,
/// nor turn the text around them.
pub(super) fn tidy(text: &str) -> String {
    let turns = |c: char| matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let text: String = text.chars().filter(|&c| !turns(c)).map(|c| if c.is_control() { ' ' } else { c }).collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
