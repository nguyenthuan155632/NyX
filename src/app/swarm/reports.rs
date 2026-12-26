//! What a helper reports of its own task (see `swarm::report`), and the
//! pictures it keeps with that. Those are taken only when it asks for one, and
//! are in a folder of their run, which goes after a week.

use std::os::unix::fs::DirBuilderExt;
use std::time::SystemTime;

use super::*;
use crate::webpictures::{Of, Order as Picture};

/// How long the pictures of a run are kept.
const KEPT: Duration = Duration::from_secs(7 * 24 * 3600);
/// The folder of all of them in NyX's own.
const FOLDER: &str = "swarm";

/// A picture that is on its way.
pub(crate) struct Shot {
    session: SessionId,
    file: PathBuf,
    /// How its helper wants to hear of it.
    json: bool,
}

/// By the ticket of who asked for it.
pub(crate) type Shots = HashMap<u64, Shot>;

impl App {
    /// The answer to a `report` of `session`, or to `brief`.
    pub(super) fn report(&mut self, session: SessionId, report: &Report, now: Instant) -> Result<Reply, String> {
        match report {
            Report::Brief => Ok(self.swarm.brief(session)),
            _ if let Some(late) = self.swarm.too_late(session) => Ok(late),
            Report::Finish { blocked } => {
                let ended = self.swarm.outcome(session, blocked.clone()).ok_or("unknown session")?;
                let waited = self.ends(session, ended, now).unwrap_or_default();
                Ok(self.swarm.ended(session, waited))
            }
            report => {
                let viewport = self.size_of(session);
                self.swarm.takes(session, report, viewport)
            }
        }
    }

    /// Takes a picture of the page of `session` to keep it as evidence. What is
    /// answered: as for any command of the page.
    pub(super) fn report_shot(&mut self, web: &instance::Web, session: SessionId, json: bool) -> Result<String, String> {
        if let Some(late) = self.swarm.too_late(session) {
            return Ok(late.print(json));
        }
        let member = self.swarm.live(session)?;
        let page = self.swarm.page(session).ok_or("no page yet: run nyx web --session HANDLE open URL first")?;
        self.swarm.has_room(session)?;
        let folder = self.shots_folder(member.run).map_err(|why| format!("NyX could not make a folder for the picture: {why}"))?;
        self.shots_made += 1;
        let file = folder.join(format!("{}-{}-{}.png", member.task, member.attempt, self.shots_made));
        let command = browsing::Command::Picture(file.clone(), Picture { of: Of::Small, marks: false });
        let name = format!("{} · {}", self.agent_in(web.pane)?, member.task);
        let shot = Shot { session, file, json };
        let from = Asker { terminal: web.pane, session: Some(session) };
        let said = self.run_command(page, from, &name, command, web.timing.timeout);
        Ok(match said.strip_prefix("pending ").and_then(|ticket| ticket.parse().ok()) {
            Some(ticket) => {
                self.shots.insert(ticket, shot);
                said
            }
            None => self.shot_over(shot, said),
        })
    }

    /// The command that took `shot` is answered as `said`: what its helper is
    /// told. A picture that is not kept leaves no file.
    pub(in crate::app) fn shot_over(&mut self, shot: Shot, said: String) -> String {
        let size = std::fs::metadata(&shot.file).map(|m| m.len());
        let kept = match size {
            Ok(bytes) if said.starts_with("ok") => {
                let viewport = self.size_of(shot.session);
                self.swarm.pictured(shot.session, shot.file.clone(), bytes, viewport)
            }
            _ if said.starts_with("ok") => Err("the picture could not be written".into()),
            _ => {
                let _ = std::fs::remove_file(&shot.file);
                return Reply::not_done(said).print(shot.json);
            }
        };
        let reply = kept.map(|member| Reply::pictured(&member, &shot.file)).unwrap_or_else(|why| {
            let _ = std::fs::remove_file(&shot.file);
            Reply::error(why)
        });
        reply.print(shot.json)
    }

    /// Forgets the pictures nobody asks about any more.
    pub(super) fn forget_shots(&mut self) {
        let tickets = &self.tickets;
        self.shots.retain(|&ticket, shot| {
            let waits = tickets.waits(ticket);
            if !waits {
                let _ = std::fs::remove_file(&shot.file);
            }
            waits
        });
    }

    /// How large the page of `session` is now, in its own px.
    pub(super) fn size_of(&self, session: SessionId) -> Option<swarm::Size> {
        let page = self.swarm.page(session)?;
        let zoom = self.web(page)?.zoom;
        let (w, h) = self.browsers.get(&page)?.size();
        Some(((w / zoom).round() as u32, (h / zoom).round() as u32)).filter(|(w, h)| *w > 0 && *h > 0)
    }

    /// The folder for the pictures of `run`, which nobody else on this Mac can
    /// look into. Those that are too old go when a run makes its own.
    fn shots_folder(&mut self, run: RunId) -> std::io::Result<PathBuf> {
        let all = instance::state_dir().ok_or(std::io::ErrorKind::NotFound)?.join(FOLDER);
        let started = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |t| t.as_secs());
        let mine = *self.shots_since.get_or_insert(started);
        let folder = all.join(format!("{mine}-{run}"));
        if !folder.exists() {
            forget_old(&all, SystemTime::now());
            std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&folder)?;
        }
        Ok(folder)
    }
}

/// Removes the folders in `all` that are older than `KEPT`. Only what a run
/// made has such a name.
fn forget_old(all: &Path, now: SystemTime) {
    let of_a_run = |name: &str| name.split_once("-run_").is_some_and(|(at, run)| [at, run].iter().all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())));
    for entry in std::fs::read_dir(all).into_iter().flatten().flatten() {
        let old = entry.metadata().is_ok_and(|m| m.is_dir() && m.modified().is_ok_and(|at| now.duration_since(at).is_ok_and(|age| age > KEPT)));
        if old && entry.file_name().to_str().is_some_and(of_a_run) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_old_folders_of_runs_go() {
        let all = std::env::temp_dir().join(format!("nyx-swarm-shots-{}", std::process::id()));
        for name in ["1790000000-run_3", "notes", "x-run_3", "1790000000-run_"] {
            std::fs::create_dir_all(all.join(name)).unwrap();
        }
        let left = || {
            let mut names: Vec<String> = std::fs::read_dir(&all).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
            names.sort();
            names
        };
        forget_old(&all, SystemTime::now());
        assert_eq!(left().len(), 4);
        forget_old(&all, SystemTime::now() + KEPT + Duration::from_secs(60));
        assert_eq!(left(), ["1790000000-run_", "notes", "x-run_3"]);
        std::fs::remove_dir_all(&all).unwrap();
    }
}
