use super::dialogs::wronged;
use super::mouse::End;
use super::*;

impl Page {
    /// What an agent has to know of the page's engine.
    pub(super) fn engine_note(&self) -> String {
        let how = if self.free() { ": you act there without the person being asked, so ask them yourself before what cannot be undone" } else { "" };
        format!("\nnote  this page is in {}{how}", self.engine.name())
    }

    /// The page's title in quotes, or its address when it has none.
    pub(super) fn name(&self) -> String {
        let title = tidy(&self.state.title);
        if title.is_empty() { short(&self.state.url).to_string() } else { quoted(&title) }
    }

    /// The elements are numbered: the result of an `open` or a `read`.
    pub(super) fn numbered(&mut self, s: Snapshot, now: Instant, out: &mut Vec<Effect>) {
        let Some(job) = &mut self.job else { return };
        // It went on to the next page before it answered.
        if matches!(job.act, Act::Open { .. }) && self.state.leaving {
            return self.stage(Stage::Load { quiet: None }, now);
        }
        if matches!(job.act, Act::Open { .. }) && !s.pdf && s.elements.is_empty() && s.text.trim().is_empty() {
            // Its script may still make it, or go on to the page itself. The
            // time for that begins once all it loads is there.
            job.rest.blank = true;
            let loading = self.state.loading;
            let until = if loading { job.by } else { (*job.empty.get_or_insert(now + EMPTY)).min(job.by) };
            if loading && now + QUIET > until {
                return self.stage(Stage::Load { quiet: None }, now);
            }
            if now + QUIET <= until {
                job.stage = Stage::Load { quiet: Some(now + QUIET) };
                job.until = job.until.max(now + QUIET);
                return;
            }
            let since = job.rest.landed.unwrap_or(now);
            let mut why = vec!["the page shows no text yet".to_string()];
            let own = job.rest.own(&self.state.fetching.loads);
            if !own.open.is_empty() {
                why.push(open_loads(&own.open, &format!("{} started", job.act.noun())));
            }
            job.rest.note = Some(not_settled(now.saturating_duration_since(since), &why));
        } else if std::mem::take(&mut job.rest.blank) {
            // It shows something at last, and may be at the start of it.
            job.rest.shows = Some(now);
            return self.settles(now);
        }
        // What is another thing than was told, and is not given now, is still what
        // it was to the agent.
        let retold = s.retold.clone();
        let show = match &job.act {
            Act::Read(_) => Some(Show::All),
            Act::Show(show) => Some(show.clone()),
            _ => None,
        };
        if let Some(show) = show {
            let (text, changes) = self.shows(show, s);
            self.not_given(&retold, &text, changes, out);
            return self.finish(text, out);
        }
        if let Act::Part(n) = job.act {
            let text = self.part(n, s);
            self.not_given(&retold, &text, false, out);
            return self.finish(text, out);
        }
        let title = tidy(&s.title);
        let title = if title.is_empty() { short(&s.url).to_string() } else { quoted(&title) };
        let what = if s.forms > 0 { count(s.forms as usize, "form") } else { count(references(&s), "reference") };
        let pdf = if s.pdf { PDF } else { "" };
        self.finish(format!("ok  {title}, {what}{}{pdf}", listing(&s)), out);
    }

    /// Has the page forget what became of the `retold` that are not in `text`.
    /// `changes`: that is only what changed.
    fn not_given(&mut self, retold: &[(u32, String)], text: &str, changes: bool, out: &mut Vec<Effect>) {
        let given = given_in(text, changes);
        // With what changed all is told that is new, wherever it stands. What
        // was never given may be what tells an element now.
        let lacks = |key: &str| !changes || self.known.as_ref().is_some_and(|known| known.lacks(key));
        let left: Vec<u32> = retold.iter().filter(|(id, key)| !given.contains(id) && lacks(key)).map(|r| r.0).collect();
        if !left.is_empty() {
            self.eval(pagescript::untold(&left), out);
        }
    }

