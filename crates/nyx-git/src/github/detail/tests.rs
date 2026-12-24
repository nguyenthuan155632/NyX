use super::*;
use super::parse::reviewers;
use super::request::*;
use crate::diff::LineKind;
use crate::github::list::tests::fixture;

fn detail() -> PullRequestDetail {
    parse_detail(&fixture("pr-418.json")).unwrap()
}

#[test]
fn request() {
    let req = detail_request("nyx-term", "nyx", 418);
    assert_eq!(req.variables, json!({ "owner": "nyx-term", "name": "nyx", "number": 418 }));
    assert!(!req.mutation);
}

#[test]
fn header_body_commits_and_labels() {
    let d = detail();
    assert_eq!(d.summary.number, 418);
    assert_eq!(d.summary.title, "Add fuzzy history palette (⌃R) with per-directory ranking");
    assert!(d.body.starts_with("Adds a history palette on ⌃R."));
    assert_eq!(d.head_sha, "a3f9c21e0b5c4d0f8e7a6b5c4d3e2f1a0b9c8d7e");
    assert_eq!(d.head_ref_id.as_deref(), Some("REF_kwDOAAAAAM5feat"));
    assert_eq!(d.commit_count, 4);
    assert_eq!(d.commits.len(), 4);
    assert_eq!(d.commits[3].subject, "Rank history entries by directory before recency", "the subject is the first line, never GitHub's cut headline");
    assert_eq!(d.commits[0].author.display_name(), "You Dev");
    assert_eq!(d.commits[1].author, Person { login: "Laptop Name".into(), name: Some("Laptop Name".into()) }, "an email with no account");
    assert!(d.commits.iter().all(|c| !c.is_merge));
    assert_eq!(d.labels, [Label { name: "feature".into(), color: "a2eeef".into() }, Label { name: "ui".into(), color: "c5def5".into() }, Label { name: "palette".into(), color: "fbca04".into() }]);
    assert_eq!(d.tab_counts(), TabCounts { conversation: 6, commits: 4, checks: 2, files: 9 });
    assert_eq!(d.viewer, "you-dev");
}

/// More checks than a page: the pages after the first are read by
/// cursor and added, up to `MAX_CHECKS`, so every count agrees.
#[test]
fn checks_past_the_first_page_are_read() {
    let run = |i: usize| json!({ "__typename": "StatusContext", "context": format!("ci/{i:03}"), "state": "SUCCESS", "description": null, "targetUrl": null, "createdAt": "2024-05-01T10:00:00Z", "isRequired": false });
    let page = |from: usize, n: usize, more: bool| json!({ "pageInfo": { "hasNextPage": more, "endCursor": format!("c{}", from + n) }, "nodes": (from..from + n).map(run).collect::<Vec<_>>() });
    let mut data = fixture("pr-418.json");
    *data.pointer_mut(CONTEXTS_AT).unwrap() = page(0, 100, true);
    let mut asked = Vec::new();
    more_checks(&mut data, |after| {
        asked.push(after.to_string());
        let from: usize = after[1..].parse().unwrap();
        let mut answer = json!({ "repository": { "pullRequest": { "checkCommit": { "nodes": [{ "commit": { "statusCheckRollup": {} } }] } } } });
        *answer.pointer_mut("/repository/pullRequest/checkCommit/nodes/0/commit/statusCheckRollup").unwrap() = json!({ "contexts": page(from, if from < 200 { 100 } else { 2 }, from < 200) });
        Ok(answer)
    });
    assert_eq!(asked, ["c100", "c200"]);
    let d = parse_detail(&data).unwrap();
    assert_eq!(d.checks.len(), 202);
    assert_eq!(d.checks_line(), "202 passed");
    // No more than `MAX_CHECKS`, however many GitHub has.
    let mut data = fixture("pr-418.json");
    *data.pointer_mut(CONTEXTS_AT).unwrap() = page(0, 100, true);
    more_checks(&mut data, |after| {
        let from: usize = after[1..].parse().unwrap();
        let mut answer = json!({ "repository": { "pullRequest": { "checkCommit": { "nodes": [{ "commit": { "statusCheckRollup": {} } }] } } } });
        *answer.pointer_mut("/repository/pullRequest/checkCommit/nodes/0/commit/statusCheckRollup").unwrap() = json!({ "contexts": page(from, 100, true) });
        Ok(answer)
    });
    assert_eq!(parse_detail(&data).unwrap().checks.len(), MAX_CHECKS);
}

