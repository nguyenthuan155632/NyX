//! Finding gh, and finding which GitHub repository a checkout belongs to.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use crate::branch::{RemoteUrl, parse_remote_url};
use crate::error::Error;
use crate::run::records;

/// Folders gh is usually installed in, searched after `PATH`: an app
/// started from the Finder gets a minimal `PATH` without them.
const INSTALL_DIRS: &[&str] = &["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin"];

/// Finds the gh program: the first `gh` that `is_executable` accepts in the
/// folders of `path` (a `PATH` value), then in `/opt/homebrew/bin`,
/// `/usr/local/bin` and `/opt/local/bin`. Relative and empty `PATH` entries
/// are skipped, so the current folder never supplies a gh.
pub(crate) fn find_gh(path: Option<&OsStr>, is_executable: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let from_path = path.map(|p| std::env::split_paths(p).collect::<Vec<_>>()).unwrap_or_default();
    from_path.into_iter().chain(INSTALL_DIRS.iter().map(PathBuf::from)).filter(|dir| dir.is_absolute()).map(|dir| dir.join("gh")).find(|candidate| is_executable(candidate))
}

/// [`find_gh`] with this process's `PATH` and the file system.
pub(crate) fn locate_gh() -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    find_gh(std::env::var_os("PATH").as_deref(), |p| std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0))
}

/// One remote as configured: its name, URL, and gh's `gh-resolved` mark.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct RemoteConfig {
    pub name: String,
    pub url: Option<String>,
    pub resolved: Option<String>,
}

/// Parses `git config -z --get-regexp '^remote\..*\.(url|gh-resolved)$'`
/// output (`key\nvalue\0` records) into remotes, in the order seen; an error
/// when it broke off.
pub(crate) fn parse_remote_config(bytes: &[u8]) -> Result<Vec<RemoteConfig>, Error> {
    let mut remotes: Vec<RemoteConfig> = Vec::new();
    for rec in records(bytes)? {
        let rec = String::from_utf8_lossy(rec);
        let Some((key, value)) = rec.split_once('\n') else { continue };
        let Some(rest) = key.strip_prefix("remote.") else { continue };
        let (name, field) = match rest.rsplit_once('.') {
            Some((name, field)) if field == "url" || field == "gh-resolved" => (name, field),
            _ => continue,
        };
        let i = match remotes.iter().position(|r| r.name == name) {
            Some(i) => i,
            None => {
                remotes.push(RemoteConfig { name: name.to_string(), ..RemoteConfig::default() });
                remotes.len() - 1
            }
        };
        let value = Some(value.to_string());
        if field == "url" {
            // The first URL is the fetch URL; later ones are extra push URLs.
            remotes[i].url = remotes[i].url.take().or(value);
        } else {
            remotes[i].resolved = value;
        }
    }
    Ok(remotes)
}

/// The repository gh would use for a checkout, and the checkout's other
/// repositories on the same host (forks, usually: where branches are pushed).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Picked {
    pub url: RemoteUrl,
    /// `owner/name` of every GitHub remote on `url.host`, lower case,
    /// the picked one included.
    pub repos: Vec<String>,
}

