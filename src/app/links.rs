use super::*;

pub(super) const LINK_WAIT: Duration = Duration::from_millis(300);

/// The directory relative paths at `point` of a pane's `term` are in: where
/// the command that printed them ran, else the shell's. `None` while they
/// come from another machine (ssh and the like run in the foreground, or
/// ran while they were printed): they are not paths on this disk.
pub(super) fn path_dir(
    blocks: &mut paths::Blocks,
    pty: &Pty,
    git: &GitInfo,
    term: &nyx_vt::Terminal,
    point: Point,
) -> Option<Option<PathBuf>> {
    if pty.live_shell_pid().is_some_and(git::foreground_remote) {
        blocks.saw_remote();
        return None;
    }
    match paths::base_at(blocks, term, point) {
        paths::Base::Remote => None,
        paths::Base::Dir(Some(dir)) => Some(Some(dir)),
        paths::Base::Dir(None) | paths::Base::Current => Some(pty.shell_cwd().or_else(|| git.cwd.clone())),
    }
}

pub(crate) fn openable_link(term: &nyx_vt::Terminal, point: Point) -> Option<nyx_vt::Link> {
    term.link_at(point)
        .filter(|l| ["http://", "https://", "mailto:"].iter().any(|s| l.uri.starts_with(s)))
}

/// The command that opens `url` in the default browser or mail client.
pub(crate) fn open_command(url: &str) -> Command {
    let mut cmd = Command::new("/usr/bin/open");
    cmd.arg(url);
    cmd
}

pub(super) fn open_link(url: &str) {
    // Held so the child cannot inherit a descriptor a pane being spawned
    // has not yet made close-on-exec.
    let spawned = {
        let _guard = nyx_pty::spawn_lock();
        open_command(url).spawn()
    };
    match spawned {
        // Reap it so it does not linger as a zombie.
        Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
        Err(err) => eprintln!("nyx: open {url}: {err}"),
    }
}