#[test]
fn checks_failing_first() {
    let d = detail();
    assert_eq!(d.checks_line(), "1 failing, 1 passed");
    let build = &d.checks[0];
    assert_eq!(build.name, "Build NyX.app");
    assert_eq!(build.state, CheckState::Failed);
    assert_eq!(build.duration, Some(108));
    assert_eq!(build.summary.as_deref(), Some("error[E0432]: unresolved import `nyx_ui::palette::Ranker`"));
    assert_eq!(build.workflow.as_deref(), Some("CI"));
    assert!(build.required);
    assert_eq!(build.url.as_deref(), Some("https://github.com/nyx-term/nyx/actions/runs/1/job/11"));
    let test = &d.checks[1];
    assert_eq!((test.name.as_str(), test.state, test.duration, test.summary.as_deref()), ("Test", CheckState::Passed, Some(192), Some("214 tests")));
}

#[test]
fn reviewers_and_pending_review() {
    let d = detail();
    let shown: Vec<(&str, ReviewState)> = d.reviewers.iter().map(|r| (r.who.display_name(), r.state)).collect();
    assert_eq!(shown, [("Zoë Ångström", ReviewState::Approved), ("Kenji Mori", ReviewState::Pending)], "the author's own reply review is not a reviewer");
    let pending = d.pending_review.as_ref().unwrap();
    assert_eq!((pending.comments, pending.files), (1, 1));
    assert_eq!(pending.summary(), "1 comment on 1 file");
}

#[test]
fn timeline_in_order_with_threads_under_their_review() {
    let d = detail();
    let kinds: Vec<String> = d
        .timeline
        .iter()
        .map(|item| match item {
            TimelineItem::Commits { author, commits } => format!("commits {} {}", author.login, commits.len()),
            TimelineItem::Review(r) => format!("review {} {:?}", r.author.login, r.state),
            TimelineItem::Comment(c) => format!("comment {}", c.author.login),
            TimelineItem::Thread(t) => format!("thread {}:{}", t.path, t.line.or(t.original_line).unwrap_or(0)),
            TimelineItem::Gap(n) => format!("gap {n}"),
        })
        .collect();
    assert_eq!(
        kinds,
        [
            "commits you-dev 1",
            "commits Laptop Name 1",
            "commits you-dev 2",
            "review zoe-a Approved",
            "thread crates/nyx-ui/src/palette/rank.rs:18",
            "comment priya-n",
            "thread crates/nyx-ui/src/palette/view.rs:4",
        ]
    );
    assert!(!d.timeline.iter().any(|i| matches!(i, TimelineItem::Gap(_))));
    let TimelineItem::Review(review) = &d.timeline[3] else { panic!() };
    assert_eq!(review.body, "Ranking reads well. One question about the bonus weight inline.");
    let TimelineItem::Thread(thread) = &d.timeline[4] else { panic!() };
    assert_eq!(thread.id, "PRRT_kwDOAAAAAM5rank");
    assert_eq!(thread.side, Side::Right);
    assert!(!thread.resolved && !thread.outdated && !thread.pending());
    let comments: Vec<(&str, &str)> = thread.comments.iter().map(|c| (c.author.login.as_str(), c.body.as_str())).collect();
    assert_eq!(comments[0], ("zoe-a", "Could DIR_BONUS come from config? 0.35 feels tuned for your shell history, not everyone’s."));
    assert_eq!(comments[1].0, "you-dev");
    let context: Vec<(Option<u32>, &str, LineKind)> = thread.context.iter().map(|l| (l.new_line, l.text.as_str(), l.kind)).collect();
    assert_eq!(
        context,
        [
            (Some(15), "", LineKind::Context),
            (Some(16), "/// Extra weight for entries run in the current directory.", LineKind::Added),
            (Some(17), "// tuned on one shell history", LineKind::Added),
            (Some(18), "const DIR_BONUS: f32 = 0.35;", LineKind::Added),
        ]
    );
    assert_eq!(d.threads.len(), 3, "the pending thread is kept for the review screen");
    let pending = d.threads.iter().find(|t| t.pending()).unwrap();
    assert_eq!(pending.path, "crates/nyx-ui/src/palette/store.rs");
    let TimelineItem::Thread(resolved) = &d.timeline[6] else { panic!() };
    assert!(resolved.resolved && resolved.outdated && resolved.line.is_none());
}

