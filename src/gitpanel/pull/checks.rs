use super::*;

/// gh's log lines ("job\tstep\t2024-05-02T10:11:12.1234567Z text") as
/// their text: no job, step or time, no escape sequences or control
/// characters, tabs as spaces. The last `LOG_LINES`, and how many came
/// before them.
pub(crate) fn clean_log(raw: &str) -> (Vec<String>, usize) {
    let mut out = Vec::new();
    for line in raw.lines() {
        let mut rest = line;
        let mut parts = line.splitn(3, '\t');
        if let (Some(_), Some(_), Some(text)) = (parts.next(), parts.next(), parts.next()) {
            rest = text;
        }
        // The runner's timestamp, when there is one.
        if let Some((stamp, text)) = rest.split_once(' ')
            && stamp.len() >= 20
            && stamp.as_bytes().get(4) == Some(&b'-')
            && stamp.ends_with('Z')
        {
            rest = text;
        }
        let mut text = String::with_capacity(rest.len());
        let mut chars = rest.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                // CSI (ESC [ ... final byte) and OSC (ESC ] ... BEL or ST).
                '\u{1b}' => match chars.next() {
                    Some('[') => {
                        for c in chars.by_ref() {
                            if ('@'..='~').contains(&c) {
                                break;
                            }
                        }
                    }
                    Some(']') => {
                        while let Some(c) = chars.next() {
                            if c == '\u{7}' || (c == '\u{1b}' && chars.next_if_eq(&'\\').is_some()) {
                                break;
                            }
                        }
                    }
                    _ => {}
                },
                '\t' => text.push_str("    "),
                c if c.is_control() || ('\u{80}'..='\u{9f}').contains(&c) => {}
                // Bidirectional overrides would reorder what follows.
                '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => {}
                c => text.push(c),
            }
        }
        out.push(text.trim_end().to_string());
    }
    let earlier = out.len().saturating_sub(LOG_LINES);
    (out.split_off(earlier), earlier)
}

/// "1m 48s", "3m 12s", "40s".
fn duration(secs: i64) -> String {
    match secs {
        ..60 => format!("{}s", secs.max(0)),
        60..3_600 => format!("{}m {}s", secs / 60, secs % 60),
        _ => format!("{}h {}m", secs / 3_600, secs % 3_600 / 60),
    }
}

fn check_icon(state: CheckState) -> (Icon, Tone) {
    match state {
        CheckState::Passed => (Icon::Check, Tone::Mint),
        CheckState::Failed => (Icon::Cross, Tone::Danger),
        CheckState::Pending => (Icon::Clock, Tone::Amber),
        CheckState::Skipped => (Icon::Check, Tone::Dim),
        // Grey, as GitHub shows a cancelled run: not a failure.
        CheckState::Cancelled => (Icon::Cross, Tone::Dim),
    }
}

