use std::os::unix::fs::{PermissionsExt, symlink};
use std::sync::Mutex;

use nyx_remote::{NewSession, SessionFolder, SessionOptions};

use super::looking::{Looking, SLOW};
use super::*;
use crate::remote::choices::{Choices, FILE};
use crate::remote::sessions::{FOLDERS, Open, options, wanted};

/// A disk with a home `me` on it, and `else` beside it.
struct Disk(PathBuf);

impl Disk {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("nyx-workspaces-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        for folder in ["me/work/shop/.git", "me/work/shop/web", "me/work/Blog", "me/work/.cache", "else/theirs"] {
            std::fs::create_dir_all(path.join(folder)).unwrap();
        }
        // As the system calls it, which is what NyX keeps.
        Self(path.canonicalize().unwrap())
    }

    fn home(&self) -> PathBuf {
        self.0.join("me")
    }

    fn work(&self) -> PathBuf {
        self.home().join("work")
    }

    fn make(&self, folder: &str) {
        std::fs::create_dir_all(self.0.join(folder)).unwrap();
    }

    fn open(&self, folders: &[&str], parents: &[(&str, bool)]) -> Open {
        let parents = parents.iter().map(|(path, phone)| Parent { path: self.0.join(path), phone: *phone }).collect();
        Open { folders: folders.iter().map(|folder| self.0.join(folder)).collect(), parents, home: self.home(), ..Open::default() }
    }

    /// A link to an app that keeps what phones add, and has `config` in its config file.
    fn link(&self, config: &[&str]) -> Link {
        let config: Vec<PathBuf> = config.iter().map(|path| self.0.join(path)).collect();
        let (choices, home) = (Mutex::new(Choices::load(self.0.join(FILE), 0, &config)), self.home());
        Link::new(move |event| {
            let mut choices = choices.lock().unwrap();
            match event {
                Event::Open(reply) => drop(reply.try_send(Open { parents: merged(&config, choices.parents()), home: home.clone(), ..Open::default() })),
                Event::WorkspaceAdd { path, reply, .. } => drop(reply.try_send(choices.add_parent(path))),
                Event::WorkspaceRemove { workspace, reply, .. } => drop(reply.try_send(choices.remove_parent(&workspace))),
                _ => panic!("nothing else is asked"),
            }
            true
        })
    }
}

impl Drop for Disk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn shell(folder: &Path) -> NewSession {
    NewSession { window: 1, folder: id(folder), program: "shell".into(), ..NewSession::default() }
}

fn names(options: &SessionOptions) -> Vec<&str> {
    options.folders.iter().map(|folder| folder.label.rsplit('/').next().unwrap()).collect()
}

fn listed(all: &Workspaces) -> Vec<(&str, Option<u32>)> {
    all.parents.iter().map(|parent| (parent.label.rsplit('/').next().unwrap(), parent.folders)).collect()
}

#[test]
fn what_is_typed_becomes_a_whole_path() {
    let home = Path::new("/Users/me");
    for (typed, path) in [
        ("~", "/Users/me"),
        ("~/", "/Users/me"),
        (" ~/workspaces/ \n", "/Users/me/workspaces"),
        ("~//a/./b", "/Users/me/a/b"),
        ("~/a/../b", "/Users/me/b"),
        ("/Users/me/a", "/Users/me/a"),
        ("/Volumes/Work", "/Volumes/Work"),
        ("~/wo\u{0}rk\u{1b}\u{200b}s\u{7f}", "/Users/me/works"),
        ("~/a\n/b", "/Users/me/a/b"),
        ("~/Dự án", "/Users/me/Dự án"),
    ] {
        assert_eq!(asked(typed, home), Ok(path.into()), "{typed:?}");
    }
}

#[test]
fn what_leads_out_of_the_home_folder_is_refused_before_the_disk_is_asked() {
    let home = Path::new("/Users/me");
    for outside in ["/", "//", "/..", "/Users", "/Users/meg", "/Users/you/x", "~/..", "~/../you", "~/a/../../../etc", "/etc", "/private/var", "/Volumes", "/Volumes/", "/Volumes/..", "/Volumes/Work/../..", "/volumes/Work"] {
        assert_eq!(asked(outside, home), Err(OUTSIDE.into()), "{outside:?}");
    }
    for part in ["work", "./work", "../work", "~you/work", "$HOME/work", "file:///Users/me", "C:\\work"] {
        assert_eq!(asked(part, home), Err(WHOLE.into()), "{part:?}");
    }
    for nothing in ["", "  \n", "\u{1}\u{200b}"] {
        assert_eq!(asked(nothing, home), Err(EMPTY.into()));
    }
    // A Mac on which nobody has a home gives nothing away for it.
    assert!(asked("/etc", Path::new("/")).is_err() && asked("~/etc", Path::new("")).is_err());
}

