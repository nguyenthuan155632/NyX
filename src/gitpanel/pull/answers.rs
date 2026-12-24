use super::*;

impl Pull {
    /// The merge dialog was confirmed: the pull request, head and method
    /// it showed are merged, or nothing is. A head that moved under the
    /// dialog (a push read since) is refused with a banner and read again:
    /// GitHub would merge it, and those commits were never shown.
    pub fn confirmed(&mut self, tag: &str, check: bool, text: &str, ctx: &Ctx) -> Reply {
        if let Some(rest) = tag.strip_prefix("auto:") {
            return self.confirmed_auto(rest, ctx);
        }
        if let Some((n, handle)) = tag.strip_prefix("unrequest:").and_then(|r| r.split_once(':')) {
            let Some(n) = n.parse::<u32>().ok().filter(|n| self.number == Some(*n)) else {
                return Reply::Handled;
            };
            let Some(gh) = ctx.github.handle().cloned() else {
                return Reply::Handled;
            };
            if !self.requesting.insert(handle.to_string()) {
                return Reply::Handled;
            }
            self.rev += 1;
            self.clear_failed();
            let h = handle.to_string();
            let (users, teams) = if h.contains('/') { (Vec::new(), vec![h.clone()]) } else { (vec![h.clone()], Vec::new()) };
            ctx.run(Job::new(WRITE_LANE, "pr-request", move |_| Ok::<_, Error>((n, h.clone(), gh.remove_review_requests(n, &users, &teams)))));
            return Reply::Handled;
        }
        if let Some(rest) = tag.strip_prefix("delete:") {
            return self.confirmed_delete(rest, ctx);
        }
        if let Some(rest) = tag.strip_prefix("state:") {
            return self.confirmed_change(rest, ctx);
        }
        if let Some(rest) = tag.strip_prefix("rerun:") {
            let mut it = rest.splitn(3, ':');
            let (Some(n), Some(run), Some(failed)) = (it.next().and_then(|n| n.parse::<u32>().ok()), it.next().and_then(|r| r.parse::<u64>().ok()), it.next()) else {
                return Reply::Handled;
            };
            if self.number != Some(n) || !self.rerunning.insert(run) {
                return Reply::Handled;
            }
            let Some(gh) = ctx.github.handle().cloned() else {
                self.rerunning.remove(&run);
                self.fail(n, "Not re-run.", "GitHub can't be reached from here now.".into());
                return Reply::Handled;
            };
            self.rev += 1;
            self.clear_failed();
            let failed = failed == "1";
            ctx.run(Job::new(WRITE_LANE, "pr-rerun", move |_| Ok::<_, Error>((n, run, gh.rerun(run, failed)))));
            return Reply::Handled;
        }
        let Some(ask) = MergeAsk::parse(tag) else {
            return Reply::Handled;
        };
        let n = ask.number;
        if self.number != Some(n) || self.merging.contains(&n) {
            return Reply::Handled;
        }
        let Some(gh) = ctx.github.handle().cloned() else {
            self.fail(n, "Not merged.", "GitHub can't be reached from here now.".into());
            return Reply::Handled;
        };
        let Some(d) = self.details.get(&n).map(|l| Arc::clone(&l.detail)) else {
            return Reply::Handled;
        };
        if d.head_sha != ask.head {
            let short = short_sha(&d.head_sha);
            self.fail(n, "Not merged.", format!("#{n} has new commits since you asked (its head is {short} now). Look them over, then merge again."));
            self.load(ctx);
            return Reply::Handled;
        }
        let mb = merge_box(&d);
        if mb.blocked || !mb.methods.iter().any(|m| m.method == ask.method && m.available) {
            let why = if mb.message.is_empty() { format!("GitHub no longer allows {}.", ask.method.label().to_lowercase()) } else { mb.message.clone() };
            self.fail(n, "Not merged.", why);
            return Reply::Handled;
        }
        self.merging.insert(n);
        self.clear_failed();
        self.merge_focus = false;
        let opts = merge_options(ask.method, ask.head, check, text, &d);
        ctx.run(Job::new(WRITE_LANE, "pr-merge", move |_| Ok::<_, Error>((n, gh.merge(&d.summary.id, d.head_ref_id.as_deref(), &opts)))).changing());
        Reply::Handled
    }