/// The repository gh would use for a checkout with these remotes: a remote
/// marked `gh-resolved` (`base`, or an `owner/name` it resolved to) wins,
/// then `upstream`, `github`, `origin`, then the others in order.
///
/// Like gh, only remotes on a GitHub host count: `github_host` gets each
/// URL's host and the URL, and answers the GitHub host it stands for (the
/// host itself, or what an SSH alias resolves to) or `None`. Remotes whose
/// URL is not a hosted repository, or whose owner or name GitHub would not
/// accept (a GitLab subgroup), are skipped too, and the next one is tried.
/// `Err` holds the hosts of the remotes skipped for not being GitHub hosts.
pub(crate) fn pick_remote(remotes: &[RemoteConfig], github_host: &dyn Fn(&str, &str) -> Option<String>) -> Result<Picked, Vec<String>> {
    let rank = |r: &RemoteConfig| match (r.resolved.is_some(), r.name.as_str()) {
        (true, _) => 0,
        (_, "upstream") => 1,
        (_, "github") => 2,
        (_, "origin") => 3,
        _ => 4,
    };
    let mut other_hosts: Vec<String> = Vec::new();
    let mut found: Vec<(u8, RemoteUrl)> = Vec::new();
    for r in remotes {
        let Some(raw) = r.url.as_deref() else { continue };
        let Some(mut url) = parse_remote_url(raw) else { continue };
        match github_host(&url.host, raw) {
            Some(host) => url.host = host,
            None => {
                if !other_hosts.contains(&url.host) {
                    other_hosts.push(url.host.clone());
                }
                continue;
            }
        }
        if let Some((owner, name)) = r.resolved.as_deref().and_then(|v| v.split_once('/'))
            && !owner.is_empty()
            && !name.is_empty()
            && !name.contains('/')
        {
            url.owner = owner.to_string();
            url.repo = name.to_string();
        }
        if super::check_repo_part(&url.owner).is_ok() && super::check_repo_part(&url.repo).is_ok() {
            found.push((rank(r), url));
        }
    }
    // Stable: remotes of the same rank stay in the order seen.
    found.sort_by_key(|(rank, _)| *rank);
    let Some((_, url)) = found.first().cloned() else { return Err(other_hosts) };
    let mut repos: Vec<String> = Vec::new();
    for (_, u) in found.iter().filter(|(_, u)| u.host == url.host) {
        let key = format!("{}/{}", u.owner, u.repo).to_ascii_lowercase();
        if !repos.contains(&key) {
            repos.push(key);
        }
    }
    Ok(Picked { url, repos })
}

/// Whether gh takes `host` for a GitHub host: `github.com`, a GitHub
/// Enterprise Cloud host (`*.ghe.com`), or one of `extra` (the hosts gh is
/// signed in to).
pub(crate) fn is_github_host(host: &str, extra: &[String]) -> bool {
    host == "github.com" || host.ends_with(".ghe.com") || extra.iter().any(|h| h.eq_ignore_ascii_case(host))
}

/// The hosts in gh's `hosts.yml`: the top-level keys of the YAML map.
pub(crate) fn parse_gh_hosts(text: &str) -> Vec<String> {
    text.lines()
        .filter(|l| !l.starts_with([' ', '\t', '#', '-']))
        .filter_map(|l| l.trim_end().strip_suffix(':'))
        .map(|k| k.trim().trim_matches(['"', '\'']).to_ascii_lowercase())
        .filter(|k| !k.is_empty())
        .collect()
}

/// The hosts gh is signed in to, from its `hosts.yml` (in `GH_CONFIG_DIR`,
/// else `$XDG_CONFIG_HOME/gh`, else `~/.config/gh`), and `GH_HOST`.
pub(crate) fn gh_hosts() -> Vec<String> {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let dir = var("GH_CONFIG_DIR").or_else(|| var("XDG_CONFIG_HOME").map(|d| d.join("gh"))).or_else(|| var("HOME").map(|h| h.join(".config/gh")));
    let mut hosts = dir.and_then(|d| std::fs::read_to_string(d.join("hosts.yml")).ok()).map(|t| parse_gh_hosts(&t)).unwrap_or_default();
    if let Ok(h) = std::env::var("GH_HOST")
        && !h.is_empty()
    {
        hosts.push(h.to_ascii_lowercase());
    }
    hosts
}

/// A URL git reaches over SSH, where the host may be an alias from the
/// user's SSH configuration (`git@github-work:me/nyx.git`).
pub(crate) fn is_ssh_url(url: &str) -> bool {
    let url = url.trim();
    match url.split_once("://") {
        Some((scheme, _)) => scheme.eq_ignore_ascii_case("ssh") || scheme.eq_ignore_ascii_case("git+ssh"),
        None => true,
    }
}

/// The `hostname` line of `ssh -G` output, lower case.
pub(crate) fn parse_ssh_hostname(out: &[u8]) -> Option<String> {
    String::from_utf8_lossy(out).lines().find_map(|l| l.strip_prefix("hostname ")).map(|h| h.trim().to_ascii_lowercase()).filter(|h| !h.is_empty())
}