/// "after 1m 48s · error…", "in 3m 12s · 214 tests".
fn check_note(c: &Check) -> String {
    let time = c.duration.map(|d| match c.state {
        CheckState::Failed => format!("after {}", duration(d)),
        _ => format!("in {}", duration(d)),
    });
    [time, c.summary.clone().map(|s| s.lines().next().unwrap_or_default().to_string())].into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

impl Pull {
    /// The checks' card. On the Checks tab (`all`) every check, grouped
    /// failing, pending, passed, skipped; on the Conversation the failing,
    /// pending and required ones (the required failing first), then "Show
    /// all N checks". Log and Re-run show on the selected check only; that
    /// re-running takes write access is said once, in the card's head.
    pub(super) fn checks_card(&self, d: &PullRequestDetail, st: &mut Stack, stops: &mut Vec<(Stop, usize)>, all: bool) {
        let rank = |c: &Check| match c.state {
            CheckState::Failed => 0,
            CheckState::Pending => 1,
            CheckState::Passed => 2,
            CheckState::Cancelled => 3,
            CheckState::Skipped => 4,
        };
        let mut shown: Vec<&Check> = d.checks.iter().collect();
        // Required ones first within each group; the order GitHub gave
        // otherwise (the sort is stable).
        shown.sort_by_key(|c| (rank(c), !c.required));
        // A few checks are listed, whatever they say: "2 passed" with
        // nothing under it would hide them behind "Show all".
        let every = all || self.all_checks || d.checks.len() <= FEW_CHECKS;
        if !every {
            shown.retain(|c| matches!(c.state, CheckState::Failed | CheckState::Pending) || c.required);
        }
        let writable = d.viewer_can_push;
        let any_run = d.checks.iter().any(|c| c.state == CheckState::Failed && c.run.is_some());
        let mut note = d.checks_line();
        if any_run && !writable {
            note.push_str(" · re-running takes write access");
        }
        st.space(8.0, Some(CardPart::Top), Rail::None);
        st.push(PullRow { height: 28.0, card: Some(CardPart::Middle), kind: PullKind::Heading { title: "Checks".into(), note }, ..PullRow::default() });
        // On the Checks tab, by workflow (or app) when there are several:
        // a head row each, with how many passed, failed and run; the groups
        // with a failing check first, open; those that passed folded.
        let mut groups: Vec<(String, Vec<&Check>)> = Vec::new();
        for c in &shown {
            let g = group_of(c);
            match groups.iter_mut().find(|(n, _)| *n == g) {
                Some((_, v)) => v.push(c),
                None => groups.push((g, vec![c])),
            }
        }
        let grouped = all && groups.len() > 1;
        if grouped {
            groups.sort_by_key(|(_, v)| v.iter().map(|c| rank(c)).min().unwrap_or(9));
        } else {
            groups = vec![(String::new(), shown)];
        }
        for (g, shown) in groups {
            if grouped {
                let count = |s: CheckState| shown.iter().filter(|c| c.state == s).count();
                let open = self.group_open(d, &g);
                let counts: Vec<String> = [(CheckState::Passed, "✓"), (CheckState::Failed, "✗"), (CheckState::Pending, "●")].iter().filter(|&&(s, _)| count(s) > 0).map(|&(s, m)| format!("{m} {}", count(s))).collect();
                stops.push((Stop::CheckGroup(g.clone()), st.rows.len()));
                let title = format!("{} {g}", if open { "▾" } else { "▸" });
                st.push(PullRow { height: 30.0, card: Some(CardPart::Middle), hit: item_hit(stops.len() - 1), kind: PullKind::Heading { title, note: counts.join("  ") }, ..PullRow::default() });
                if !open {
                    continue;
                }
            }
            for c in shown {
                let (icon, tone) = check_icon(c.state);
                stops.push((Stop::Check { name: c.name.clone(), url: c.url.clone() }, st.rows.len()));
                let k = stops.len() - 1;
                let hit = item_hit(k);
                // As GitHub names it: "CI / Build NyX.app".
                let name = match &c.workflow {
                    Some(w) if !w.is_empty() && *w != c.name => format!("{w} / {}", c.name),
                    _ => c.name.clone(),
                };
                // A failed Actions job: its log, and its run again, inline.
                let mut controls = Vec::new();
                let mut shown_log = false;
                if let Some(run) = c.run.filter(|_| c.state == CheckState::Failed) {
                    let working = self.rerunning.contains(&run.run_id);
                    shown_log = self.log.as_ref().is_some_and(|l| l.number == d.summary.number && l.job == run.job_id);
                    let small = |label: &str, key: &str, kind: ButtonKind, off: bool| ButtonView { disabled: off, ..button(label, Some(key), kind) };
                    if run.job_id != 0 {
                        controls.push(ItemControl::Button { button: small(if shown_log { "Hide log" } else { "Log" }, "l", ButtonKind::Default, false), hit: item_code(k, if shown_log { C_UNLOG } else { C_LOG }) });
                    }
                    controls.push(ItemControl::Button { button: small(if working { "Re-running…" } else { "Re-run failed" }, "u", ButtonKind::Default, !writable || working), hit: item_code(k, C_RERUN_FAILED) });
                    controls.push(ItemControl::Button { button: small("Re-run all", "⇧U", ButtonKind::Default, !writable || working), hit: item_code(k, C_RERUN) });
                }
                let kind = PullKind::Check { icon, tone, name, required: c.required, word: c.state.label().into(), note: check_note(c), details: c.url.is_some(), controls };
                st.push(PullRow { height: 28.0, card: Some(CardPart::Middle), hit, kind, ..PullRow::default() });
                if shown_log {
                    self.log_rows(st);
                }
            }
        }
        if !all && d.checks.len() > FEW_CHECKS {
            // As many as the tab says; GitHub gives the first 100 of more.
            let (read, total) = (d.checks.len(), d.tab_counts().checks as usize);
            let label = match () {
                _ if self.all_checks => "Show fewer checks".to_string(),
                _ if total > read => format!("Show all {read} of {total} checks"),
                _ => format!("Show all {read} checks"),
            };
            stops.push((Stop::AllChecks, st.rows.len()));
            let kind = PullKind::Text { spans: vec![Span::plain(&label).tone(Tone::Blue)], size: 12.5, bold: false };
            st.push(PullRow { height: 28.0, card: Some(CardPart::Middle), hit: item_hit(stops.len() - 1), kind, ..PullRow::default() });
        }
        st.space(8.0, Some(CardPart::Bottom), Rail::None);
    }

    /// The log of the failed job shown, under its check.
    fn log_rows(&self, st: &mut Stack) {
        let log = self.log.as_ref().and_then(|l| l.lines.as_ref());
        let say = |st: &mut Stack, icon, tone, text: String| {
            st.push(PullRow { height: 28.0, card: Some(CardPart::Middle), kind: note(icon, tone, &text), ..PullRow::default() });
        };
        match log {
            None => say(st, Icon::Clock, Tone::Dim, "Reading the log…".into()),
            Some(Err(e)) => say(st, Icon::Warning, Tone::Danger, format!("{e} The log is on GitHub (↩).")),
            Some(Ok((lines, earlier, cut))) => {
                if *earlier > 0 || *cut {
                    say(st, Icon::Comment, Tone::Dim, format!("The last {} lines; the whole log is on GitHub (↩).", lines.len()));
                }
                if lines.is_empty() {
                    say(st, Icon::Comment, Tone::Dim, "No failed step logged. Its page is on GitHub (↩).".into());
                }
                let last = lines.len().saturating_sub(1);
                for (i, line) in lines.iter().enumerate() {
                    let kind = PullKind::Code { number: String::new(), numbered: true, text: line.clone(), kind: Kind::Context, lit: false, first: i == 0, last: i == last };
                    st.push(PullRow { height: 18.0, card: Some(CardPart::Middle), kind, ..PullRow::default() });
                }
            }
        }
    }

    /// A group of checks opens or folds; the selection stays on it.
    pub(super) fn toggle_group(&mut self, name: &str, ctx: &Ctx) -> Reply {
        let open = self.detail().is_some_and(|d| self.group_open(d, name));
        self.check_groups.insert(name.to_string(), !open);
        self.rev += 1;
        if let Some(laid) = self.laid(ctx) {
            self.stop = laid.stops.iter().position(|(s, _)| matches!(s, Stop::CheckGroup(n) if n == name));
        }
        Reply::Handled
    }

    /// Group `name` of the Checks tab shows its checks: as opened or
    /// folded by hand, else when one of them fails or is still running.
    fn group_open(&self, d: &PullRequestDetail, name: &str) -> bool {
        self.check_groups.get(name).copied().unwrap_or_else(|| d.checks.iter().any(|c| group_of(c) == name && matches!(c.state, CheckState::Failed | CheckState::Pending)))
    }

    /// "Show all N checks", or back to the few.
    pub(super) fn toggle_all_checks(&mut self, ctx: &Ctx) -> Reply {
        self.all_checks = !self.all_checks;
        self.rev += 1;
        // The selection stays on the row, now further down or up.
        if let Some(laid) = self.laid(ctx) {
            self.stop = laid.stops.iter().position(|(s, _)| matches!(s, Stop::AllChecks));
        }
        Reply::Handled
    }

    /// The selected check, from the detail shown.
    fn selected_check(&self, ctx: &Ctx) -> Option<Check> {
        let Some(Stop::Check { name, .. }) = self.stop_at(ctx) else {
            return None;
        };
        self.detail()?.checks.iter().find(|c| c.name == name).cloned()
    }

    /// `l`, or Log: the selected failed check's log under it, read once;
    /// again, it closes.
    pub(super) fn show_log(&mut self, ctx: &Ctx) -> Reply {
        let (Some(c), Some(n)) = (self.selected_check(ctx), self.number) else {
            return Reply::Handled;
        };
        let Some(run) = c.run.filter(|r| r.job_id != 0 && c.state == CheckState::Failed) else {
            let why = if c.run.is_none() { "Only a GitHub Actions job's log shows here; its page is on GitHub (↩)." } else { "Only a failed job's log shows here; its page is on GitHub (↩)." };
            self.fail(n, "No log.", why.into());
            return Reply::Handled;
        };
        if self.log.as_ref().is_some_and(|l| l.number == n && l.job == run.job_id) {
            self.log = None;
            self.rev += 1;
            return Reply::Handled;
        }
        let Some(gh) = ctx.github.handle().cloned() else {
            self.fail(n, "No log.", "GitHub can't be reached from here now.".into());
            return Reply::Handled;
        };
        self.log = Some(CheckLog { number: n, job: run.job_id, lines: None });
        self.rev += 1;
        let job = run.job_id;
        ctx.run(Job::new(FILES_LANE, "pr-log", move |_| Ok::<_, Error>((n, job, gh.job_log(job)))));
        Reply::Handled
    }

    /// `u` / ⇧U, or a Re-run button: asks before running the selected
    /// failed check's workflow run again (its failed jobs, or all).
    pub(super) fn ask_rerun(&mut self, failed: bool, ctx: &Ctx) -> Reply {
        let (Some(c), Some(d)) = (self.selected_check(ctx), self.detail().cloned()) else {
            return Reply::Handled;
        };
        let n = d.summary.number;
        let Some(run) = c.run else {
            self.fail(n, "Not re-run.", "Only GitHub Actions checks run again from NyX; its page is on GitHub (↩).".into());
            return Reply::Handled;
        };
        if c.state != CheckState::Failed && failed {
            self.fail(n, "Not re-run.", "It did not fail.".into());
            return Reply::Handled;
        }
        if !d.viewer_can_push {
            self.fail(n, "Not re-run.", "Re-running takes write access to the repository.".into());
            return Reply::Handled;
        }
        if self.rerunning.contains(&run.run_id) {
            return Reply::Handled;
        }
        let what = if failed { "the failed jobs" } else { "all jobs" };
        let workflow = c.workflow.clone().unwrap_or_else(|| c.name.clone());
        let mut title = vec![Span::plain(&format!("Re-run {what} of "))];
        title.push(Span::mono(&workflow));
        title.push(Span::plain("?"));
        let text = vec![Span::plain(&format!("The run of #{n} goes again on GitHub Actions; its checks are pending until it is done."))];
        let tag = format!("rerun:{n}:{}:{}", run.run_id, u8::from(failed));
        Reply::Confirm(Dialog::new(&tag, title, text, "Re-run", Confirm::CmdEnter).primary())
    }
}

/// The group of check `c` on the Checks tab: its workflow, or its app's
/// name before its first " / ", else "Other checks".
fn group_of(c: &Check) -> String {
    match &c.workflow {
        Some(w) if !w.is_empty() => w.clone(),
        _ => c.name.split_once(" / ").map_or_else(|| "Other checks".to_string(), |(a, _)| a.to_string()),
    }
}
