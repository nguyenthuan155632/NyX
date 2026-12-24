use super::*;

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawGitActor {
    name: Option<String>,
    user: Option<RawActor>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawFullCommit {
    oid: String,
    message: String,
    committed_date: String,
    parents: Option<Nodes<Value>>,
    author: Option<RawGitActor>,
}

/// An author: a user, a bot (an app, such as `github-actions`), an
/// organization or a mannequin; `null` for a deleted account.
#[derive(Deserialize, Default)]
#[serde(default)]
struct RawAuthor {
    #[serde(rename = "__typename")]
    typename: String,
    login: String,
    name: Option<String>,
}

/// The person, and whether it is an app.
fn author(raw: Option<RawAuthor>) -> (Person, bool) {
    let bot = raw.as_ref().is_some_and(|a| a.typename == "Bot");
    (Person::from_raw(raw.map(|a| RawActor { login: a.login, name: a.name })), bot)
}

/// Why a comment is hidden on GitHub, in words ("off topic"), when it is.
fn minimized(is: bool, reason: Option<String>) -> Option<String> {
    is.then(|| reason.map(|r| r.to_lowercase().replace(['-', '_'], " ")).filter(|r| !r.trim().is_empty()).unwrap_or_else(|| "hidden".into()))
}

/// A reaction's count as GitHub sends it.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawReactionGroup {
    content: String,
    viewer_has_reacted: bool,
    reactors: Option<Nodes<Value>>,
}

/// The `Meta` fragment: what the viewer may do with a comment.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawMeta {
    last_edited_at: Option<String>,
    viewer_can_update: bool,
    viewer_can_delete: bool,
    viewer_can_react: bool,
    reaction_groups: Option<Vec<RawReactionGroup>>,
}

fn reactions(groups: Option<Vec<RawReactionGroup>>) -> Vec<Reaction> {
    let mut out: Vec<Reaction> = groups
        .unwrap_or_default()
        .into_iter()
        .filter_map(|g| {
            let count = g.reactors.map_or(0, |r| r.total_count);
            ReactionContent::from_raw(&g.content).filter(|_| count > 0).map(|content| Reaction { content, count, viewer: g.viewer_has_reacted })
        })
        .collect();
    out.sort_by_key(|r| ReactionContent::ALL.iter().position(|&c| c == r.content));
    out
}