#[test]
fn a_phone_adds_a_folder_and_takes_it_out_again() {
    let disk = Disk::new("add");
    let link = disk.link(&["else"]);
    assert_eq!(listed(&link.workspaces_now().unwrap()), [("else", Some(1))]);
    let all = link.add_workspace(" ~/work/ ").unwrap();
    assert_eq!(listed(&all), [("else", Some(1)), ("work", Some(2))]);
    assert_eq!(all.parents.iter().map(|parent| parent.from).collect::<Vec<_>>(), [WorkspaceFrom::Config, WorkspaceFrom::Phone]);
    // It is there after a restart too.
    let link = disk.link(&["else"]);
    assert_eq!(link.workspaces_now().unwrap(), all);
    assert_eq!(listed(&link.remove_workspace(&all.parents[1].id).unwrap()), [("else", Some(1))]);
    for id in [all.parents[1].id.as_str(), "", "../work"] {
        assert_eq!(link.remove_workspace(id), Err(GONE.into()));
    }
}

#[test]
fn what_is_no_folder_of_the_person_is_not_added() {
    let disk = Disk::new("refused");
    let link = disk.link(&[]);
    std::fs::write(disk.home().join("notes"), "x").unwrap();
    symlink(disk.0.join("else"), disk.home().join("out")).unwrap();
    symlink("/", disk.home().join("root")).unwrap();
    symlink(disk.home().join("nowhere"), disk.home().join("dead")).unwrap();
    disk.make("me/shut");
    std::fs::set_permissions(disk.home().join("shut"), PermissionsExt::from_mode(0o000)).unwrap();
    let why = |path: &str| link.add_workspace(path).unwrap_err();
    for outside in ["~/out", "~/out/theirs", "~/root", "~/root/etc", "~/..", "/"] {
        assert_eq!(why(outside), OUTSIDE, "{outside}");
    }
    for (path, says) in [("~/missing", "no such folder"), ("~/dead", "no such folder"), ("~/notes", "not a folder"), ("~/notes/x", "not a folder"), ("~/shut", "may not look into"), ("~/", "")] {
        if !says.is_empty() {
            assert!(why(path).contains(says), "{path}: {}", why(path));
        }
    }
    assert!(why(&format!("~/{}", "x".repeat(1000))).contains("cannot read"), "no disk has such a name");
    assert!(!disk.home().join("missing").exists() && link.workspaces_now().unwrap().parents.is_empty());
    std::fs::set_permissions(disk.home().join("shut"), PermissionsExt::from_mode(0o700)).unwrap();
}

/// The start of a Mac is under `/Volumes` as well, as a link to `/`.
#[test]
fn a_disk_that_is_a_link_to_all_of_the_mac_is_none() {
    let disk = Disk::new("volumes");
    let links = std::fs::read_dir("/Volumes").unwrap().flatten().filter(|entry| std::fs::read_link(entry.path()).is_ok_and(|to| to == Path::new("/")));
    for link in links {
        let path = link.path().display().to_string();
        assert_eq!(disk.link(&[]).add_workspace(&path), Err(OUTSIDE.into()), "{path}");
        assert_eq!(disk.link(&[]).add_workspace(&format!("{path}/etc")), Err(OUTSIDE.into()));
    }
}

#[test]
fn one_folder_is_in_the_list_once_however_it_is_called() {
    let disk = Disk::new("twice");
    symlink(disk.work(), disk.home().join("same")).unwrap();
    symlink(disk.work(), disk.home().join("mine")).unwrap();
    let link = disk.link(&["me/mine"]);
    for again in ["~/work", "~/same", "~/mine", "~/work/../work"] {
        assert_eq!(link.add_workspace(again), Err(THERE.into()), "{again}");
    }
    let link = disk.link(&[]);
    // It is kept as what it is, so the link may go elsewhere later.
    assert_eq!(listed(&link.add_workspace("~/same").unwrap()), [("work", Some(2))]);
    assert_eq!(link.add_workspace("~/work"), Err(THERE.into()));
}

