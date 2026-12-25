use super::*;

// Who is driving ------------------------------------------------------------

/// What the pane's colour says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mood {
    You,
    Agent,
    Waiting,
}

impl Mood {
    pub(super) fn of(view: &View) -> Mood {
        match view.driver {
            _ if view.prompt.is_some() => Mood::Waiting,
            Driver::Agent(_) => Mood::Agent,
            Driver::Person | Driver::Paused(_) => Mood::You,
        }
    }

    pub(super) fn ink(self) -> Rgba {
        match self {
            Mood::You => MINT,
            Mood::Agent => PURPLE,
            Mood::Waiting => ORANGE,
        }
    }

    /// The driver bar's fill, its border and its quiet text.
    pub(super) fn bar(self) -> (Rgba, Rgba, Rgba) {
        match self {
            Mood::You => (SELECTED, SELECTED_BORDER, rgb(0xB0C4BB, 1.0)),
            Mood::Agent => (rgb(0x241F38, 1.0), rgb(0x6B5AA0, 1.0), rgb(0xA99FC9, 1.0)),
            Mood::Waiting => (rgb(0x2E2620, 1.0), rgb(0x7A5540, 1.0), rgb(0xC0AA9C, 1.0)),
        }
    }

    fn glyph(self) -> Glyph {
        match self {
            Mood::You => Glyph::Person,
            Mood::Agent => Glyph::Robot,
            Mood::Waiting => Glyph::Ask,
        }
    }
}

/// The agent's name, as the prompts and bars say it.
pub(super) fn agent<'a>(view: &View<'a>) -> &'a str {
    match view.driver {
        Driver::Agent(name) | Driver::Paused(name) => name,
        Driver::Person => "the agent",
    }
}

// The address row -----------------------------------------------------------

/// A 26 point button that is only its glyph; dim and dead when `on` is false.
fn tool(ui: &mut Ui, out: &mut Vec<Prim>, (x, cy): (f32, f32), g: Glyph, hit: Hit, on: bool) {
    let s = ui.s;
    let r = Rect::new(x, cy - 13.0 * s, 26.0 * s, 26.0 * s);
    let hover = on && ui.hover == hit;
    if hover {
        quad(out, r, 7.0 * s, HOVER);
    }
    let c = match (on, hover) {
        (false, _) => DISABLED,
        (true, false) => TEXT_2,
        (true, true) => TEXT,
    };
    glyph(out, g, r.x + 5.5 * s, cy - 7.5 * s, 15.0 * s, c);
    if on {
        ui.hits.push((r, hit));
    }
}