#[test]
fn merge_box_blocked_with_reasons() {
    let d = detail();
    let mb = merge_box(&d);
    assert!(mb.blocked);
    assert_eq!(mb.message, "Build NyX.app is failing, and Kenji Mori’s review is still pending (2 approvals required).");
    assert_eq!(mb.default, Some(MergeMethod::Squash));
    let methods: Vec<(MergeMethod, bool, Option<&str>)> = mb.methods.iter().map(|m| (m.method, m.available, m.reason.as_deref())).collect();
    assert_eq!(methods, [(MergeMethod::Squash, true, None), (MergeMethod::Merge, true, None), (MergeMethod::Rebase, false, Some("cannot be rebased cleanly"))]);
}

fn with(edit: impl FnOnce(&mut PullRequestDetail)) -> MergeBox {
    let mut d = detail();
    edit(&mut d);
    merge_box(&d)
}

#[test]
fn merge_box_cases() {
    // Everything passing and approved.
    let ready = with(|d| {
        d.checks.iter_mut().for_each(|c| c.state = CheckState::Passed);
        d.reviewers.retain(|r| r.state == ReviewState::Approved);
        d.required_approvals = Some(1);
        d.merge_state = MergeState::Clean;
        d.mergeable = Mergeable::Mergeable;
        d.can_be_rebased = true;
    });
    assert_eq!((ready.blocked, ready.ready, ready.message.as_str()), (false, true, "Ready to merge."));
    assert!(ready.methods.iter().all(|m| m.available));

    // A check that is not required failed: it can be merged past it,
    // but it is not "Ready." with a failing check under it.
    let unstable = with(|d| {
        d.checks.iter_mut().for_each(|c| c.state = CheckState::Passed);
        d.checks[0].state = CheckState::Failed;
        d.reviewers.retain(|r| r.state == ReviewState::Approved);
        d.required_approvals = Some(1);
        d.merge_state = MergeState::Unstable;
    });
    assert!(!unstable.blocked && !unstable.ready, "{}", unstable.message);
    assert!(unstable.message.ends_with("is failing."), "{}", unstable.message);
    // A cancelled run is no failure.
    let cancelled = with(|d| {
        d.checks.iter_mut().for_each(|c| c.state = CheckState::Passed);
        d.checks[0].state = CheckState::Cancelled;
        d.reviewers.retain(|r| r.state == ReviewState::Approved);
        d.required_approvals = Some(1);
        d.merge_state = MergeState::Clean;
    });
    assert_eq!((cancelled.ready, cancelled.message.as_str()), (true, "Ready to merge."));

    let rebase_off = with(|d| d.commits[1].is_merge = true);
    assert_eq!(rebase_off.methods[2].reason.as_deref(), Some("branch has a merge commit"));

    let repo_rules = with(|d| d.merge_methods.squash = false);
    assert_eq!(repo_rules.methods[0].reason.as_deref(), Some("not allowed in this repository"));
    assert_eq!(repo_rules.default, Some(MergeMethod::Merge));

    let conflicts = with(|d| {
        d.checks.clear();
        d.reviewers.clear();
        d.mergeable = Mergeable::Conflicting;
        d.merge_state = MergeState::Dirty;
        d.required_approvals = Some(2);
    });
    assert!(conflicts.blocked);
    assert_eq!(conflicts.message, "The branch has conflicts with main, and it needs 2 approvals (0 so far).");

    let several = with(|d| {
        d.summary.state = PrState::Draft;
        d.checks.iter_mut().for_each(|c| c.state = CheckState::Pending);
        d.reviewers[0].state = ReviewState::ChangesRequested;
        d.required_approvals = None;
        d.merge_state = MergeState::Behind;
    });
    assert_eq!(several.message, "This is still a draft, 2 checks are still running, Zoë Ångström requested changes, Kenji Mori’s review is still pending, and the branch is behind main.");

    let merged = with(|d| d.summary.state = PrState::Merged);
    assert_eq!((merged.blocked, merged.message.as_str(), merged.default), (true, "Merged.", None));
    assert!(merged.methods.iter().all(|m| !m.available));

    let unknown = with(|d| {
        d.checks.clear();
        d.reviewers.clear();
        d.required_approvals = None;
        d.merge_state = MergeState::Unknown;
        d.mergeable = Mergeable::Unknown;
    });
    assert_eq!((unknown.blocked, unknown.message.as_str()), (false, "GitHub is still checking whether this can be merged."));
}