#[test]
fn phones_add_only_so_many() {
    let disk = Disk::new("many");
    let link = disk.link(&["else"]);
    for n in 0..=MOST {
        disk.make(&format!("me/{n}"));
        let added = link.add_workspace(&format!("~/{n}"));
        assert_eq!(added.map(|all| all.parents.len()), if n < MOST { Ok(n + 2) } else { Err(FULL.into()) });
    }
}

#[test]
fn the_projects_come_after_what_is_open_and_each_once() {
    let disk = Disk::new("merge");
    std::fs::write(disk.work().join("notes"), "x").unwrap();
    symlink(disk.0.join("else"), disk.work().join("link")).unwrap();
    symlink(disk.work().join("shop"), disk.home().join("shortcut")).unwrap();
    let mut open = disk.open(&["me/work/shop/web", "me/shortcut"], &[("me/work", true), ("else", false), ("me/gone", true)]);
    open.used = vec![(disk.work().join("Blog"), 7)];
    let offered = options(&open, &Looking::default());
    assert_eq!(names(&offered), ["web", "shop", "Blog", "theirs"], "no file, no link, nothing hidden, and shop once");
    let is = |folder: &SessionFolder| (folder.open, folder.used);
    assert_eq!(offered.folders.iter().map(is).collect::<Vec<_>>(), [(true, None), (true, None), (false, Some(7)), (false, None)]);
    let places = places(&open, &Looking::default());
    let told: Vec<_> = places.parents.iter().map(|parent| (parent.folders, parent.error.is_some())).collect();
    assert_eq!(told, [(Some(2), false), (Some(1), false), (None, true)], "what is open counts too");
}

#[test]
fn a_session_begins_in_a_project_that_is_not_open() {
    let disk = Disk::new("begin");
    let (open, looking) = (disk.open(&[], &[("me/work", true)]), Looking::default());
    let blog = disk.work().join("Blog");
    let new = |folder: String| NewSession { window: 1, folder, program: "shell".into(), ..NewSession::default() };
    assert_eq!(wanted(&new(id(&blog)), &open, &looking).unwrap().start.folder, blog);
    // Not by its path, and not what is around it or further in.
    for other in [blog.display().to_string(), id(&disk.work()), id(&disk.home()), id(&disk.work().join("shop/web")), id(&disk.work().join(".cache"))] {
        assert!(wanted(&new(other.clone()), &open, &looking).is_err(), "{other}");
    }
    std::fs::remove_dir(&blog).unwrap();
    assert!(wanted(&new(id(&blog)), &open, &looking).is_err(), "it is gone");
}

/// It was a folder when a phone named it.
#[test]
fn a_folder_that_became_a_link_out_offers_nothing() {
    let disk = Disk::new("became");
    let link = disk.link(&[]);
    link.add_workspace("~/work").unwrap();
    std::fs::rename(disk.work(), disk.home().join("old")).unwrap();
    symlink(disk.0.join("else"), disk.work()).unwrap();
    let all = link.workspaces_now().unwrap();
    assert_eq!((all.parents[0].folders, all.parents[0].error.as_deref()), (None, Some(OUTSIDE)));
    // The person may have one in the config file.
    assert_eq!(names(&options(&disk.open(&[], &[("me/work", false)]), &Looking::default())), ["theirs"]);
}

#[test]
fn there_are_not_more_folders_than_a_phone_is_told_of() {
    let disk = Disk::new("bounds");
    (0..FOLDERS + 3).for_each(|n| disk.make(&format!("me/all/{n:04}")));
    let open = disk.open(&["me/all/0001", "else"], &[("me/all", false), ("me/work", false)]);
    let offered = options(&open, &Looking::default());
    assert_eq!((offered.folders.len(), names(&offered)[..3].to_vec()), (FOLDERS, vec!["0001", "else", "0000"]));
    let parents = places(&open, &Looking::default()).parents;
    assert_eq!((parents[0].folders, parents[0].error.as_deref()), (Some(FOLDERS as u32 - 1), Some(CUT)));
    assert_eq!((parents[1].folders, parents[1].error.as_deref()), (Some(0), Some(CUT)));
}