pub(super) fn address_row(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, narrow: bool, index: usize, view: &View, (extras, hover, keys): (&Extras, webextras::Hit, bool)) {
    let (s, hair) = (ui.s, ui.hair);
    quad(out, Rect::new(r.x, r.y + r.h - hair, r.w, hair), 0.0, BORDER);
    let cy = r.y + (r.h - hair) / 2.0;
    let side = (6.0 * s).min(r.w / 2.0);
    let (mut x, mut end) = (r.x + side, r.x + r.w - side);
    // Also in a narrow pane: a page beside a terminal has no other button
    // that closes it. In the very narrowest whose site it is matters more.
    if r.w >= CLOSES * s {
        end -= 26.0 * s;
        tool(ui, out, (end, cy), Glyph::Git(Icon::Cross), Hit::WebClose(index), true);
        end -= 4.0 * s;
    }
    if !narrow {
        let tools = [
            (Glyph::Back, Hit::WebBack(index), view.can_back),
            (Glyph::Forward, Hit::WebForward(index), view.can_forward),
            (Glyph::Reload, Hit::WebReload(index), true),
        ];
        for (g, hit, on) in tools {
            tool(ui, out, (x, cy), g, hit, on);
            x += 30.0 * s;
        }
        end -= 26.0 * s;
        tool(ui, out, (end, cy), Glyph::External, Hit::WebSystem(index), true);
        end -= 4.0 * s;
    }
    if view.profile == Profile::Private {
        let w = draw_private(ui, out, x, cy, end - x - 60.0 * s);
        if w > 0.0 {
            x += w + 6.0 * s;
        }
    }
    // The first is the last to go.
    let tools = [extras.bigger.map(Tool::Bigger), extras.star.map(Tool::Star), extras.shield.map(Tool::Shield)];
    for tool in tools.into_iter().flatten() {
        // A narrow pane has room for one: the way to make it wider.
        let room = if narrow && !matches!(tool, Tool::Bigger(_)) { 0.0 } else { end - 30.0 * s - x };
        if room < FIELD_KEEPS * s {
            break;
        }
        end -= 26.0 * s;
        let hit = draw_tool(ui, out, Rect::new(end, cy - 13.0 * s, 26.0 * s, 26.0 * s), tool, hover);
        answer_to(ui, index, hit.into_iter().collect());
        end -= 4.0 * s;
    }
    // What draws the page goes before any of the address does.
    if !narrow {
        let host = clean(view.url);
        let host = ui.width(parts(&host).host, Font::MonoBold, 12.5 * s) + 40.0 * s;
        let room = end - x - 6.0 * s - host.max(ENGINE_KEEPS * s);
        if let Some(r) = draw_engine(ui, out, (x, cy), room, view.engine, ui.hover == Hit::WebEngine(index)) {
            ui.hits.push((r, Hit::WebEngine(index)));
            x += r.w + 6.0 * s;
        }
    }
    let field = Rect::new(x, cy - 14.0 * s, (end - x).max(0.0), 28.0 * s);
    let hit = Hit::WebAddress(index);
    if let Some(edit) = view.editing
        && field.w >= 24.0 * s
    {
        if !keys {
            webextras::still_field(ui, out, &edit.view(), field, "");
            ui.hits.push((field, hit));
            return;
        }
        // The tabs' field draws in the layer itself: after what is there.
        ui.under.append(out);
        tab_field(ui, &edit.view(), field, 13.0 * s);
        if let Some(last) = ui.hits.last_mut() {
            last.1 = hit;
        }
        return;
    }
    framed(out, field, (8.0 * s).min(field.w / 2.0), WINDOW, if ui.hover == hit { DISABLED } else { BORDER }, hair);
    ui.hits.push((field, hit));
    // A page that failed is named by the address that failed.
    let failed = match view.shown {
        Shown::Failed { url, failure } => Some((url.as_str(), failure)),
        _ => None,
    };
    let url = clean(failed.map(|f| f.0).filter(|u| !u.is_empty()).unwrap_or(view.url));
    let p = parts(&url);
    let (g, c) = match failed {
        Some((_, Failure::Certificate(_))) => (Glyph::Git(Icon::Warning), DANGER),
        _ if is_local(p.host) => (Glyph::Server, if failed.is_some() { DANGER } else { MINT }),
        None if view.secure && !p.host.is_empty() => (Glyph::Git(Icon::Lock), TEXT_2),
        _ => (Glyph::Globe, TEXT_2),
    };
    let mut x = field.x + 9.0 * s;
    let mut end = field.x + field.w - 9.0 * s;
    if end - x >= 14.0 * s {
        glyph(out, g, x, cy - 7.0 * s, 14.0 * s, c);
    }
    x += 22.0 * s;
    if end <= x {
        return;
    }
    let (bold, quiet) = ((Font::MonoBold, 12.5 * s, TEXT), (Font::Mono, 12.5 * s, DIM));
    let host = ui.width(p.host, bold.0, bold.1);
    let edit = commands::keys(Action::WebPage);
    let kw = keycap_width(ui, edit);
    let key_x = field.x + field.w - 5.0 * s - kw;
    if !narrow && key_x - 8.0 * s - x >= host {
        keycap(ui, out, key_x, cy, edit, DIM);
        end = key_x - 8.0 * s;
    }
    if url.is_empty() {
        text_cut(ui, out, x, cy, "Type an address", (Font::Ui, 12.5 * s, DIM), end - x);
        return;
    }
    if !p.host.is_empty() {
        let shown = keep_end(ui, p.host, bold.0, bold.1, end - x);
        text(out, x, cy, shown, bold, Some(end - x));
        x += host;
    }
    // Without a host (`about:blank`) the path is all there is to say.
    let room = end - x;
    let path = head(p.path, LINE_CHARS);
    let whole = ui.width(&path, quiet.0, quiet.1) <= room;
    if !path.is_empty() && (p.host.is_empty() || (!narrow && (whole || room >= 24.0 * s))) {
        text_cut(ui, out, x, cy, &path, quiet, room);
    }
}

// The driver bar ------------------------------------------------------------

/// What an agent may in a page of Chrome, after its name.
const FREE: &str = " is driving, and does not ask you first";

