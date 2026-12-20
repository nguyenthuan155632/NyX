//! Finding gh, and finding which GitHub repository a checkout belongs to.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use crate::branch::{RemoteUrl, parse_remote_url};

/// Folders gh is usually installed in, searched after `PATH`: an app
/// started from the Finder gets a minimal `PATH` without them.
const INSTALL_DIRS: &[&str] = &["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin"];

/// Finds the gh program: the first `gh` that `is_executable` accepts in the
/// folders of `path` (a `PATH` value), then in `/opt/homebrew/bin`,
/// `/usr/local/bin` and `/opt/local/bin`. Relative and empty `PATH` entries
/// are skipped, so the current folder never supplies a gh.
pub fn find_gh(path: Option<&OsStr>, is_executable: impl Fn(&Path) -> bool) -> Option<PathBuf> {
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
/// output (`key\nvalue\0` records) into remotes, in the order seen.
pub(crate) fn parse_remote_config(bytes: &[u8]) -> Vec<RemoteConfig> {
    let mut remotes: Vec<RemoteConfig> = Vec::new();
    for rec in bytes.split(|&b| b == 0) {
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
    remotes
}

/// The repository gh would use for a checkout with these remotes: a remote
/// marked `gh-resolved` (`base`, or an `owner/name` it resolved to) wins,
/// then `upstream`, `github`, `origin`, then the others in order. Remotes
/// whose URL is not a hosted repository are skipped.
pub(crate) fn pick_remote(remotes: &[RemoteConfig]) -> Option<RemoteUrl> {
    let rank = |r: &RemoteConfig| match (r.resolved.is_some(), r.name.as_str()) {
        (true, _) => 0,
        (_, "upstream") => 1,
        (_, "github") => 2,
        (_, "origin") => 3,
        _ => 4,
    };
    let mut ordered: Vec<&RemoteConfig> = remotes.iter().collect();
    ordered.sort_by_key(|r| rank(r));
    ordered.into_iter().find_map(|r| {
        let mut url = parse_remote_url(r.url.as_deref()?)?;
        if let Some((owner, name)) = r.resolved.as_deref().and_then(|v| v.split_once('/'))
            && !owner.is_empty()
            && !name.is_empty()
            && !name.contains('/')
        {
            url.owner = owner.to_string();
            url.repo = name.to_string();
        }
        Some(url)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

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
        assert_eq!(pick_remote(&remotes).map(|u| u.display()), Some("github.com/nyx-term/nyx".into()));

        let only_origin = parse_remote_config(&config(&[("remote.local.url", "/srv/x"), ("remote.origin.url", "git@github.com:me/nyx.git")]));
        assert_eq!(pick_remote(&only_origin).map(|u| u.display()), Some("github.com/me/nyx".into()));

        let resolved = parse_remote_config(&config(&[
            ("remote.upstream.url", "https://github.com/nyx-term/nyx.git"),
            ("remote.origin.url", "git@github.com:me/nyx.git"),
            ("remote.origin.gh-resolved", "base"),
        ]));
        assert_eq!(pick_remote(&resolved).map(|u| u.display()), Some("github.com/me/nyx".into()));

        let renamed = parse_remote_config(&config(&[("remote.origin.url", "git@github.com:old/name.git"), ("remote.origin.gh-resolved", "new-owner/new-name")]));
        assert_eq!(pick_remote(&renamed).map(|u| u.display()), Some("github.com/new-owner/new-name".into()));

        assert_eq!(pick_remote(&parse_remote_config(&config(&[("remote.a.url", "../x")]))), None);
        assert_eq!(pick_remote(&[]), None);
    }

    #[test]
    fn remote_names_with_dots() {
        let remotes = parse_remote_config(&config(&[("remote.my.fork.url", "https://github.com/me/nyx"), ("remote.my.fork.pushurl", "x")]));
        assert_eq!(remotes, [RemoteConfig { name: "my.fork".into(), url: Some("https://github.com/me/nyx".into()), resolved: None }]);
    }
}