    /// The result of reading the page `s`, of which `show` is given, and whether
    /// that is only what changed: all of the page can come in place of it.
    fn shows(&mut self, show: Show, mut s: Snapshot) -> (String, bool) {
        let n = if s.new.is_empty() { references(&s) } else { s.new.len() };
        let line = self.job.as_ref().and_then(|job| job.line);
        let page = std::mem::take(&mut s.text);
        // Said when it is not what was asked for.
        let (mut main, mut why, mut gives) = (None, String::new(), Gives::Start);
        match show {
            Show::All => {}
            Show::Find(want) => return (self.finds(&want, &page, s.over), false),
            Show::Main => {
                main = s.main.as_deref().and_then(|ends| Pieces::new(&page, ends));
                if main.is_none() {
                    why = "\nnote  this page does not tell what its main content is, so nothing was left out".into();
                }
            }
            Show::Changes(n) => {
                let other = self.known.as_ref().and_then(|_| self.texts.other(n, "text"));
                let changes = self.known.as_ref().filter(|_| other.is_none()).map(|known| known.since(&page));
                match (changes, other) {
                    (_, Some(other)) => {
                        why = format!("\nnote  {other}, so this is the page and not only what changed");
                        gives = Gives::Anew;
                    }
                    (None, None) => why = "\nnote  no text of this page was given before, so this is the page and not only what changed".into(),
                    (Some(Changes::Most), None) => why = "\nnote  so much of it changed that this is the page and not only what changed".into(),
                    (Some(changes), None) => return (self.tells(changes, &page, s.over), true),
                }
            }
        }
        if let Some(line) = line {
            self.rewrite(line, format!("{}, {}", if main.is_some() { "the main content" } else { "the page" }, count(n, "reference")));
        }
        let pieces = main.clone().unwrap_or_else(|| Pieces::whole(&page));
        let text = pieces.of(&page);
        if main.is_some() {
            let (of, all) = (text.chars().count(), page.chars().count());
            why = if of == all {
                "\nnote  nothing was left out: all of the page is its main content".into()
            } else {
                format!("\nnote  {} of {all} characters left out, such as menus, side columns and footers; nyx web read gives all of it", all.saturating_sub(of))
            };
        }
        if s.pdf {
            why.push_str(PDF);
        }
        if let Some(lacks) = s.wordless.filter(|_| !s.pdf) {
            why.push_str(&wordless_note(lacks));
        }
        let reading = Reading::new(text, main.is_some());
        self.knows(&page, &whole_lines(&page, &pieces.within(reading.range(1, reading.length()))), gives);
        let text = format!("ok  {}{}\n{}{why}{}", contents(&s), self.text_number(), own(reading.part(1)), part_note(1, reading.parts(), s.over));
        self.reading = Some(reading);
        (text, false)
    }

    /// The result of looking for `want` in `page`. The parts of an earlier
    /// reading stay as they were.
    fn finds(&mut self, want: &str, page: &str, over: bool) -> String {
        let want_of = awaited(want);
        let Some(found) = webfind::find(page, want) else {
            let all = if over { ", as far as NyX reads it" } else { "" };
            return format!("ok  no match for {want_of}\nnote  {want_of} is not on the page as it is now{all}; nyx web read gives its text");
        };
        let mut given = vec![Given::Nothing; webreading::lines(page).len()];
        for (n, cut) in found.given {
            given[n] = cut.map_or(Given::All, Given::Cut);
        }
        self.knows(page, &given, Gives::Part);
        let few = if found.shown < found.matches {
            format!("\nnote  {} of {} matches are here; look for a longer text to see the others", found.shown, found.matches)
        } else {
            String::new()
        };
        let matches = if found.matches == 1 { "1 match".into() } else { format!("{} matches", found.matches) };
        format!("ok  {matches} for {want_of}{}\n{}{few}", self.text_number(), found.text)
    }

    /// The result of asking what changed, when that is little: `page` is as it
    /// is now.
    fn tells(&mut self, changes: Changes, page: &str, over: bool) -> String {
        let whole = self.known.as_ref().is_some_and(Known::whole);
        let since = self.texts.held;
        if let Some(&ticket) = self.job.as_ref().and_then(|job| job.tickets.first()) {
            self.before = Some((ticket, self.known.clone(), since));
            if let Some(known) = &mut self.known {
                known.told(page);
            }
            if matches!(changes, Changes::Some(..)) {
                self.texts.go_on();
            }
        }
        let text = match changes {
            Changes::Some(n, text) => format!("ok  {} since text {since}, now text {}\n{text}", count(n, "change"), self.texts.held),
            _ => format!("ok  no changes since text {since}\nnote  the text of the page is as it was given before"),
        };
        let rest = if whole { "" } else { "\nnote  some of the page was never given: only what changed there is told; nyx web read gives it" };
        let over = if over { "\nnote  the page goes on after what NyX reads" } else { "" };
        format!("{text}{rest}{over}")
    }

