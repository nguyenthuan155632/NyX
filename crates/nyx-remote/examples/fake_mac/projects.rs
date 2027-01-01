//! The folders with projects, whose folders a session can begin in. This Mac has no disk:
//! there are a few folders to add, and everything else is missing.

use std::sync::Mutex;

use nyx_remote::{SessionFolder, WorkspaceFrom, WorkspaceParent, Workspaces};

/// What there is, with what is in each.
const DISK: [(&str, &[&str]); 5] = [
    ("~/code", &["api-server", "docs", "mobile", "web"]),
    ("~/workspaces", &["atlas", "billing", "design-system", "infra", "landing-page", "notes", "playground", "search"]),
    ("~/empty", &[]),
    ("/Volumes/Work", &["archive", "clients"]),
    ("~", &["code", "Desktop", "Documents", "Downloads", "empty", "workspaces"]),
];
/// What the config file of this Mac names.
const CONFIGURED: &str = "~/code";
/// Most that phones add.
const MOST: usize = 16;

/// Those that phones added.
#[derive(Default)]
pub struct Projects(Mutex<Vec<&'static str>>);

/// What a folder is called on the wire.
fn id(label: &str) -> String {
    let hash = label.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3));
    format!("{hash:016x}")
}

impl Projects {
    fn parents(&self) -> Vec<(&'static str, WorkspaceFrom)> {
        let added = self.0.lock().unwrap();
        std::iter::once((CONFIGURED, WorkspaceFrom::Config)).chain(added.iter().map(|label| (*label, WorkspaceFrom::Phone))).collect()
    }

    /// The folders in them.
    pub fn folders(&self) -> Vec<SessionFolder> {
        let inside = |parent: &str| DISK.iter().find(|(label, _)| *label == parent).map_or(&[][..], |(_, inside)| inside);
        let all = self.parents().into_iter().flat_map(|(parent, _)| inside(parent).iter().map(move |name| format!("{parent}/{name}")));
        all.map(|label| SessionFolder { id: id(&label), label, ..SessionFolder::default() }).collect()
    }

    pub fn all(&self) -> Workspaces {
        let told = |(label, from): (&'static str, WorkspaceFrom)| {
            let inside = DISK.iter().find(|(known, _)| *known == label).map(|(_, inside)| inside.len() as u32);
            WorkspaceParent { id: id(label), label: label.into(), from, folders: inside, error: None }
        };
        Workspaces { parents: self.parents().into_iter().map(told).collect() }
    }

    pub fn add(&self, path: &str) -> Result<Workspaces, String> {
        let path: String = path.chars().filter(|c| !c.is_control()).collect();
        let path = path.trim();
        let whole = if path.len() > 1 { path.trim_end_matches('/') } else { path };
        if whole.is_empty() {
            return Err("write the path of a folder, such as ~/workspaces".into());
        }
        if whole != "~" && !whole.starts_with("~/") && !path.starts_with('/') {
            return Err("write the whole path: it begins with ~/ or with /".into());
        }
        if whole.split('/').any(|part| part == "..") || (path.starts_with('/') && !whole.starts_with("/Volumes/")) {
            return Err("choose your home folder, a folder in it, or one on a disk under /Volumes: NyX takes no other".into());
        }
        let (label, _) = DISK.iter().find(|(label, _)| *label == whole).ok_or("there is no such folder on the Mac, and NyX does not make one")?;
        if self.parents().iter().any(|(known, _)| known == label) {
            return Err("this folder is in the list already".into());
        }
        {
            let mut added = self.0.lock().unwrap();
            if added.len() >= MOST {
                return Err("there are 16 folders from phones already: remove one first".into());
            }
            added.push(label);
        }
        Ok(self.all())
    }

    pub fn remove(&self, workspace: &str) -> Result<Workspaces, String> {
        if workspace == id(CONFIGURED) {
            return Err("this folder is in the config file of NyX: take it out there, on the Mac".into());
        }
        {
            let mut added = self.0.lock().unwrap();
            let at = added.iter().position(|label| id(label) == workspace).ok_or("this folder is not in the list any more")?;
            added.remove(at);
        }
        Ok(self.all())
    }
}