pub(super) fn driver_bar(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, narrow: bool, index: usize, view: &View) {
    let (s, hair) = (ui.s, ui.hair);
    let mood = Mood::of(view);
    let (fill, border, quiet) = mood.bar();
    let ink = mood.ink();
    quad(out, r, 0.0, fill);
    quad(out, Rect::new(r.x, r.y + r.h - hair, r.w, hair), 0.0, border);
    let cy = r.y + (r.h - hair) / 2.0;
    let pad = (if narrow { 6.0 } else { 12.0 } * s).min(r.w / 2.0);
    let mut end = r.x + r.w - pad;
    let button = match view.driver {
        Driver::Agent(_) => Some(TAKE_OVER),
        Driver::Paused(_) => Some(HAND_BACK),
        // An agent opened the page and none is there to hand it to.
        Driver::Person => None,
    };
    if let Some(mut b) = button {
        if narrow {
            b.label = "";
        }
        let w = b.width(ui).min((r.w - 2.0 * pad).max(0.0));
        end -= w;
        b.draw(ui, out, Rect::new(end, cy - BUTTON_H * s / 2.0, w, BUTTON_H * s), index, true);
        end -= if narrow { 8.0 } else { 12.0 } * s;
    }
    let name = clean(agent(view));
    let (word, mono) = ((Font::UiMedium, 14.0 * s, ink), (Font::MonoBold, 14.0 * 0.94 * s, ink));
    let you = *view.driver == Driver::Person || mood == Mood::You;
    if narrow {
        let mut x = r.x + 10.0 * s;
        // The name matters more than the picture.
        if end - x >= 60.0 * s {
            glyph(out, mood.glyph(), x, cy - 8.0 * s, 16.0 * s, ink);
            x += 24.0 * s;
        }
        let who = if you { ("You".to_string(), word) } else { (name, mono) };
        draw_runs(ui, out, x, cy, &vec![who], end - x);
        return;
    }
    let tile = Rect::new(r.x + 12.0 * s, cy - 16.0 * s, 32.0 * s, 32.0 * s);
    framed(out, tile, 9.0 * s, WINDOW, border, hair);
    glyph(out, mood.glyph(), tile.x + 7.5 * s, cy - 8.5 * s, 17.0 * s, ink);
    let x = tile.x + tile.w + 12.0 * s;
    let title: Runs = match mood {
        _ if you => vec![("You are driving".into(), word)],
        // No agent waits for that.
        Mood::Waiting if view.prompt.is_some_and(|p| matches!(p.ask, Ask::Permission { .. } | Ask::Download { by_page: true, .. })) => vec![("The page is asking you".into(), word)],
        Mood::Waiting => vec![(name.clone(), mono), (" is waiting for you".into(), word)],
        _ if view.engine == Engine::Chrome => vec![(name.clone(), mono), (FREE.into(), word)],
        _ => vec![(name.clone(), mono), (" is driving".into(), word)],
    };
    let size = 12.5 * s;
    let room = (end - x).max(0.0);
    let steps: Vec<Runs> = match view.driver {
        Driver::Paused(_) => {
            let mut line: Runs = vec![(name, (Font::MonoBold, size * 0.94, quiet)), (" is paused.".into(), (Font::Ui, size, quiet))];
            if !view.now.is_empty() {
                line.extend(with_refs(&format!(" It will be told: {}", view.now), size, TEXT));
            }
            vec![line]
        }
        Driver::Person => vec![with_refs("An agent opened this page", size, TEXT)],
        Driver::Agent(_) => [("Last ", view.last), (if mood == Mood::Waiting { "Next " } else { "Now " }, view.now)]
            .into_iter()
            .filter(|(_, step)| !step.is_empty())
            .map(|(when, step)| {
                let mut line: Runs = vec![(when.into(), (Font::Ui, size, quiet))];
                line.extend(with_refs(step, size, TEXT));
                line
            })
            .collect(),
    };
    draw_runs(ui, out, x, if steps.is_empty() { cy } else { cy - 9.5 * s }, &title, room);
    let gap = 14.0 * s;
    // When both do not fit, what happens now is the one to say: the log has
    // the last step too.
    let both: f32 = steps.iter().map(|l| runs_width(ui, l)).sum::<f32>() + gap;
    let skip = usize::from(steps.len() > 1 && both > room);
    let mut at = x;
    for line in &steps[skip..] {
        at += draw_runs(ui, out, at, cy + 10.0 * s, line, room) + gap;
    }
}

// The page's band when there is no page -------------------------------------

/// What an error page says: its glyph and colour, title, text and button.
struct Trouble {
    glyph: (Glyph, Rgba),
    title: String,
    text: Vec<String>,
    button: Button,
}

