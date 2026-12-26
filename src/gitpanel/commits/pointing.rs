use super::*;
use crate::gitpanel::pointing::Of;

impl Commits {
    /// The diff under the list, of the commit that is selected.
    pub(super) fn shown_diff(&self, frame: &Frame, ctx: &Ctx) -> Option<Shown> {
        let Body::Commits(view) = &frame.view.body else {
            return None;
        };
        let DetailBody::Diff(drawn) = &view.detail.as_ref()?.body else {
            return None;
        };
        let commit = &self.rows.get(*self.index.get(self.selected.as_ref()?)?)?.commit;
        let (pane, area) = (self.detail.pane.as_ref()?, cv::diff_rect(frame.areas.list, view, frame.s)?);
        Some(Shown {
            root: ctx.repo.root.clone()?,
            of: Of::Commit { sha: commit.sha.clone(), short: commit.short_sha.clone(), merge: commit.is_merge() },
            only: None,
            diff: Arc::clone(pane.diff()),
            area,
            rows: area,
            pieces: pane.lines(area, drawn.top, frame.s, ctx.mono),
            range: Vec::new(),
        })
    }
}