    /// The result of reading on in the page `s` with part `n`.
    fn part(&mut self, n: usize, mut s: Snapshot) -> String {
        let page = std::mem::take(&mut s.text);
        let main = self.reading.as_ref().is_some_and(|r| r.main);
        let pieces = if main { s.main.as_deref().and_then(|ends| Pieces::new(&page, ends)) } else { Some(Pieces::whole(&page)) };
        let text = pieces.as_ref().map(|p| p.of(&page)).unwrap_or_default();
        let length = text.len();
        let since = self.reading.as_mut().map_or(Since::Changed, |r| r.goes_on(n, text));
        let (Some(reading), Some(pieces)) = (self.reading.take().filter(|_| since != Since::Changed), pieces) else {
            let again = if main { "nyx web read --main" } else { "nyx web read" };
            return format!("stale-ref  the page changed since it was read, so what follows is no longer part {n}; read it from the start with {again}");
        };
        let (parts, marks) = (reading.parts(), reading.marks(n));
        self.knows(&page, &whole_lines(&page, &pieces.within(reading.range(n, length))), Gives::Part);
        let changed = if since == Since::Before { "\nnote  the page changed before this part since that was read; this part is as it was" } else { "" };
        let text = format!("ok  part {n} of {parts}{}\n{}{changed}{}", self.text_number(), own(reading.part(n)), part_note(n, parts, s.over));
        self.reading = Some(reading);
        if let Some(line) = self.job.as_ref().and_then(|job| job.line) {
            self.rewrite(line, format!("part {n} of the page, {}", count(marks, "reference")));
        }
        text
    }

    /// The elements could not be numbered. A page that went on to another
    /// meanwhile is asked again once that one is there.
    pub(super) fn unnumbered(&mut self, e: &str, now: Instant, out: &mut Vec<Effect>) {
        let again = self.state.loading && self.job.as_ref().is_some_and(|job| matches!(job.act, Act::Open { .. }));
        if again {
            self.stage(Stage::Load { quiet: None }, now);
        } else {
            self.finish(no_answer(e), out);
        }
    }

    pub(super) fn stale(&mut self, out: &mut Vec<Effect>) {
        let what = match self.job.as_ref().map(|job| &job.act) {
            Some(Act::Click { id, .. } | Act::Type { id, .. } | Act::Press { id: Some(id), .. } | Act::Hover(End { id: Some(id), .. })) => format!("e{id} has left the page"),
            Some(Act::Scroll { id: Some(id), .. }) => format!("e{id} has left the page"),
            Some(Act::Recognise(Some(id)) | Act::Shot(_, Order { of: Of::Element(id), .. })) => format!("e{id} has left the page"),
            Some(Act::Read(ids) | Act::Point(Point::At(ids, _))) if ids.len() == 1 => format!("e{} has left the page", ids[0]),
            _ => "one of those has left the page".into(),
        };
        self.finish(format!("stale-ref  {what}; read it again"), out);
    }

    /// Ends the step under way with its result.
    pub(super) fn finish(&mut self, mut text: String, out: &mut Vec<Effect>) {
        let Some(mut job) = self.job.take() else { return };
        let word = text.split_whitespace().next().unwrap_or_default().to_string();
        let mut word = word.as_str();
        if word == "ok" && matches!(job.act, Act::Click { .. } | Act::Press { .. } | Act::Hover(_) | Act::Drag { .. }) && !job.arrived && !job.late {
            self.late = Some(Late { form: job.sends.take(), until: None });
        }
        // Also one that did what it does though its page took too long.
        let cut = text.contains("\nnote  the step itself was done");
        if job.wrong.is_none() && (word == "ok" || cut || (word == "loading" && job.begun())) {
            self.recorded(job.record.take(), cut || (word != "ok" && job.expects.is_some()));
        }
        self.early |= word == "ok" && (job.came || job.stage == Stage::Watch) && self.state.loading;
        // One it has no room for is told with the next.
        self.untold = job.aside.take().or(self.untold.take()).filter(|_| !self.theirs);
        // Of this step, not of the reading after it.
        if word == "ok"
            && let Some(note) = job.rest.note.as_ref().filter(|_| job.noted.is_none())
        {
            text.push_str(&format!("\nnote  {note}"));
        }
        if let Some(noted) = job.noted.take().filter(|_| word == "ok" || cut) {
            text.push_str(&format!("\nnote  {}", tidy(&noted)));
        }
        if word == "ok" && matches!(job.act, Act::Open { link: None, .. }) {
            text.push_str(&self.engine_note());
        }
        match (&job.gave, job.act.files()) {
            // Most say so in their first line.
            (Some(gave), _) if !text.lines().next().is_some_and(|head| head.contains(gave.as_str())) => text.push_str(&format!("\nnote  {gave}")),
            (None, Some(files)) if matches!(word, "ok" | "timed-out") => {
                let were = if files.paths.len() == 1 { "was" } else { "were" };
                text.push_str(&format!("\nnote  the page asked for no file, so {} {were} not given", file_names(&files.paths)));
            }
            _ => {}
        }
        if job.act.acts() && job.rest.landed.is_some() {
            let rest = std::mem::take(&mut job.rest);
            self.after = Some(After { changing: rest.changing, noun: job.act.noun(), rest });
        }
        if let Some(told) = job.told.take() {
            text = with_page(&told, &text);
        }
        if let Some(wrong) = &job.wrong {
            text = wronged(wrong, &text);
            word = "error";
        }
        // The page is read next, before anything else in line, and told with
        // this result. The step is over for all but the reply.
        let reads = self.reads.iter().find(|(t, _)| job.tickets.contains(t)).cloned().filter(|_| word == "ok");
        self.reads.retain(|(t, _)| !job.tickets.contains(t));
        if let (Some((ticket, show)), Driver::Agent(name)) = (reads, &self.driver) {
            self.queue.push_front((ticket, name.clone(), Act::Show(show), (job.patience, job.by, None, None)));
            self.result = Some(text.clone());
            job.tickets.retain(|t| *t != ticket);
        } else {
            self.tell(&mut text);
        }
        if let Some(line) = job.line {
            self.note(line, word);
        }
        self.last = job.act.did(word == "ok");
        self.now.clear();
        if let Some(id) = job.prompt {
            self.outcome(id, &text);
        }
        reply(out, &job.tickets, &text);
        out.push(Effect::Redraw);
    }