impl RawMeta {
    fn meta(self) -> CommentMeta {
        CommentMeta {
            can_update: self.viewer_can_update,
            can_delete: self.viewer_can_delete,
            can_react: self.viewer_can_react,
            edited: self.last_edited_at.is_some_and(|t| !t.is_empty()),
            reactions: reactions(self.reaction_groups),
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawReviewComment {
    reply_to: Option<IdOnly>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawTimelineItem {
    #[serde(rename = "__typename")]
    typename: String,
    commit: Option<RawFullCommit>,
    id: String,
    state: String,
    body: String,
    submitted_at: Option<String>,
    created_at: Option<String>,
    url: String,
    is_minimized: bool,
    minimized_reason: Option<String>,
    author: Option<RawAuthor>,
    /// A review's first comment: whether it started a thread.
    comments: Option<Nodes<RawReviewComment>>,
    #[serde(flatten)]
    meta: RawMeta,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawThreadComment {
    id: String,
    body: String,
    created_at: String,
    state: String,
    diff_hunk: String,
    url: String,
    is_minimized: bool,
    minimized_reason: Option<String>,
    author: Option<RawAuthor>,
    pull_request_review: Option<IdOnly>,
    #[serde(flatten)]
    meta: RawMeta,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct IdOnly {
    id: String,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawThread {
    id: String,
    is_resolved: bool,
    is_outdated: bool,
    path: String,
    line: Option<u32>,
    original_line: Option<u32>,
    start_line: Option<u32>,
    diff_side: Option<String>,
    comments: Option<Nodes<RawThreadComment>>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawLabel {
    name: String,
    color: String,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawDetail {
    body: String,
    head_ref_oid: String,
    head_ref: Option<IdOnly>,
    base_ref: Option<RawBranchRef>,
    mergeable: String,
    merge_state_status: String,
    can_be_rebased: bool,
    labels: Option<Nodes<RawLabel>>,
    all_commits: Option<Nodes<RawCommitNode<RawFullCommit>>>,
    check_commit: Option<Nodes<RawCommitNode<RawCheckCommit>>>,
    timeline_items: Option<Nodes<RawTimelineItem>>,
    recent: Option<Nodes<RawTimelineItem>>,
    review_threads: Option<Nodes<RawThread>>,
    pending: Option<Nodes<RawPending>>,
    review_requests: Option<Nodes<RawRequest>>,
    latest_reviews: Option<Nodes<RawLatestReview>>,
    #[serde(flatten)]
    meta: RawMeta,
    viewer_can_close: bool,
    viewer_can_reopen: bool,
    viewer_can_enable_auto_merge: bool,
    viewer_can_disable_auto_merge: bool,
    auto_merge_request: Option<RawAutoMerge>,
    squash_title: Option<String>,
    squash_body: Option<String>,
    merge_title: Option<String>,
    merge_body: Option<String>,
    suggested_reviewers: Option<Vec<Option<RawSuggested>>>,
    requests: Option<Nodes<RawHandleRequest>>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawAutoMerge {
    merge_method: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawSuggested {
    reviewer: Option<RawActor>,
}

/// A review request with what GitHub takes to name its reviewer.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawHandleRequest {
    requested_reviewer: Option<RawHandle>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawHandle {
    #[serde(rename = "__typename")]
    typename: String,
    login: Option<String>,
    combined_slug: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawRepoMerge {
    id: String,
    squash_merge_allowed: bool,
    merge_commit_allowed: bool,
    rebase_merge_allowed: bool,
    delete_branch_on_merge: bool,
    auto_merge_allowed: bool,
    viewer_permission: Option<String>,
}

fn commit_from_raw(c: RawFullCommit) -> PrCommit {
    let author = match c.author {
        Some(RawGitActor { user: Some(user), .. }) if !user.login.is_empty() => Person::from_raw(Some(user)),
        Some(RawGitActor { name: Some(name), .. }) => Person { login: name.clone(), name: Some(name) },
        _ => Person::from_raw(None),
    };
    PrCommit {
        subject: c.message.lines().next().unwrap_or_default().to_string(),
        sha: c.oid,
        author,
        time: parse_time(&c.committed_date).unwrap_or(0),
        is_merge: c.parents.is_some_and(|p| p.total_count > 1),
    }
}

fn check_from_raw(c: super::raw::RawContext) -> Check {
    let state = context_state(&c);
    let first_line = |s: &Option<String>| s.as_deref().and_then(|t| t.lines().map(str::trim).find(|l| !l.is_empty())).map(String::from);
    let annotation = c.annotations.as_ref().and_then(|a| a.nodes.iter().flatten().next()).map(|a| a.message.clone());
    let summary = first_line(&annotation).or_else(|| first_line(&c.title)).or_else(|| first_line(&c.summary)).or_else(|| first_line(&c.description));
    let started_at = c.started_at.as_deref().or(c.created_at.as_deref()).and_then(parse_time);
    let completed_at = c.completed_at.as_deref().and_then(parse_time);
    let workflow = c.check_suite.as_ref().and_then(|s| s.workflow_run.as_ref().and_then(|w| w.workflow.as_ref()).and_then(|w| w.name.clone()).or_else(|| s.app.as_ref().and_then(|a| a.name.clone())));
    Check {
        name: context_name(&c),
        workflow,
        state,
        required: c.is_required.unwrap_or(false),
        duration: match (started_at, completed_at) {
            (Some(s), Some(e)) if e >= s => Some(e - s),
            _ => None,
        },
        started_at,
        completed_at,
        summary,
        run: match (c.check_suite.as_ref().and_then(|s| s.workflow_run.as_ref()).and_then(|w| w.database_id), c.database_id) {
            (Some(run_id), Some(job_id)) if c.typename == "CheckRun" => Some(ActionsRun { run_id, job_id }),
            _ => None,
        },
        url: c.details_url.or(c.target_url).filter(|u| !u.is_empty()),
    }
}

fn thread_from_raw(t: RawThread) -> ReviewThread {
    let raw_comments: Vec<RawThreadComment> = items(t.comments);
    let diff_hunk = raw_comments.first().map(|c| c.diff_hunk.clone()).unwrap_or_default();
    let review_id = raw_comments.first().and_then(|c| c.pull_request_review.as_ref()).map(|r| r.id.clone()).filter(|id| !id.is_empty());
    let context = parse_diff(diff_hunk.as_bytes(), DiffLimits::default())
        .files
        .into_iter()
        .next()
        .and_then(|f| f.hunks.into_iter().last())
        .map(|h| {
            let skip = h.lines.len().saturating_sub(THREAD_CONTEXT);
            h.lines.into_iter().skip(skip).collect()
        })
        .unwrap_or_default();
    ReviewThread {
        id: t.id,
        path: t.path,
        line: t.line,
        start_line: t.start_line,
        original_line: t.original_line,
        side: if t.diff_side.as_deref() == Some("LEFT") { Side::Left } else { Side::Right },
        resolved: t.is_resolved,
        outdated: t.is_outdated,
        comments: raw_comments
            .into_iter()
            .map(|c| {
                let (who, bot) = author(c.author);
                let minimized = minimized(c.is_minimized, c.minimized_reason);
                ThreadComment { id: c.id, author: who, body: c.body, created_at: parse_time(&c.created_at).unwrap_or(0), pending: c.state == "PENDING", url: c.url, bot, minimized, meta: c.meta.meta() }
            })
            .collect(),
        diff_hunk,
        context,
        review_id,
    }
}

/// Reviewers: who reviewed (latest review each, the author's own replies
/// left out), then who is asked and has not answered. Someone asked again
/// after reviewing shows as pending. `teams` are the `org/slug` of the
/// teams asked, for the requests GitHub takes back by that name.
pub(super) fn reviewers(requests: Vec<RawRequest>, reviews: Vec<RawLatestReview>, author: &str, teams: &[String]) -> Vec<Reviewer> {
    let mut out: Vec<Reviewer> = Vec::new();
    for r in reviews {
        let who = Person::from_raw(r.author);
        if who.login == author || r.state == "PENDING" || out.iter().any(|x| x.who.login == who.login) {
            continue;
        }
        let handle = who.login.clone();
        out.push(Reviewer { who, team: false, state: ReviewState::from_raw(&r.state), requested: false, handle });
    }
    for r in requests.into_iter().filter_map(|r| r.requested_reviewer) {
        let team = r.typename == "Team";
        let login = if team { r.slug.clone() } else { r.login.clone() }.unwrap_or_default();
        if login.is_empty() {
            continue;
        }
        let handle = match r.typename.as_str() {
            "User" => login.clone(),
            "Team" => teams.iter().find(|t| t.rsplit('/').next() == Some(login.as_str())).cloned().unwrap_or_default(),
            _ => String::new(),
        };
        match out.iter_mut().find(|x| x.who.login == login && x.team == team) {
            Some(existing) => {
                existing.state = ReviewState::Pending;
                existing.requested = true;
            }
            None => out.push(Reviewer { who: Person { login, name: r.name.filter(|n| !n.is_empty()) }, team, state: ReviewState::Pending, requested: true, handle }),
        }
    }
    out
}

/// The timeline: commits grouped by author while consecutive, reviews
/// followed by the threads they started, comments, bots' included; the
/// viewer's pending review is left out, and so is an empty "commented"
/// review with no thread of its own whose comments are all replies (GitHub
/// makes one for every reply in a thread, and shows the reply in its
/// thread). `head` is the first entries, `tail` the last ones not in
/// `head`, and `gap` how many between them were not read. Threads whose
/// review is not in the timeline come last, oldest first.
fn build_timeline(head: Vec<RawTimelineItem>, gap: u32, tail: Vec<RawTimelineItem>, threads: &[ReviewThread]) -> Vec<TimelineItem> {
    let mut out: Vec<TimelineItem> = Vec::new();
    let mut placed = vec![false; threads.len()];
    // `None` is the place of the gap.
    for item in head.into_iter().map(Some).chain(std::iter::once(None)).chain(tail.into_iter().map(Some)) {
        let Some(item) = item else {
            if gap > 0 {
                out.push(TimelineItem::Gap(gap));
            }
            continue;
        };
        match item.typename.as_str() {
            "PullRequestCommit" => {
                let Some(commit) = item.commit else { continue };
                let commit = commit_from_raw(commit);
                match out.last_mut() {
                    Some(TimelineItem::Commits { author, commits }) if *author == commit.author => commits.push(commit),
                    _ => out.push(TimelineItem::Commits { author: commit.author.clone(), commits: vec![commit] }),
                }
            }
            "PullRequestReview" => {
                if item.state == "PENDING" {
                    continue;
                }
                let mine: Vec<usize> = threads.iter().enumerate().filter(|(i, t)| !placed[*i] && t.review_id.as_deref() == Some(item.id.as_str())).map(|(i, _)| i).collect();
                // It started a thread that is not among those read (past
                // the first 100): it is shown, as GitHub shows it.
                let starts_thread = item.comments.as_ref().is_some_and(|c| c.total_count > 0 && c.nodes.first().is_some_and(|n| n.as_ref().is_some_and(|n| n.reply_to.is_none())));
                if item.state == "COMMENTED" && item.body.trim().is_empty() && mine.is_empty() && !starts_thread {
                    continue;
                }
                let time = item.submitted_at.as_deref().or(item.created_at.as_deref()).and_then(parse_time).unwrap_or(0);
                let (who, bot) = author(item.author);
                let minimized = minimized(item.is_minimized, item.minimized_reason);
                let meta = item.meta.meta();
                out.push(TimelineItem::Review(Review { id: item.id, author: who, state: ReviewState::from_raw(&item.state), body: item.body, submitted_at: time, bot, minimized, meta, url: item.url }));
                for i in mine {
                    placed[i] = true;
                    out.push(TimelineItem::Thread(threads[i].clone()));
                }
            }
            "IssueComment" => {
                let (who, bot) = author(item.author);
                out.push(TimelineItem::Comment(PrComment {
                    id: item.id,
                    author: who,
                    body: item.body,
                    created_at: item.created_at.as_deref().and_then(parse_time).unwrap_or(0),
                    url: item.url,
                    bot,
                    minimized: minimized(item.is_minimized, item.minimized_reason),
                    meta: item.meta.meta(),
                }));
            }
            _ => {}
        }
    }
    let mut rest: Vec<&ReviewThread> = threads.iter().enumerate().filter(|(i, t)| !placed[*i] && !t.pending()).map(|(_, t)| t).collect();
    rest.sort_by_key(|t| t.created_at());
    out.extend(rest.into_iter().cloned().map(TimelineItem::Thread));
    out
}

fn check_rank(state: CheckState) -> u8 {
    match state {
        CheckState::Failed => 0,
        CheckState::Pending => 1,
        CheckState::Passed => 2,
        CheckState::Skipped => 3,
        CheckState::Cancelled => 4,
    }
}

pub(crate) fn parse_detail(data: &Value) -> Result<PullRequestDetail> {
    let viewer = data.pointer("/viewer/login").and_then(Value::as_str).unwrap_or_default().to_string();
    let repo: RawRepoMerge = at(data, &["repository"])?;
    let raw_pr: RawPr = at(data, &["repository", "pullRequest"])?;
    let raw: RawDetail = at(data, &["repository", "pullRequest"])?;
    let summary = pr_from_raw(raw_pr, &viewer).ok_or_else(|| crate::Error::NotFound("GitHub sent no pull request".into()))?;

    let commits_conn = raw.all_commits;
    let commit_count = commits_conn.as_ref().map_or(0, |c| c.total_count);
    let commits: Vec<PrCommit> = commits_conn.map(|c| c.items().map(|n| commit_from_raw(n.commit)).collect()).unwrap_or_default();

    let contexts = raw.check_commit.and_then(|c| c.items().last()).and_then(|n| n.commit.status_check_rollup).and_then(|r| r.contexts);
    // Of several runs of one check, the latest decides, as on GitHub.
    let mut checks: Vec<Check> = contexts.map(|c| latest_runs(c.nodes.into_iter().flatten().collect()).into_iter().map(check_from_raw).collect()).unwrap_or_default();
    checks.sort_by(|a, b| check_rank(a.state).cmp(&check_rank(b.state)).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));

    let teams: Vec<String> = items(raw.requests).into_iter().filter_map(|r| r.requested_reviewer).filter(|r| r.typename == "Team").filter_map(|r| r.combined_slug).collect();
    let threads: Vec<ReviewThread> = items(raw.review_threads).into_iter().map(thread_from_raw).collect();
    // The first 100 entries and the last 100: on a long pull request (a
    // bot reviewing every push fills it fast) the newest are the ones read
    // most, and what lies between them is counted.
    let first = raw.timeline_items;
    let more = first.as_ref().is_some_and(|t| t.page_info.as_ref().is_some_and(|p| p.has_next_page));
    let count = first.as_ref().map_or(0, |t| t.total_count) as usize;
    let head: Vec<RawTimelineItem> = items(first);
    let tail: Vec<RawTimelineItem> = if more {
        let seen: std::collections::HashSet<String> = head.iter().map(|i| i.id.clone()).filter(|id| !id.is_empty()).collect();
        items(raw.recent).into_iter().filter(|i| i.id.is_empty() || !seen.contains(&i.id)).collect()
    } else {
        Vec::new()
    };
    // Unknown how many when only the first page came: at least one.
    let gap = if more { count.saturating_sub(head.len() + tail.len()).max(usize::from(tail.is_empty())) as u32 } else { 0 };
    let timeline = build_timeline(head, gap, tail, &threads);

    Ok(PullRequestDetail {
        body: raw.body,
        head_sha: raw.head_ref_oid,
        head_ref_id: raw.head_ref.map(|r| r.id).filter(|id| !id.is_empty() && !summary.from_fork),
        commits,
        commit_count,
        checks,
        reviewers: reviewers(items(raw.review_requests), items(raw.latest_reviews), &summary.author.login, &teams),
        labels: items(raw.labels).into_iter().map(|l| Label { name: l.name, color: l.color }).collect(),
        timeline,
        threads,
        mergeable: match raw.mergeable.as_str() {
            "MERGEABLE" => Mergeable::Mergeable,
            "CONFLICTING" => Mergeable::Conflicting,
            _ => Mergeable::Unknown,
        },
        merge_state: match raw.merge_state_status.as_str() {
            "CLEAN" => MergeState::Clean,
            "BLOCKED" => MergeState::Blocked,
            "BEHIND" => MergeState::Behind,
            "DIRTY" => MergeState::Dirty,
            "UNSTABLE" => MergeState::Unstable,
            "HAS_HOOKS" => MergeState::HasHooks,
            "DRAFT" => MergeState::Draft,
            _ => MergeState::Unknown,
        },
        can_be_rebased: raw.can_be_rebased,
        merge_methods: MergeMethods { squash: repo.squash_merge_allowed, merge: repo.merge_commit_allowed, rebase: repo.rebase_merge_allowed },
        required_approvals: raw.base_ref.and_then(|b| b.ref_update_rule).and_then(|r| r.required_approving_review_count),
        pending_review: items(raw.pending).into_iter().next().map(PendingReview::from_raw),
        viewer,
        body_meta: raw.meta.meta(),
        viewer_can_close: raw.viewer_can_close,
        viewer_can_reopen: raw.viewer_can_reopen,
        repo_id: repo.id,
        viewer_can_push: matches!(repo.viewer_permission.as_deref(), Some("ADMIN" | "MAINTAIN" | "WRITE")),
        viewer_can_triage: matches!(repo.viewer_permission.as_deref(), Some("ADMIN" | "MAINTAIN" | "WRITE" | "TRIAGE")),
        delete_branch_on_merge: repo.delete_branch_on_merge,
        auto_merge: AutoMerge {
            allowed: repo.auto_merge_allowed,
            enabled: raw.auto_merge_request.map(|a| match a.merge_method.as_str() {
                "MERGE" => MergeMethod::Merge,
                "REBASE" => MergeMethod::Rebase,
                _ => MergeMethod::Squash,
            }),
            can_enable: raw.viewer_can_enable_auto_merge,
            can_disable: raw.viewer_can_disable_auto_merge,
        },
        squash_message: MergeMessage { title: raw.squash_title.unwrap_or_default(), body: raw.squash_body.unwrap_or_default() },
        merge_message: MergeMessage { title: raw.merge_title.unwrap_or_default(), body: raw.merge_body.unwrap_or_default() },
        suggested_reviewers: raw.suggested_reviewers.unwrap_or_default().into_iter().flatten().filter_map(|s| s.reviewer).map(|r| Person::from_raw(Some(r))).filter(|p| !p.login.is_empty()).collect(),
        summary,
    })
}
