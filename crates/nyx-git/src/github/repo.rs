//! Who is signed in, and the repository's settings the panel needs: merge
//! methods, the default branch, required approvals.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::list::Person;
use super::raw::{RawActor, at};
use super::{GitHub, Invocation, Request, errors};
use crate::error::{Error, Result};

/// A way to merge a pull request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MergeMethod {
    /// All commits squashed into one on the base branch.
    Squash,
    /// A merge commit.
    Merge,
    /// The commits replayed onto the base branch.
    Rebase,
}

impl MergeMethod {
    /// The order of the merge box's choices.
    pub const ALL: [MergeMethod; 3] = [MergeMethod::Squash, MergeMethod::Merge, MergeMethod::Rebase];

    /// The button text: "Squash and merge", "Merge commit", "Rebase and
    /// merge".
    pub fn label(self) -> &'static str {
        match self {
            MergeMethod::Squash => "Squash and merge",
            MergeMethod::Merge => "Merge commit",
            MergeMethod::Rebase => "Rebase and merge",
        }
    }

    /// GitHub's name for it (`PullRequestMergeMethod`).
    pub(crate) fn graphql(self) -> &'static str {
        match self {
            MergeMethod::Squash => "SQUASH",
            MergeMethod::Merge => "MERGE",
            MergeMethod::Rebase => "REBASE",
        }
    }
}

/// The merge methods a repository allows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeMethods {
    /// Squash merging is allowed.
    pub squash: bool,
    /// Merge commits are allowed.
    pub merge: bool,
    /// Rebase merging is allowed.
    pub rebase: bool,
}

impl MergeMethods {
    /// Whether `method` is allowed.
    pub fn allows(&self, method: MergeMethod) -> bool {
        match method {
            MergeMethod::Squash => self.squash,
            MergeMethod::Merge => self.merge,
            MergeMethod::Rebase => self.rebase,
        }
    }
}

/// The signed-in account and the repository's settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepoInfo {
    /// The repository's node id (creating a pull request takes it).
    pub id: String,
    /// The account gh is signed in with.
    pub viewer: Person,
    /// `owner/name` as GitHub spells it (the remote may differ in case).
    pub name_with_owner: String,
    /// The repository's page.
    pub url: String,
    /// The default branch, such as `main`; `None` for an empty repository.
    pub default_branch: Option<String>,
    /// Allowed merge methods.
    pub merge_methods: MergeMethods,
    /// GitHub deletes head branches after a merge.
    pub delete_branch_on_merge: bool,
    /// Approvals the default branch's protection or ruleset requires, when
    /// the account may see that.
    pub required_approvals: Option<u32>,
    /// The account may push (write, maintain or admin permission).
    pub viewer_can_push: bool,
    /// The repository is archived: read-only.
    pub archived: bool,
    /// It is a fork; its parent's `owner/name`.
    pub parent: Option<String>,
}

const INFO_QUERY: &str = "query($owner: String!, $name: String!) {
  viewer { login name }
  repository(owner: $owner, name: $name) {
    id nameWithOwner url isArchived
    parent { nameWithOwner }
    squashMergeAllowed mergeCommitAllowed rebaseMergeAllowed deleteBranchOnMerge viewerPermission
    defaultBranchRef { name refUpdateRule { requiredApprovingReviewCount } }
  }
}";