#[test]
fn reviewers_from_reviews_and_requests() {
    let review = |state: &str, login: &str| RawLatestReview { state: state.into(), submitted_at: None, author: Some(RawActor { login: login.into(), name: None }) };
    let request = |typename: &str, login: Option<&str>, slug: Option<&str>, name: Option<&str>| RawRequest {
        requested_reviewer: Some(super::super::raw::RawReviewer { typename: typename.into(), login: login.map(String::from), slug: slug.map(String::from), name: name.map(String::from) }),
    };
    let list = reviewers(
        vec![request("User", Some("kenji-m"), None, None), request("Team", None, Some("core"), Some("Core")), request("Bot", Some("helper-bot"), None, None), RawRequest { requested_reviewer: None }],
        vec![review("CHANGES_REQUESTED", "kenji-m"), review("COMMENTED", "author"), review("DISMISSED", "priya-n"), review("APPROVED", "zoe-a")],
        "author",
        &["nyx-term/core".to_string()],
    );
    assert_eq!(list.iter().map(|r| (r.handle.as_str(), r.requested)).collect::<Vec<_>>(), [("kenji-m", true), ("priya-n", false), ("zoe-a", false), ("nyx-term/core", true), ("", true)]);
    let shown: Vec<(&str, bool, ReviewState)> = list.iter().map(|r| (r.who.display_name(), r.team, r.state)).collect();
    assert_eq!(
        shown,
        [
            ("kenji-m", false, ReviewState::Pending),
            ("priya-n", false, ReviewState::Dismissed),
            ("zoe-a", false, ReviewState::Approved),
            ("Core", true, ReviewState::Pending),
            ("helper-bot", false, ReviewState::Pending),
        ],
        "asked again after requesting changes shows as pending"
    );
}

/// What the viewer may do with each comment, the reactions, "edited",
/// the merge messages, auto-merge, Actions ids and review requests, in
/// the shapes GitHub sent for a public pull request (checked with a
/// read-only query).
#[test]
fn assignable_people_are_asked_with_the_text_in_variables() {
    let body: Value = serde_json::from_slice(&assignable_request("nyx-term", "nyx", "ma\"} x").body()).unwrap();
    assert!(body["query"].as_str().unwrap().contains("assignableUsers(first: 30, query: $q)"));
    assert_eq!(body["variables"], json!({ "owner": "nyx-term", "name": "nyx", "q": "ma\"} x" }));
}