/// The real host behind an SSH alias, as gh finds it: `ssh -G <alias>`,
/// which only reads the SSH configuration and connects to nothing.
pub(crate) fn ssh_hostname(alias: &str) -> Option<String> {
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    if alias.is_empty() || alias.starts_with('-') || !alias.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')) {
        return None;
    }
    let mut cmd = Command::new("ssh");
    cmd.args(["-G", alias]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).process_group(0);
    let out = crate::run::run_process(&mut cmd, None, Some(std::time::Duration::from_secs(5)), Some(1 << 20), crate::run::Program::Ssh).ok()?;
    if !out.status.success() {
        return None;
    }
    parse_ssh_hostname(&out.stdout)
}

/// The GitHub host a remote URL's host stands for, as gh decides it: the
/// host when it is a GitHub host, else for an SSH URL what the alias
/// resolves to when that is one.
pub(crate) fn github_host(host: &str, url: &str, known: &[String], resolve: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    if is_github_host(host, known) {
        return Some(host.to_string());
    }
    if !is_ssh_url(url) {
        return None;
    }
    resolve(host).filter(|real| is_github_host(real, known))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    fn parse_remote_config(bytes: &[u8]) -> Vec<RemoteConfig> {
        super::parse_remote_config(bytes).unwrap()
    }

    #[test]
    fn gh_is_found_on_path_then_in_install_folders() {
        let path = OsString::from("relative/bin::/usr/bin:/Users/me/.local/bin");
        let found = |have: &'static [&'static str]| find_gh(Some(&path), |p: &Path| have.contains(&p.to_str().unwrap()));
        assert_eq!(found(&["/Users/me/.local/bin/gh", "/opt/homebrew/bin/gh"]), Some(PathBuf::from("/Users/me/.local/bin/gh")));
        assert_eq!(found(&["/opt/homebrew/bin/gh", "/usr/local/bin/gh"]), Some(PathBuf::from("/opt/homebrew/bin/gh")));
        assert_eq!(found(&["/usr/local/bin/gh"]), Some(PathBuf::from("/usr/local/bin/gh")));
        assert_eq!(found(&["relative/bin/gh", "gh"]), None, "relative entries are never searched");
        assert_eq!(find_gh(None, |p| p == Path::new("/opt/homebrew/bin/gh")), Some(PathBuf::from("/opt/homebrew/bin/gh")));
        assert_eq!(find_gh(None, |_| false), None);
    }

    fn config(records: &[(&str, &str)]) -> Vec<u8> {
        records.iter().flat_map(|(k, v)| format!("{k}\n{v}\0").into_bytes()).collect()
    }

    fn pick(remotes: &[RemoteConfig]) -> Option<String> {
        pick_remote(remotes, &|host, url| github_host(host, url, &["ghe.example.com".into()], &|alias| (alias == "github-work").then(|| "github.com".into()))).ok().map(|p| p.url.display())
    }

    #[test]
    fn remotes_are_ranked_like_gh() {
        let remotes = parse_remote_config(&config(&[
            ("remote.origin.url", "git@github.com:me/nyx.git"),
            ("remote.local.url", "../elsewhere"),
            ("remote.upstream.url", "https://github.com/nyx-term/nyx.git"),
            ("remote.upstream.url", "https://github.com/push-only/nyx.git"),
        ]));
        assert_eq!(remotes.len(), 3);
        assert_eq!(remotes[2].url.as_deref(), Some("https://github.com/nyx-term/nyx.git"));
        assert_eq!(pick(&remotes), Some("github.com/nyx-term/nyx".into()));
        let both = pick_remote(&remotes, &|h, _| Some(h.to_string())).unwrap();
        assert_eq!(both.repos, ["nyx-term/nyx", "me/nyx"], "the fork is known too");

        let only_origin = parse_remote_config(&config(&[("remote.local.url", "/srv/x"), ("remote.origin.url", "git@github.com:me/nyx.git")]));
        assert_eq!(pick(&only_origin), Some("github.com/me/nyx".into()));

        let resolved = parse_remote_config(&config(&[
            ("remote.upstream.url", "https://github.com/nyx-term/nyx.git"),
            ("remote.origin.url", "git@github.com:me/nyx.git"),
            ("remote.origin.gh-resolved", "base"),
        ]));
        assert_eq!(pick(&resolved), Some("github.com/me/nyx".into()));

        let renamed = parse_remote_config(&config(&[("remote.origin.url", "git@github.com:old/name.git"), ("remote.origin.gh-resolved", "new-owner/new-name")]));
        assert_eq!(pick(&renamed), Some("github.com/new-owner/new-name".into()));

        assert_eq!(pick(&parse_remote_config(&config(&[("remote.a.url", "../x")]))), None);
        assert_eq!(pick(&[]), None);
    }

    #[test]
    fn only_github_hosts_count() {
        // An `upstream` on GitLab does not hide a GitHub `origin`.
        let gitlab = parse_remote_config(&config(&[("remote.origin.url", "git@github.com:me/nyx.git"), ("remote.upstream.url", "git@gitlab.com:team/nyx.git")]));
        assert_eq!(pick(&gitlab), Some("github.com/me/nyx".into()));
        // Nor does one in a GitLab subgroup, which no GitHub name matches.
        let subgroup = parse_remote_config(&config(&[("remote.origin.url", "git@github.com:me/nyx.git"), ("remote.upstream.url", "git@github.com:grp/sub/nyx.git")]));
        assert_eq!(pick(&subgroup), Some("github.com/me/nyx".into()));
        // An SSH alias is resolved; the same name in an HTTPS URL is not one.
        let alias = parse_remote_config(&config(&[("remote.origin.url", "git@github-work:me/nyx.git")]));
        assert_eq!(pick(&alias), Some("github.com/me/nyx".into()));
        assert_eq!(pick(&parse_remote_config(&config(&[("remote.origin.url", "https://github-work/me/nyx.git")]))), None);
        // Enterprise hosts gh is signed in to, and GitHub Enterprise Cloud.
        assert_eq!(pick(&parse_remote_config(&config(&[("remote.origin.url", "https://ghe.example.com/team/nyx")]))), Some("ghe.example.com/team/nyx".into()));
        assert_eq!(pick(&parse_remote_config(&config(&[("remote.origin.url", "git@acme.ghe.com:team/nyx.git")]))), Some("acme.ghe.com/team/nyx".into()));
        // Only other hosts: they are named.
        let none = parse_remote_config(&config(&[("remote.origin.url", "git@gitlab.com:team/nyx.git"), ("remote.b.url", "https://bitbucket.org/t/n")]));
        assert_eq!(pick_remote(&none, &|h, u| github_host(h, u, &[], &|_| None)), Err(vec!["gitlab.com".to_string(), "bitbucket.org".to_string()]));
    }

    #[test]
    fn gh_hosts_and_ssh_output() {
        let yml = "github.com:\n    user: mona\n    git_protocol: ssh\n    users:\n        mona:\n# a comment:\n\"GHE.Example.com\":\n    user: m\n";
        assert_eq!(parse_gh_hosts(yml), ["github.com", "ghe.example.com"]);
        assert_eq!(parse_ssh_hostname(b"user git\nhostname github.com\nport 22\n"), Some("github.com".into()));
        assert_eq!(parse_ssh_hostname(b"port 22\n"), None);
        assert!(is_ssh_url("git@github-work:me/nyx.git") && is_ssh_url("ssh://git@h/a/b") && !is_ssh_url("https://h/a/b"));
        assert_eq!(ssh_hostname("-oProxyCommand=x"), None, "never an option");
    }

    #[test]
    fn remote_names_with_dots() {
        let remotes = parse_remote_config(&config(&[("remote.my.fork.url", "https://github.com/me/nyx"), ("remote.my.fork.pushurl", "x")]));
        assert_eq!(remotes, [RemoteConfig { name: "my.fork".into(), url: Some("https://github.com/me/nyx".into()), resolved: None }]);
    }
}
