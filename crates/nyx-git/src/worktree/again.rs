//! Making a worktree again whose folder or branch is gone.

use std::fs::{self, DirBuilder};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use crate::commit::words;
use crate::discard::no;
use crate::error::Result;
use crate::repo::Repo;
use crate::status::{FileChange, FileStatus};

use super::{INITIALIZING, Worktree, real};

impl Repo {
    /// Makes the worktree in the folder `at` again, on `branch`. Where the
    /// branch is there its own commits count; where it is gone it is made again
    /// at commit `tip`, the last one that is known. What was staged in the folder
    /// that is gone is written there again. Nothing that is there is replaced.
    pub fn remake_worktree(&self, at: &Path, branch: &str, tip: &str) -> Result<Worktree> {
        self.check_branch_name(branch)?;
        let name = format!("refs/heads/{branch}");
        if self.tip(&name)?.is_none() {
            self.make_branch(&name, &self.resolve(tip)?)?;
        }
        let shown = at.display();
        match self.find_worktree(at)? {
            None => {
                self.check_place(at)?;
                self.trees().args(["add", "--quiet", "--"]).arg(at).arg(branch).run()?;
            }
            Some(tree) if tree.main => return Err(no(format!("{shown} is the folder of the repository itself"))),
            Some(tree) if tree.branch.as_deref() != Some(branch) => {
                let on = tree.branch.map_or_else(|| "on no branch".into(), |name| format!("on {name}"));
                return Err(no(format!("The worktree in {shown} is {on}, and not on {branch}")));
            }
            Some(tree) if tree.locked.as_deref() == Some(INITIALIZING) => self.fill(at)?,
            Some(Worktree { locked: Some(why), .. }) => return Err(no(format!("The worktree in {shown} is locked. {why}").trim_end())),
            Some(tree) if tree.gone.is_some() => self.fill(at)?,
            // Only its branch was gone.
            Some(_) => {}
        }
        self.find_worktree(at)?.ok_or_else(|| no(format!("Git made no worktree in {shown}")))
    }

    /// Writes the files of a worktree that git knows, from its index. Until they
    /// are all there it is locked as one that git makes, so that the next try goes
    /// on with it when this one is ended.
    fn fill(&self, at: &Path) -> Result<()> {
        let shown = at.display();
        let failed = |e: std::io::Error| no(format!("The folder {shown} could not be made: {e}"));
        let admin = self.admin_dir(at)?.ok_or_else(|| no(format!("{shown} is not a worktree of this repository")))?;
        let says = at.join(".git");
        if fs::symlink_metadata(&says).is_err() {
            if fs::read_dir(at).is_ok_and(|mut files| files.next().is_some()) {
                return Err(no(format!("There are files in {shown}, but it is no worktree any more: move them away first")));
            }
            DirBuilder::new().recursive(true).create(at).map_err(failed)?;
            fs::write(admin.join("locked"), format!("{INITIALIZING}\n")).map_err(failed)?;
            fs::write(&says, [b"gitdir: ", admin.as_os_str().as_bytes(), b"\n"].concat()).map_err(failed)?;
        }
        let tree = self.open_worktree(&real(at))?;
        if !admin.join("index").exists() {
            tree.quiet().args(["read-tree", "HEAD"]).run()?;
        }
        // Without `--force`: it writes only where nothing is. What is there was
        // written before, and is whole or not.
        let out = tree.quiet().args(["checkout-index", "--all", "--index", "--quiet"]).output()?;
        let now = tree.porcelain()?;
        let is_not_whole = |file: &&FileChange| !matches!(file.status, FileStatus::Added | FileStatus::Unmerged);
        if let Some(file) = now.unstaged.iter().find(is_not_whole) {
            let why = format!("{} in {shown} is not as Git has it: move it away, and try again. {}", file.display_path(), words(&out));
            return Err(no(why.trim_end()));
        }
        self.trees().args(["unlock", "--"]).arg(at).run().map(drop)
    }
}