fn trouble(ui: &mut Ui, url: &str, failure: &Failure, max: f32) -> Trouble {
    let url = clean(url);
    let p = parts(&url);
    let whole = head(&url, LINE_CHARS);
    let host = keep_end(ui, if p.host.is_empty() { &whole } else { p.host }, Font::UiMedium, 16.0 * ui.s, max);
    let (glyph, title, text, button) = match failure {
        Failure::Refused if is_local(p.host) => {
            let port = port(p.host).1.unwrap_or(if p.before.starts_with("https") { "443" } else { "80" });
            ((Glyph::Server, DANGER), format!("Nothing on port {port}"), Vec::new(), TRY_AGAIN)
        }
        Failure::Refused => ((Glyph::Server, DANGER), format!("{host} refused the connection"), Vec::new(), TRY_AGAIN),
        Failure::Certificate(why) => {
            let text = vec![clean(why).trim().to_string(), "NyX does not open sites it can’t check.".into()];
            ((Glyph::Git(Icon::Warning), DANGER), "This site can’t prove who it is".into(), text, GO_BACK)
        }
        Failure::HostNotFound => {
            let text = vec!["Check the spelling of the address.".into()];
            ((Glyph::Git(Icon::Search), AMBER), format!("Can’t find {host}"), text, EDIT_ADDRESS)
        }
        Failure::Offline => ((Glyph::Git(Icon::Offline), AMBER), "You’re offline".into(), vec!["Pages on this Mac still open.".into()], TRY_AGAIN),
        Failure::Other(why) => {
            ((Glyph::Git(Icon::Warning), AMBER), "This page didn’t load".into(), vec![clean(why).trim().to_string()], TRY_AGAIN)
        }
    };
    Trouble { glyph, title, text, button }
}

pub(super) fn error_page(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, narrow: bool, index: usize, url: &str, failure: &Failure) {
    let s = ui.s;
    quad(out, r, 0.0, SURFACE_1);
    let pad = if narrow { 14.0 } else { 28.0 } * s;
    let (x, max) = (r.x + pad, r.w - 2.0 * pad);
    let bh = 28.0 * s;
    if max <= 0.0 || bh > r.h {
        return;
    }
    let t = trouble(ui, url, failure, max);
    let title = wrap(ui, &vec![(t.title, (Font::UiMedium, 16.0 * s, TEXT))], max, 4, false).0;
    let mut body = Vec::new();
    for says in t.text {
        body.extend(wrap(ui, &vec![(says, (Font::Ui, 13.5 * s, TEXT_2))], max, 4, false).0);
    }
    // A short band loses the picture, then the text, then the title.
    let mut h = bh;
    let title_h = title.len() as f32 * 20.0 * s + 14.0 * s;
    let body_h = if body.is_empty() { 0.0 } else { 8.0 * s + body.len() as f32 * 20.0 * s };
    let mut fits = |part: f32| {
        let fits = h + part <= r.h;
        if fits {
            h += part;
        }
        fits
    };
    let titled = fits(title_h);
    let told = titled && fits(body_h);
    let pictured = told && fits(30.0 * s);
    let mut y = r.y + (r.h - h) / 2.0;
    if pictured {
        if max >= 22.0 * s {
            glyph(out, t.glyph.0, x, y, 22.0 * s, t.glyph.1);
        }
        y += 30.0 * s;
    }
    if titled {
        for line in &title {
            draw_runs(ui, out, x, y + 10.0 * s, line, max);
            y += 20.0 * s;
        }
        if told && !body.is_empty() {
            y += 8.0 * s;
            for line in &body {
                draw_runs(ui, out, x, y + 10.0 * s, line, max);
                y += 20.0 * s;
            }
        }
        y += 14.0 * s;
    }
    let w = t.button.width(ui).min(max);
    t.button.draw(ui, out, Rect::new(x, y, w, bh), index, true);
}

// The log and the status line -----------------------------------------------

/// A step's word, glyph and colour.
fn verb(v: Verb) -> (&'static str, Glyph, Rgba) {
    match v {
        Verb::Open => ("Open", Glyph::Globe, PURPLE),
        Verb::Click => ("Click", Glyph::Pointer, PURPLE),
        Verb::Hover => ("Hover", Glyph::Pointer, PURPLE),
        Verb::Drag => ("Drag", Glyph::Pointer, PURPLE),
        Verb::Type => ("Type", Glyph::Letter, PURPLE),
        Verb::Press => ("Press", Glyph::Letter, PURPLE),
        Verb::Read => ("Read", Glyph::Lines, PURPLE),
        Verb::Scroll => ("Scroll", Glyph::Lines, PURPLE),
        Verb::Wait => ("Wait", Glyph::Lines, PURPLE),
        Verb::Ask => ("Ask", Glyph::Ask, ORANGE),
        Verb::You => ("You", Glyph::Person, MINT),
        Verb::Back => ("Back", Glyph::Back, PURPLE),
        Verb::Forward => ("Forward", Glyph::Forward, PURPLE),
        Verb::Reload => ("Reload", Glyph::Reload, PURPLE),
        Verb::Shot => ("Shot", Glyph::Picture, PURPLE),
        Verb::Point => ("Point", Glyph::Pointer, PURPLE),
    }
}