    pub fn done(&mut self, d: Done, ctx: &Ctx) -> Reply {
        // Any answer can change what the page shows (a "Sending…" or
        // "Merging…" ends, a log or a failure comes): it is laid out
        // again, rather than each answer having to remember to say so.
        self.rev += 1;
        match d.tag {
            "pr-detail" => {
                self.loading = false;
                match d.take::<(u32, PullRequestDetail)>() {
                    Ok((n, detail)) => {
                        // What was selected, found again by what it is: a
                        // thread or check added above it moves its index.
                        let before = if Some(n) == self.number { self.stop_at(ctx) } else { None };
                        let inner = if Some(n) == self.number { self.inner.and_then(|i| self.laid(ctx).and_then(|l| l.inner.get(i).map(|s| s.act.clone()))) } else { None };
                        // Reactions sent show as GitHub has them now.
                        self.reacting.retain(|(id, _), _| detail.summary.id != *id && find_comment(&detail, id).is_none());
                        self.details.insert(n, Loaded { detail: Arc::new(detail), at: SystemTime::now(), kept: false });
                        self.unsaved.insert(n);
                        self.rev += 1;
                        if Some(n) == self.number {
                            self.error = None;
                            self.stop = match (before, self.laid(ctx)) {
                                // A comment that was on its way, read back:
                                // the last of its place (the conversation's
                                // end, or its thread's), where it was.
                                (Some(Stop::Comment { id, thread, .. }), Some(laid)) if id.is_empty() => laid.stops.iter().rposition(|(t, _)| matches!(t, Stop::Comment { thread: th, .. } if *th == thread)),
                                (Some(s), Some(laid)) => laid.stops.iter().position(|(t, _)| t.same(&s)),
                                _ => None,
                            };
                            // The link or fold selected, found again in its entry.
                            self.inner = match (inner, self.laid(ctx)) {
                                (Some(a), Some(laid)) => laid.inner.iter().position(|s| s.act.same(&a) && s.owner == self.stop),
                                _ => None,
                            };
                        }
                    }
                    Err(e) => self.error = Some(e),
                }
            }
            // From disk: only while GitHub has not answered for it.
            "pr-kept" => {
                if let Ok((n, Some(c))) = d.take::<(u32, Option<Cached<PullRequestDetail>>)>()
                    && !self.details.contains_key(&n)
                {
                    let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(c.fetched_at.max(0) as u64);
                    let detail = Arc::new(c.value);
                    // As it is on disk already.
                    self.saved.insert(n, Arc::clone(&detail));
                    self.details.insert(n, Loaded { detail, at, kept: true });
                }
            }
            "pr-save" => {}
            "pr-files" => {
                self.rev += 1;
                match d.take::<(u32, PrFiles)>() {
                    Ok((n, f)) => {
                        self.files.insert(n, f);
                        if self.files_loading == Some(n) {
                            self.files_loading = None;
                        }
                        if self.files_error.as_ref().is_some_and(|e| e.0 == n) {
                            self.files_error = None;
                        }
                    }
                    // The read out was for this number: a read for another
                    // one asked after it is dropped by the worker.
                    Err(e) => {
                        if let Some(n) = self.files_loading.take() {
                            self.files_error = Some((n, e));
                        }
                    }
                }
            }
            "pr-auto" => {
                match d.take::<(u32, Result<(), Error>)>() {
                    Ok((n, r)) => match r {
                        Ok(()) if Some(n) == self.number => self.load(ctx),
                        Ok(()) => {}
                        Err(e) => self.failed_write(n, "Auto-merge not changed.", e.to_string()),
                    },
                    Err(e) => {
                        if let Some(n) = self.autoing {
                            self.failed_write(n, "Auto-merge not changed.", e.to_string());
                        }
                    }
                }
                self.autoing = None;
            }
            "pr-merge" => match d.take::<(u32, Result<(), Error>)>() {
                Ok((n, r)) => {
                    self.merging.remove(&n);
                    match r {
                        Ok(()) => {
                            self.patches.push((n, Patch::State(PrState::Merged)));
                            if Some(n) == self.number {
                                self.method = None;
                                self.load(ctx);
                            }
                        }
                        Err(e) => self.failed_write(n, "Merge failed.", e.to_string()),
                    }
                }
                Err(e) => {
                    // Not run: which one is not said; only one is ever out.
                    let mine = self.merging_this();
                    self.merging.clear();
                    if let (true, Some(n)) = (mine, self.number) {
                        self.failed_write(n, "Merge failed.", e.to_string());
                    }
                }
            },
            "pr-comment" | "pr-reply" | "pr-edit" => match d.take::<(u32, String, Result<(), Error>)>() {
                Ok((n, target, r)) => {
                    let key = (n, target);
                    self.sending.remove(&key);
                    let was = self.sent.remove(&key);
                    match r {
                        // It shows already (`send`): GitHub has it now, and
                        // the page is read back from it, the box becoming
                        // the real one where it is.
                        Ok(()) => {
                            self.pending.retain(|p| !(p.n == n && p.key == key.1));
                            if Some(n) == self.number {
                                self.load(ctx);
                            }
                        }
                        // What it showed goes; the text goes back into its
                        // composer.
                        Err(e) => {
                            self.withdraw(n, &key.1, ctx);
                            let edit = key.1.starts_with("edit:") || key.1 == "title";
                            if let Some((text, target)) = was {
                                self.reopen(key, text, target);
                            }
                            let strong = if edit { "Not saved." } else { "Not sent." };
                            self.failed_write(n, strong, format!("{e}. The text is back in its field."));
                        }
                    }
                }
                Err(e) => {
                    // Not run: which one is not said; each on its way failed.
                    let keys: Vec<(u32, String)> = self.sending.drain().collect();
                    for key in keys {
                        self.withdraw(key.0, &key.1, ctx);
                        if let Some((text, target)) = self.sent.remove(&key) {
                            self.reopen(key.clone(), text, target);
                        }
                        if Some(key.0) == self.number {
                            self.failed_write(key.0, "Not sent.", format!("{e}. The text is back in its field."));
                        }
                    }
                }
            },
            "pr-react" => match d.take::<(u32, String, ReactionContent, Result<(), Error>)>() {
                Ok((n, id, content, r)) => {
                    match r {
                        // It shows as asked until the page is read again.
                        Ok(()) if Some(n) == self.number => self.load(ctx),
                        Ok(()) => {
                            self.reacting.remove(&(id, content));
                        }
                        Err(e) => {
                            self.reacting.remove(&(id, content));
                            self.failed_write(n, "No reaction.", e.to_string());
                        }
                    }
                    self.rev += 1;
                }
                Err(_) => {
                    self.reacting.clear();
                    self.rev += 1;
                }
            },
            "pr-log" => {
                if let Ok((n, job, r)) = d.take::<(u32, u64, Result<(String, bool), Error>)>()
                    && let Some(log) = self.log.as_mut().filter(|l| l.number == n && l.job == job)
                {
                    log.lines = Some(r.map(|(raw, cut)| {
                        let (lines, earlier) = clean_log(&raw);
                        (lines, earlier, cut)
                    }).map_err(|e| e.to_string()));
                    self.rev += 1;
                }
            }
            "pr-rerun" => match d.take::<(u32, u64, Result<(), Error>)>() {
                Ok((n, run, r)) => {
                    self.rerunning.remove(&run);
                    self.rev += 1;
                    match r {
                        Ok(()) if Some(n) == self.number => {
                            self.log = None;
                            self.load(ctx);
                        }
                        Ok(()) => {}
                        Err(e) => self.failed_write(n, "Not re-run.", e.to_string()),
                    }
                }
                Err(_) => {
                    self.rerunning.clear();
                    self.rev += 1;
                }
            },
            "pr-delete" => match d.take::<(u32, String, Result<(), Error>)>() {
                Ok((n, id, r)) => {
                    self.deleting.remove(&id);
                    self.rev += 1;
                    let key = format!("delete:{id}");
                    match r {
                        // Gone from the page since it was confirmed.
                        Ok(()) => {
                            self.pending.retain(|p| !(p.n == n && p.key == key));
                            if Some(n) == self.number {
                                self.load(ctx);
                            }
                        }
                        // It comes back where it was.
                        Err(e) => {
                            self.withdraw(n, &key, ctx);
                            self.failed_write(n, "Not deleted.", e.to_string());
                        }
                    }
                }
                Err(e) => {
                    for id in std::mem::take(&mut self.deleting) {
                        if let Some(n) = self.pending.iter().find(|p| p.key == format!("delete:{id}")).map(|p| p.n) {
                            self.withdraw(n, &format!("delete:{id}"), ctx);
                            self.failed_write(n, "Not deleted.", e.to_string());
                        }
                    }
                    self.rev += 1;
                }
            },
            "pr-state" => match d.take::<(u32, Result<(), Error>)>() {
                Ok((n, r)) => {
                    self.changing = None;
                    let to = self.changing_to.take();
                    match r {
                        Ok(()) => {
                            if let Some(s) = to {
                                self.patches.push((n, Patch::State(s)));
                            }
                            if Some(n) == self.number {
                                self.load(ctx);
                            }
                        }
                        Err(e) => self.failed_write(n, "Not changed.", e.to_string()),
                    }
                }
                Err(e) => {
                    self.changing_to = None;
                    if let Some(n) = self.changing.take() {
                        self.failed_write(n, "Not changed.", e.to_string());
                    }
                }
            },
            "pr-who" => {
                if let Ok((q, Ok(people))) = d.take::<(String, Result<Vec<nyx_git::github::Person>, Error>)>()
                    && let Some(a) = self.asking.as_mut().filter(|a| a.query.trim() == q)
                {
                    a.found = people;
                    self.rev += 1;
                }
            }
            "pr-request" => match d.take::<(u32, String, Result<(), Error>)>() {
                Ok((n, h, r)) => {
                    self.requesting.remove(&h);
                    self.rev += 1;
                    match r {
                        Ok(()) if Some(n) == self.number => self.load(ctx),
                        Ok(()) => {}
                        Err(e) => self.failed_write(n, "Reviewers not changed.", e.to_string()),
                    }
                }
                Err(_) => {
                    self.requesting.clear();
                    self.rev += 1;
                }
            },
            "pr-resolve" => match d.take::<(u32, String, Result<(), Error>)>() {
                Ok((n, id, r)) => {
                    self.resolving.remove(&id);
                    let to = self.resolve_to.remove(&id);
                    self.rev += 1;
                    if let (Ok(()), Some(resolved)) = (&r, to) {
                        self.patches.push((n, Patch::Resolved { thread: id.clone(), resolved }));
                    }
                    match r {
                        Ok(()) if Some(n) == self.number => self.load(ctx),
                        Ok(()) => {}
                        Err(e) => self.failed_write(n, "Not changed.", e.to_string()),
                    }
                }
                Err(_) => {
                    self.resolving.clear();
                    self.resolve_to.clear();
                    self.rev += 1;
                }
            },
            _ => return Reply::Ignored,
        }
        // Access lost on the way: the store checks again.
        if matches!(self.error, Some(ref e) if matches!(Access::of(e), Some(Access::NotSignedIn(_)) | Some(Access::GhMissing))) {
            ctx.github.refresh();
        }
        Reply::Handled
    }
}