pub(crate) fn info_request(owner: &str, name: &str) -> Request {
    Request::query(INFO_QUERY, json!({ "owner": owner, "name": name }))
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawInfo {
    id: String,
    name_with_owner: String,
    url: String,
    is_archived: bool,
    parent: Option<NameWithOwner>,
    squash_merge_allowed: bool,
    merge_commit_allowed: bool,
    rebase_merge_allowed: bool,
    delete_branch_on_merge: bool,
    viewer_permission: Option<String>,
    default_branch_ref: Option<RawBranchRef>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct NameWithOwner {
    name_with_owner: String,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct RawBranchRef {
    pub name: String,
    pub ref_update_rule: Option<RawRule>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct RawRule {
    pub required_approving_review_count: Option<u32>,
}

pub(crate) fn parse_info(data: &Value) -> Result<RepoInfo> {
    let viewer: RawActor = at(data, &["viewer"])?;
    let raw: RawInfo = at(data, &["repository"])?;
    let required_approvals = raw.default_branch_ref.as_ref().and_then(|b| b.ref_update_rule.as_ref()).and_then(|r| r.required_approving_review_count);
    Ok(RepoInfo {
        id: raw.id,
        viewer: Person::from_raw(Some(viewer)),
        name_with_owner: raw.name_with_owner,
        url: raw.url,
        default_branch: raw.default_branch_ref.map(|b| b.name).filter(|n| !n.is_empty()),
        merge_methods: MergeMethods { squash: raw.squash_merge_allowed, merge: raw.merge_commit_allowed, rebase: raw.rebase_merge_allowed },
        delete_branch_on_merge: raw.delete_branch_on_merge,
        required_approvals,
        viewer_can_push: matches!(raw.viewer_permission.as_deref(), Some("ADMIN" | "MAINTAIN" | "WRITE")),
        archived: raw.is_archived,
        parent: raw.parent.map(|p| p.name_with_owner).filter(|n| !n.is_empty()),
    })
}

/// The argv of the sign-in check: the active account for the host only,
/// as JSON (which never includes the token).
pub(crate) fn auth_args(host: &str) -> Vec<String> {
    ["auth", "status", "--hostname", host, "--active", "--json", "hosts"].map(String::from).to_vec()
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawAuth {
    state: String,
    active: bool,
    login: String,
    error: Option<String>,
}

/// Reads `gh auth status --json hosts`: the active account's login when its
/// token works, [`Error::NotSignedIn`] when the host has no account, and
/// the classified error (offline, bad credentials) when gh could not
/// confirm the token.
pub(crate) fn parse_auth(stdout: &[u8], host: &str) -> Result<String> {
    let body: Value = serde_json::from_slice(stdout).map_err(|_| Error::Other("gh sent an answer that is not JSON".into()))?;
    let accounts: Vec<RawAuth> = body.get("hosts").and_then(|h| h.get(host)).map(|a| serde_json::from_value(a.clone()).unwrap_or_default()).unwrap_or_default();
    let Some(account) = accounts.iter().find(|a| a.active).or(accounts.first()) else {
        return Err(Error::NotSignedIn(format!("Not signed in to {host} · run gh auth login")));
    };
    match account.state.as_str() {
        "success" if !account.login.is_empty() => Ok(account.login.clone()),
        "timeout" => Err(Error::Offline(format!("{host} did not answer"))),
        _ => match errors::classify(account.error.as_deref().unwrap_or("could not check the sign-in").as_bytes(), Some(1)) {
            // The message is the raw HTTP body; say it plainly.
            Error::Auth(_) => Err(Error::Auth(format!("GitHub refused the sign-in for {host} · run gh auth login"))),
            e => Err(e),
        },
    }
}

impl GitHub {
    /// The login gh is signed in with for this repository's host, after gh
    /// checked that its token still works. [`Error::NotSignedIn`] when no
    /// account is signed in there; [`Error::Auth`] when the token is
    /// refused; [`Error::Offline`] when GitHub cannot be reached.
    pub fn auth(&self) -> Result<String> {
        let out = self.run(Invocation { args: auth_args(&self.host), stdin: None }, self.read_timeout(), None)?;
        if out.status.success() {
            return parse_auth(&out.stdout, &self.host);
        }
        if String::from_utf8_lossy(&out.stderr).contains("unknown flag") {
            // gh before 2.67 has no --json here; ask GitHub who we are.
            let data = self.graphql(&Request::query("query { viewer { login } }", json!({})))?;
            return at::<RawActor>(&data, &["viewer"]).map(|v| v.login);
        }
        Err(errors::classify(&out.stderr, out.status.code()))
    }

    /// The signed-in account and the repository's settings, in one request.
    pub(crate) fn repo_info(&self) -> Result<RepoInfo> {
        parse_info(&self.graphql(&info_request(&self.owner, &self.name))?)
    }

    /// Who is signed in, with the repository's settings when GitHub gives
    /// them: [`GitHub::repo_info`] alone when it answers, since a query
    /// that works proves the token works and names its account. Only when
    /// it fails for another reason than the sign-in or the network (the
    /// repository cannot be seen, say) is [`GitHub::auth`] asked, which
    /// costs gh a round trip of its own.
    pub fn check(&self) -> Result<(String, Option<RepoInfo>)> {
        check_with(self.repo_info(), || self.auth())
    }
}

/// [`GitHub::check`] from the answer of `repo_info`, with `auth` to ask.
pub(crate) fn check_with(info: Result<RepoInfo>, auth: impl FnOnce() -> Result<String>) -> Result<(String, Option<RepoInfo>)> {
    match info {
        Ok(info) if !info.viewer.login.is_empty() => Ok((info.viewer.login.clone(), Some(info))),
        Ok(info) => auth().map(|login| (login, Some(info))),
        Err(e @ (Error::GhMissing | Error::NotSignedIn(_) | Error::Auth(_) | Error::Offline(_) | Error::TimedOut)) => Err(e),
        Err(_) => auth().map(|login| (login, None)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repo_settings() {
        let data = json!({
            "viewer": { "login": "you-dev", "name": "You Dev" },
            "repository": {
                "nameWithOwner": "nyx-term/nyx", "url": "https://github.com/nyx-term/nyx", "isArchived": false, "parent": null,
                "squashMergeAllowed": true, "mergeCommitAllowed": true, "rebaseMergeAllowed": false, "deleteBranchOnMerge": true,
                "viewerPermission": "WRITE",
                "defaultBranchRef": { "name": "main", "refUpdateRule": { "requiredApprovingReviewCount": 2 } }
            }
        });
        let info = parse_info(&data).unwrap();
        assert_eq!(info.viewer.display_name(), "You Dev");
        assert_eq!(info.default_branch.as_deref(), Some("main"));
        assert_eq!(info.merge_methods, MergeMethods { squash: true, merge: true, rebase: false });
        assert!(!info.merge_methods.allows(MergeMethod::Rebase));
        assert_eq!(info.required_approvals, Some(2));
        assert!(info.viewer_can_push && info.delete_branch_on_merge && !info.archived);
        assert_eq!(info.parent, None);

        // As a reader of a fork without protection rules.
        let data = json!({
            "viewer": { "login": "you-dev", "name": null },
            "repository": { "nameWithOwner": "you-dev/nyx", "url": "u", "isArchived": true, "parent": { "nameWithOwner": "nyx-term/nyx" },
                "squashMergeAllowed": true, "mergeCommitAllowed": false, "rebaseMergeAllowed": false, "deleteBranchOnMerge": false,
                "viewerPermission": "READ", "defaultBranchRef": { "name": "main", "refUpdateRule": null } }
        });
        let info = parse_info(&data).unwrap();
        assert_eq!(info.viewer.display_name(), "you-dev");
        assert_eq!((info.required_approvals, info.viewer_can_push, info.archived), (None, false, true));
        assert_eq!(info.parent.as_deref(), Some("nyx-term/nyx"));
        assert_eq!(info_request("nyx-term", "nyx").variables, json!({ "owner": "nyx-term", "name": "nyx" }));
    }

    /// The settings name who is signed in: `gh auth status` (a round trip
    /// of its own) is asked only when they cannot be read for another
    /// reason than the sign-in or the network.
    #[test]
    fn the_check_asks_auth_only_when_it_must() {
        let data = json!({ "viewer": { "login": "you-dev", "name": null }, "repository": { "nameWithOwner": "nyx-term/nyx", "url": "u" } });
        let info = || parse_info(&data);
        let never = || -> Result<String> { panic!("gh auth status was asked") };
        let (login, got) = check_with(info(), never).unwrap();
        assert_eq!((login.as_str(), got.map(|i| i.name_with_owner)), ("you-dev", Some("nyx-term/nyx".to_string())));
        for e in [Error::NotSignedIn("x".into()), Error::Auth("bad".into()), Error::Offline("down".into()), Error::TimedOut, Error::GhMissing] {
            assert_eq!(check_with(Err(e.clone()), never), Err(e));
        }
        let hidden = check_with(Err(Error::NotFound("Could not resolve to a Repository".into())), || Ok("you-dev".into()));
        assert_eq!(hidden, Ok(("you-dev".to_string(), None)));
        assert_eq!(check_with(Err(Error::Other("x".into())), || Err(Error::NotSignedIn("y".into()))), Err(Error::NotSignedIn("y".into())));
    }

    #[test]
    fn sign_in_states() {
        assert_eq!(auth_args("github.com"), ["auth", "status", "--hostname", "github.com", "--active", "--json", "hosts"]);
        // Shapes as gh 2.103 prints them (tokens are never in this output).
        let ok = br#"{"hosts":{"github.com":[{"state":"success","active":true,"host":"github.com","login":"you-dev","tokenSource":"keyring","scopes":"gist, read:org, repo, workflow","gitProtocol":"https"}]}}"#;
        assert_eq!(parse_auth(ok, "github.com"), Ok("you-dev".into()));
        assert!(matches!(parse_auth(br#"{"hosts":{}}"#, "github.com"), Err(Error::NotSignedIn(m)) if m.contains("github.com")));
        assert!(matches!(parse_auth(ok, "ghe.example.com"), Err(Error::NotSignedIn(_))));
        let bad = br#"{"hosts":{"github.com":[{"state":"error","error":"non-200 OK status code: 401 Unauthorized body: \"{\\r\\n  \\\"message\\\": \\\"Bad credentials\\\"}\"","active":true,"host":"github.com","login":"","tokenSource":"GH_TOKEN","gitProtocol":"https"}]}}"#;
        assert_eq!(parse_auth(bad, "github.com"), Err(Error::Auth("GitHub refused the sign-in for github.com · run gh auth login".into())));
        let offline = br#"{"hosts":{"github.com":[{"state":"error","error":"Post \"https://api.github.com/graphql\": dial tcp: lookup api.github.com: no such host","active":true,"host":"github.com","login":"","tokenSource":"keyring","gitProtocol":"https"}]}}"#;
        assert!(matches!(parse_auth(offline, "github.com"), Err(Error::Offline(_))));
        let timeout = br#"{"hosts":{"github.com":[{"state":"timeout","active":true,"host":"github.com","login":"you-dev"}]}}"#;
        assert!(matches!(parse_auth(timeout, "github.com"), Err(Error::Offline(_))));
        assert!(matches!(parse_auth(b"nope", "github.com"), Err(Error::Other(_))));
    }

    #[test]
    fn merge_methods() {
        assert_eq!(MergeMethod::ALL.map(MergeMethod::label), ["Squash and merge", "Merge commit", "Rebase and merge"]);
        assert_eq!(MergeMethod::ALL.map(MergeMethod::graphql), ["SQUASH", "MERGE", "REBASE"]);
    }
}