#[test]
fn permissions_reactions_and_more() {
    let mut data = fixture("pr-418.json");
    let groups = json!([
        { "content": "THUMBS_UP", "viewerHasReacted": true, "reactors": { "totalCount": 2 } },
        { "content": "LAUGH", "viewerHasReacted": false, "reactors": { "totalCount": 0 } },
        { "content": "EYES", "viewerHasReacted": false, "reactors": { "totalCount": 1 } }
    ]);
    let pr = data.pointer_mut("/repository/pullRequest").unwrap();
    pr["viewerCanUpdate"] = json!(true);
    pr["viewerCanReact"] = json!(true);
    pr["viewerCanClose"] = json!(true);
    pr["lastEditedAt"] = json!("2025-10-27T15:44:09Z");
    pr["reactionGroups"] = groups.clone();
    pr["autoMergeRequest"] = json!({ "mergeMethod": "REBASE" });
    pr["viewerCanDisableAutoMerge"] = json!(true);
    pr["squashTitle"] = json!("Add fuzzy history palette (#418)");
    pr["squashBody"] = json!("* Rank history");
    pr["mergeTitle"] = json!("Merge pull request #418 from you-dev/feat/history-palette");
    pr["suggestedReviewers"] = json!([{ "reviewer": { "login": "priya-n", "name": "Priya N" } }, null]);
    pr["requests"] = json!({ "nodes": [{ "requestedReviewer": { "__typename": "User", "login": "kenji-m" } }] });
    for n in pr["timelineItems"]["nodes"].as_array_mut().unwrap() {
        if n["__typename"] == "IssueComment" {
            n["viewerCanUpdate"] = json!(true);
            n["viewerCanDelete"] = json!(true);
            n["reactionGroups"] = groups.clone();
        }
    }
    let first = pr.pointer_mut("/checkCommit/nodes/0/commit/statusCheckRollup/contexts/nodes/1").unwrap();
    first["databaseId"] = json!(11);
    first["checkSuite"]["workflowRun"]["databaseId"] = json!(1);
    data["repository"]["id"] = json!("R_1");
    data["repository"]["deleteBranchOnMerge"] = json!(true);
    data["repository"]["autoMergeAllowed"] = json!(true);
    data["repository"]["viewerPermission"] = json!("WRITE");
    let d = parse_detail(&data).unwrap();
    let meta = &d.body_meta;
    assert!(meta.can_update && meta.can_react && meta.edited && !meta.can_delete);
    let shown: Vec<(&str, u32, bool)> = meta.reactions.iter().map(|r| (r.content.emoji(), r.count, r.viewer)).collect();
    assert_eq!(shown, [("👍", 2, true), ("👀", 1, false)], "only those with people, in the picker's order");
    assert!(d.viewer_can_close && !d.viewer_can_reopen && d.viewer_can_push && d.delete_branch_on_merge);
    assert_eq!(d.repo_id, "R_1");
    assert_eq!(d.auto_merge, AutoMerge { allowed: true, enabled: Some(MergeMethod::Rebase), can_enable: false, can_disable: true });
    assert_eq!(d.merge_message(MergeMethod::Squash).map(|m| (m.title.as_str(), m.body.as_str())), Some(("Add fuzzy history palette (#418)", "* Rank history")));
    assert_eq!(d.merge_message(MergeMethod::Merge).map(|m| m.body.as_str()), Some(""));
    assert_eq!(d.merge_message(MergeMethod::Rebase), None);
    assert_eq!(d.suggested_reviewers.iter().map(|p| p.login.as_str()).collect::<Vec<_>>(), ["priya-n"]);
    assert_eq!(d.checks[0].run, Some(ActionsRun { run_id: 1, job_id: 11 }));
    assert_eq!(d.checks[1].run, None, "no ids: not an Actions job to re-run");
    let comment = d.timeline.iter().find_map(|i| if let TimelineItem::Comment(c) = i { Some(c) } else { None }).unwrap();
    assert!(comment.meta.can_update && comment.meta.can_delete && !comment.meta.edited);
    assert_eq!(comment.meta.reactions.len(), 2);
    let kenji = d.reviewers.iter().find(|r| r.who.login == "kenji-m").unwrap();
    assert!(kenji.requested);
    assert_eq!(kenji.handle, "kenji-m");
    let zoe = d.reviewers.iter().find(|r| r.who.login == "zoe-a").unwrap();
    assert!(!zoe.requested && zoe.handle == "zoe-a");
    // Fields an older answer lacks: nothing allowed, nothing shown.
    let plain = detail();
    assert_eq!(plain.body_meta, CommentMeta::default());
    assert_eq!(plain.auto_merge, AutoMerge::default());
    assert!(plain.checks.iter().all(|c| c.run.is_none()));
    assert_eq!([ReactionContent::ThumbsUp, ReactionContent::Heart].map(ReactionContent::emoji), ["👍", "❤️"]);
}