#[test]
fn a_name_with_a_new_line_is_shown_on_one() {
    let disk = Disk::new("label");
    disk.make("me/odd/a\nb");
    let offered = options(&disk.open(&[], &[("me/odd", false)]), &Looking::default());
    assert_eq!(names(&offered), ["a\u{fffd}b"]);
}

/// A pane is there on a server that is gone.
#[test]
fn an_open_folder_that_does_not_answer_holds_up_nobody() {
    let disk = Disk::new("hangs");
    let (open, mut looking) = (disk.open(&["me/work/shop/web", "else"], &[("me/work", false)]), Looking::default());
    let web = disk.work().join("shop/web");
    let _hangs = looking.hang(&[], &[], std::slice::from_ref(&web));
    assert_eq!(names(&options(&open, &looking)), ["else", "Blog", "shop"]);
    assert_eq!(wanted(&shell(&web), &open, &looking), Err(SLOW.into()));
    assert_eq!(wanted(&shell(&disk.0.join("else")), &open, &looking).unwrap().start.folder, disk.0.join("else"));
}

/// The disk of the project takes its time to wake up, and the phone was offered it before.
#[test]
fn a_project_whose_folder_does_not_answer_is_not_said_to_be_gone() {
    let disk = Disk::new("wakes");
    let (open, mut looking) = (disk.open(&["else"], &[("me/work", true)]), Looking::default());
    let blog = disk.work().join("Blog");
    let hangs = looking.hang(&open.parents, &[], &[]);
    assert_eq!(wanted(&shell(&blog), &open, &looking), Err(SLOW.into()));
    assert!(wanted(&shell(&disk.0.join("else")), &open, &looking).is_ok(), "that one answers");
    drop(hangs);
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while wanted(&shell(&blog), &open, &looking).is_err() {
        assert!(std::time::Instant::now() < end);
    }
}

#[test]
fn folders_that_phones_want_to_add_take_no_room_of_those_in_the_list() {
    let disk = Disk::new("crowd");
    let mut link = disk.link(&["else"]);
    let gone: Vec<Parent> = (0..100).map(|n| Parent { path: format!("/Volumes/gone/{n}").into(), phone: true }).collect();
    let _hangs = link.looking.hang(&[], &gone, &[]);
    assert_eq!(listed(&link.workspaces_now().unwrap()), [("else", Some(1))]);
    assert!(link.add_workspace("~/work").unwrap_err().contains("still waits for other folders"));
}

/// A pane says where it is without links.
#[test]
fn a_project_behind_a_link_stays_the_same_once_a_session_began_there() {
    let disk = Disk::new("behind");
    symlink(disk.work(), disk.home().join("dev")).unwrap();
    let looking = Looking::default();
    let mut open = disk.open(&[], &[("me/dev", false)]);
    let blog = options(&open, &looking).folders.remove(0);
    assert!(blog.label.ends_with("dev/Blog"), "it is shown as the person calls it: {}", blog.label);
    let new = NewSession { folder: blog.id.clone(), ..shell(Path::new("")) };
    let began = wanted(&new, &open, &looking).unwrap().start.folder;
    assert_eq!(began, disk.work().join("Blog"));
    (open.folders, open.used) = (vec![began.clone()], vec![(began.clone(), 7)]);
    let again = options(&open, &looking).folders.remove(0);
    assert_eq!((again.id, again.open, again.used), (blog.id, true, Some(7)));
    assert_eq!(wanted(&new, &open, &looking).unwrap().start.folder, began);
    open.folders.clear();
    assert_eq!(options(&open, &looking).folders[0].used, Some(7), "also once that is closed");
}

#[test]
fn a_folder_that_is_in_the_config_file_by_now_is_not_one_of_a_phone() {
    let disk = Disk::new("moved");
    for n in 0..MOST {
        disk.make(&format!("me/{n}"));
        disk.link(&[]).add_workspace(&format!("~/{n}")).unwrap();
    }
    assert_eq!(disk.link(&[]).add_workspace("~/work"), Err(FULL.into()));
    let all = disk.link(&["me/3"]).add_workspace("~/work").unwrap();
    assert_eq!((all.parents.len(), all.parents[0].from), (MOST + 1, WorkspaceFrom::Config));
    assert_eq!(disk.link(&["me/3"]).workspaces_now().unwrap(), all, "after a restart too");
}