    /// Adds what the page was refused to a reply `text` that is good.
    pub(super) fn tell(&mut self, text: &mut String) {
        if text.split_whitespace().next() == Some("ok")
            && let Some(why) = self.untold.take()
        {
            text.push_str(&format!("\nnote  {why}"));
        }
        // What was kept from the person's own page is not the agent's to hear.
        if text.split_whitespace().next() != Some("paused") {
            for text_of in std::mem::take(&mut self.news) {
                text.push_str(&format!("\nnote  {text_of}"));
            }
            self.tell_asked(text);
        }
    }

    /// What of the last step that acted is still not done in the page, as its
    /// own reply would say it.
    pub(super) fn not_done(&self, now: Instant) -> Option<String> {
        let after = self.after.as_ref().filter(|_| !self.theirs && self.dialog.is_none())?;
        let own = after.rest.own(&self.state.fetching.loads);
        let mut why = Vec::new();
        if !own.open.is_empty() {
            why.push(open_loads(&own.open, &format!("{} started", after.noun)));
        }
        if after.changing {
            why.push("the page was still changing when that was answered".into());
        }
        let landed = after.rest.landed.filter(|_| !why.is_empty())?;
        Some(not_settled(now.saturating_duration_since(landed), &why))
    }

    /// The answer to `status`.
    pub(super) fn where_it_is(&self) -> String {
        if let Some(text) = self.needs_person() {
            return text;
        }
        let driver = match &self.driver {
            Driver::Paused(_) => return THEIRS.into(),
            Driver::Person => "the person drives".to_string(),
            Driver::Agent(name) => format!("{name} drives"),
        };
        if let Some(says) = self.waits_in_dialog() {
            return format!("ok  {says}, {driver}");
        }
        let opens = self.state.loading && host(&self.state.url).is_some_and(|to| self.allowed(&to));
        if self.theirs && !opens && !self.own_failure() {
            return format!("ok  no page is open, {driver}");
        }
        match &self.shown {
            Shown::Failed { url, failure } => failure_reply(url, failure),
            Shown::Blank => format!("ok  no page is open, {driver}"),
            Shown::Page if self.state.url.is_empty() => format!("ok  no page is open, {driver}"),
            Shown::Page if self.state.loading => format!("loading  {}, {driver}", tidy(&self.state.url)),
            Shown::Page => format!("ok  {}, {}, {driver}", self.name(), tidy(&self.state.url)),
        }
    }

    /// Keeps what became of prompt `id`, for a `wait` that comes late.
    pub(super) fn outcome(&mut self, id: u32, text: &str) {
        self.outcomes.retain(|o| o.0 != id);
        self.outcomes.push_back((id, text.to_string()));
        if self.outcomes.len() > OUTCOMES {
            self.outcomes.pop_front();
        }
    }

    /// Adds a line to the log: its number.
    pub(super) fn write(&mut self, verb: Verb, text: String, note: &str) -> u64 {
        if self.log.len() >= LOG {
            self.log.remove(0);
            self.dropped += 1;
        }
        self.log.push(LogLine { at: (self.shared.clock)(), verb, text, note: note.to_string() });
        self.dropped + self.log.len() as u64 - 1
    }

    pub(super) fn line(&mut self, line: u64) -> Option<&mut LogLine> {
        self.log.get_mut(usize::try_from(line.checked_sub(self.dropped)?).ok()?)
    }

    pub(super) fn note(&mut self, line: u64, note: &str) {
        if let Some(l) = self.line(line) {
            l.note = note.to_string();
        }
    }

    pub(super) fn rewrite(&mut self, line: u64, text: String) {
        if let Some(l) = self.line(line) {
            l.text = text;
        }
    }
}