#[test]
fn missing_pull_request_is_not_found() {
    let data = json!({ "viewer": { "login": "you-dev" }, "repository": { "squashMergeAllowed": true, "pullRequest": null } });
    assert!(matches!(parse_detail(&data), Err(crate::Error::NotFound(_))));
}

fn entries(d: &PullRequestDetail) -> Vec<String> {
    d.timeline
        .iter()
        .map(|item| match item {
            TimelineItem::Commits { commits, .. } => format!("commits {}", commits.len()),
            TimelineItem::Review(r) => format!("review {}{} {:?}", r.author.login, if r.bot { " (bot)" } else { "" }, r.state),
            TimelineItem::Comment(c) => format!("comment {}{}", c.author.login, if c.bot { " (bot)" } else { "" }),
            TimelineItem::Thread(t) => format!("thread {}", t.comments.first().map_or("", |c| c.author.login.as_str())),
            TimelineItem::Gap(n) => format!("gap {n}"),
        })
        .collect()
}

/// Bots' comments and reviews, as GitHub sent them for public pull
/// requests (bodies cut, people's logins made up): every one is in the
/// timeline, marked as a bot's, its body whole.
#[test]
fn bot_comments_and_reviews_are_in_the_timeline() {
    let d = parse_detail(&fixture("pr-bots.json")).unwrap();
    assert_eq!(
        entries(&d),
        [
            "commits 1",
            "comment vs-code-issue-moderation (bot)",
            "review copilot-pull-request-reviewer (bot) Commented",
            "thread copilot-pull-request-reviewer",
            "commits 1",
            "comment chatgpt-codex-connector (bot)",
            "comment codecov (bot)",
            "comment coderabbitai (bot)",
            "comment github-actions (bot)",
        ]
    );
    let TimelineItem::Review(review) = &d.timeline[2] else { panic!() };
    assert!(review.body.contains("Changes recommended"));
    let TimelineItem::Thread(thread) = &d.timeline[3] else { panic!() };
    let bots: Vec<(&str, bool)> = thread.comments.iter().map(|c| (c.author.login.as_str(), c.bot)).collect();
    assert_eq!(bots[0], ("copilot-pull-request-reviewer", true));
    assert!(bots[1..].iter().all(|&(_, bot)| !bot), "people's replies are not bots': {bots:?}");
    for item in &d.timeline {
        if let TimelineItem::Comment(c) = item {
            assert!(c.body.len() > 200 && c.minimized.is_none() && !c.url.is_empty(), "{c:?}");
        }
    }
}

/// A deleted app's comment (no author) is the ghost's; a hidden one
/// says why, and is still there.
#[test]
fn deleted_and_hidden_comments_stay() {
    let mut data = fixture("pr-bots.json");
    let nodes = data.pointer_mut("/repository/pullRequest/timelineItems/nodes").unwrap().as_array_mut().unwrap();
    nodes[1]["author"] = Value::Null;
    nodes[4]["isMinimized"] = json!(true);
    nodes[4]["minimizedReason"] = json!("OFF_TOPIC");
    nodes[5]["isMinimized"] = json!(true);
    nodes[5]["minimizedReason"] = json!("outdated");
    let d = parse_detail(&data).unwrap();
    let comments: Vec<(&str, bool, Option<&str>)> = d
        .timeline
        .iter()
        .filter_map(|i| if let TimelineItem::Comment(c) = i { Some((c.author.login.as_str(), c.bot, c.minimized.as_deref())) } else { None })
        .collect();
    assert_eq!(comments[..3], [("ghost", false, None), ("chatgpt-codex-connector", true, Some("off topic")), ("codecov", true, Some("outdated"))]);
    assert_eq!(comments.len(), 5);
}