/// The last steps: three lines, or one without its time and note when that
/// is all the band has room for.
pub(super) fn log_strip(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, log: &[LogLine]) {
    let (s, hair) = (ui.s, ui.hair);
    quad(out, Rect::new(r.x, r.y, r.w, hair), 0.0, BORDER);
    if r.h < LOG_H * s - 1.0 {
        let Some(line) = log.last() else { return };
        let (_, g, c) = verb(line.verb);
        let cy = r.y + (r.h + hair) / 2.0;
        if r.w >= 33.0 * s {
            glyph(out, g, r.x + 10.0 * s, cy - 6.5 * s, 13.0 * s, c);
        }
        draw_runs(ui, out, r.x + 30.0 * s, cy, &with_refs(&line.text, 12.0 * s, TEXT_2), r.w - 40.0 * s);
        return;
    }
    let shown = &log[log.len().saturating_sub(LOG_ROWS)..];
    let mut cy = r.y + hair + (5.0 + LOG_ROW / 2.0) * s;
    for (k, line) in shown.iter().enumerate() {
        let (word, g, c) = verb(line.verb);
        let mut x = r.x + 12.0 * s;
        let mut end = r.x + r.w - 12.0 * s;
        text(out, x, cy, format!("{:02}:{:02}", line.at.0, line.at.1), (Font::Mono, 11.5 * s, DIM), Some(42.0 * s));
        x += 47.0 * s;
        glyph(out, g, x, cy - 6.5 * s, 13.0 * s, c);
        x += 22.0 * s;
        text(out, x, cy, word, (Font::UiMedium, 12.5 * s, c), Some(66.0 * s));
        x += 71.0 * s;
        let note = clean(&line.note);
        let nw = ui.width(&note, Font::Ui, 12.0 * s);
        if !note.is_empty() && end - nw - 9.0 * s - x >= 60.0 * s {
            text(out, end - nw, cy, note, (Font::Ui, 12.0 * s, DIM), None);
            end -= nw + 9.0 * s;
        }
        let color = if k + 1 == shown.len() { TEXT } else { TEXT_2 };
        draw_runs(ui, out, x, cy, &with_refs(&line.text, 12.5 * s, color), end - x);
        cy += LOG_ROW * s;
    }
}

pub(super) fn status_line(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, view: &View, says: &str) {
    let (s, hair) = (ui.s, ui.hair);
    quad(out, Rect::new(r.x, r.y, r.w, hair), 0.0, BORDER);
    if view.loading {
        let t = if view.progress.is_finite() { view.progress.clamp(0.0, 1.0) as f32 } else { 0.0 };
        quad(out, Rect::new(r.x, r.y, r.w * t, 2.0 * s), 0.0, BLUE);
    }
    let cy = r.y + (r.h + hair) / 2.0;
    let mood = Mood::of(view);
    let c = mood.ink();
    let (word, mono) = ((Font::UiMedium, 12.0 * s, c), (Font::MonoBold, 12.0 * 0.94 * s, c));
    let who: Runs = match (mood, view.driver) {
        (Mood::Waiting, _) => vec![("Needs you".into(), word)],
        (_, Driver::Paused(name)) => vec![("You · ".into(), word), (clean(name), mono), (" paused".into(), word)],
        (_, Driver::Agent(name)) => vec![(clean(name), mono)],
        (_, Driver::Person) => vec![("You".into(), word)],
    };
    let side = (12.0 * s).min(r.w / 2.0);
    let (left, right) = (r.x + side, r.x + r.w - side);
    let room = right - left;
    let glyph_w = if room >= 50.0 * s { 18.0 * s } else { 0.0 };
    let w = runs_width(ui, &who).min(room - glyph_w);
    let x = right - w;
    if glyph_w > 0.0 {
        glyph(out, mood.glyph(), x - glyph_w, cy - 6.5 * s, 13.0 * s, c);
    }
    draw_runs(ui, out, x, cy, &who, w);
    let status = head(&clean(says), LINE_CHARS);
    let max = x - glyph_w - 10.0 * s - left;
    if !status.is_empty() && max >= 16.0 * s {
        text_cut(ui, out, left, cy, &status, (Font::Mono, 11.5 * s, DIM), max);
    }
}
