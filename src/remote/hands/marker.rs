//! A NyX that is killed while a phone drags leaves the button of the mouse down, and
//! nothing else lets go of it. So a file says that one is down for as long as it is, and
//! the next NyX lets go of it.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use nyx_remote::{LookButton, LookMods};

use super::turn::Desk;
use super::{Point, Step};

/// After that the person has long clicked themselves, which lets go of it too.
const FRESH: Duration = Duration::from_secs(600);

/// The file, or none where nothing is really done.
#[derive(Default)]
pub struct Marker(Option<PathBuf>);

impl Marker {
    pub fn at(path: Option<PathBuf>) -> Self {
        Self(path)
    }

    /// Before `step` is done: one time too many lets go of nothing.
    pub fn before(&self, step: &Step) {
        if let (Some(path), Step::Down { button, .. }) = (&self.0, step) {
            let _ = fs::write(path, word(*button));
        }
    }

    pub fn after(&self, step: &Step) {
        if let (Some(path), Step::Up { .. }) = (&self.0, step) {
            let _ = fs::remove_file(path);
        }
    }
}

fn word(button: LookButton) -> &'static str {
    match button {
        LookButton::Left => "left",
        LookButton::Right => "right",
        LookButton::Middle => "middle",
    }
}

/// Lets go of the button that the file at `path` says is down, once, where the pointer is
/// `now`. Only when it is down indeed, and nobody would wonder: `may` is whether NyX has the
/// permission for it. Whether it did.
pub fn let_go(path: &Path, desk: &dyn Desk, may: bool, pointer: impl FnOnce() -> Point, now: SystemTime) -> bool {
    let Ok(says) = fs::read_to_string(path) else { return false };
    let since = fs::metadata(path).and_then(|file| file.modified());
    let _ = fs::remove_file(path);
    let fresh = since.is_ok_and(|since| now.duration_since(since).unwrap_or_default() < FRESH);
    let button = [LookButton::Left, LookButton::Right, LookButton::Middle].into_iter().find(|button| word(*button) == says.trim());
    let Some(button) = button.filter(|button| fresh && may && !desk.away() && desk.is_down(*button)) else { return false };
    let Ok(mut hand) = desk.hand() else { return false };
    hand(&Step::Up { at: pointer(), button, click: 1, mods: LookMods::NONE });
    true
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;

    use super::super::turn::Hands;
    use super::super::turn::tests::{List, all, drag};
    use super::*;

    struct File(PathBuf);

    impl File {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("nyx-held-{}-{name}", std::process::id()));
            let _ = fs::remove_file(&path);
            Self(path)
        }
    }

    impl Drop for File {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    #[test]
    fn the_file_is_there_exactly_while_a_button_is_down() {
        let file = File::new("while");
        let (path, list) = (file.0.clone(), List::default());
        let looks = List { looks: Some(std::sync::Arc::new(move || path.exists())), ..list.clone() };
        let hands = Hands::on(looks).with_marker(Marker::at(Some(file.0.clone())));
        hands.turn().unwrap().take(&all(&drag(0)), &[]).unwrap();
        let steps = list.seen.lock().unwrap().clone();
        let down = steps.iter().position(|step| matches!(step, Step::Down { .. })).unwrap();
        let there = list.there.lock().unwrap().clone();
        assert_eq!(there.iter().position(|there| *there), Some(down), "from before it goes down");
        assert!(there[down..].iter().all(|there| *there), "until after it went up");
        assert!(!file.0.exists());
    }

    #[test]
    fn the_next_nyx_lets_go_once_of_what_the_one_before_it_held() {
        let file = File::new("next");
        let list = List::default();
        let next = |may, late| let_go(&file.0, &list, may, || (3.0, 4.0), SystemTime::now() + late);
        assert!(!next(true, Duration::ZERO), "nothing was held");
        let marker = Marker::at(Some(file.0.clone()));
        let down = Step::Down { at: (9.0, 9.0), button: LookButton::Right, click: 1, mods: LookMods::NONE };
        marker.before(&down);
        assert!(next(true, Duration::ZERO) && !next(true, Duration::ZERO));
        assert_eq!(list.steps(), [Step::Up { at: (3.0, 4.0), button: LookButton::Right, click: 1, mods: LookMods::NONE }]);
        // Each of these has it left alone, for good.
        for why in ["permission", "old", "locked", "up", "word"] {
            marker.before(&down);
            list.away.store(why == "locked", Ordering::SeqCst);
            list.up.store(why == "up", Ordering::SeqCst);
            if why == "word" {
                fs::write(&file.0, "both").unwrap();
            }
            let late = if why == "old" { FRESH } else { Duration::ZERO };
            assert!(!next(why != "permission", late) && !file.0.exists(), "{why}");
        }
        assert_eq!(list.steps().len(), 1);
    }
}