/// A pull request with 128 entries, a bot reviewing every push: the
/// first ones and the newest ones are read, the count between them is
/// a gap, and the last approval is there. Bots' empty reviews that
/// started threads are kept, those of their threads not read too.
#[test]
fn a_long_timeline_keeps_its_newest_entries() {
    let d = parse_detail(&fixture("pr-long.json")).unwrap();
    let e = entries(&d);
    assert_eq!(e.iter().filter(|s| s.starts_with("gap")).collect::<Vec<_>>(), ["gap 104"]);
    assert_eq!(e.last().map(String::as_str), Some("review dev-c Approved"));
    assert!(e.contains(&"review chatgpt-codex-connector (bot) Commented".to_string()), "{e:?}");
    // Its thread is past the hundred read: the review shows alone.
    let kept = e.iter().filter(|s| *s == "review github-actions (bot) Commented").count();
    assert_eq!(kept, 9, "{e:?}");
    let gap = e.iter().position(|s| s.starts_with("gap")).unwrap();
    assert!(e[..gap].contains(&"comment github-actions (bot)".to_string()));

    // A review whose only comment replies in a thread is left out, as
    // GitHub shows the reply in its thread.
    let mut data = fixture("pr-long.json");
    let recent = data.pointer_mut("/repository/pullRequest/recent/nodes").unwrap().as_array_mut().unwrap();
    let last_bot = recent.iter().rposition(|n| n["author"]["login"] == "github-actions").unwrap();
    recent[last_bot]["comments"]["nodes"][0]["replyTo"] = json!({ "id": "PRRC_1" });
    let e2 = entries(&parse_detail(&data).unwrap());
    assert_eq!(e2.iter().filter(|s| *s == "review github-actions (bot) Commented").count(), kept - 1);
}

/// When the first and last hundred overlap, the entries in both show
/// once and there is no gap.
#[test]
fn overlapping_pages_meet() {
    let mut data = fixture("pr-long.json");
    let pr = data.pointer_mut("/repository/pullRequest").unwrap();
    let head = pr["timelineItems"]["nodes"].as_array().unwrap().clone();
    let tail = pr["recent"]["nodes"].as_array().unwrap().clone();
    pr["recent"]["nodes"] = Value::Array(head[6..].iter().chain(&tail[..6]).cloned().collect());
    pr["timelineItems"]["totalCount"] = json!(18);
    let d = parse_detail(&data).unwrap();
    assert!(!d.timeline.iter().any(|i| matches!(i, TimelineItem::Gap(_))));
    let mut ids: Vec<&str> = d
        .timeline
        .iter()
        .filter_map(|i| match i {
            TimelineItem::Review(r) => Some(r.id.as_str()),
            TimelineItem::Comment(c) => Some(c.id.as_str()),
            _ => None,
        })
        .collect();
    let n = ids.len();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), n, "an entry in both pages shows once");
    let commits: usize = d.timeline.iter().map(|i| if let TimelineItem::Commits { commits, .. } = i { commits.len() } else { 0 }).sum();
    assert_eq!(commits, 10);
}

/// A page that says there is more, without the last entries (an
/// answer of an older shape): still a gap, of at least one.
#[test]
fn more_without_the_last_page_is_a_gap() {
    let mut data = fixture("pr-long.json");
    data.pointer_mut("/repository/pullRequest").unwrap().as_object_mut().unwrap().remove("recent");
    data["repository"]["pullRequest"]["timelineItems"].as_object_mut().unwrap().remove("totalCount");
    let e = entries(&parse_detail(&data).unwrap());
    assert!(e.contains(&"gap 1".to_string()), "{e:?}");
}
