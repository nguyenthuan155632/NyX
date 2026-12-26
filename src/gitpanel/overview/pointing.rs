use super::*;
use crate::gitpanel::pointing::Of;

impl Overview {
    /// The diff of the file opened. It is of the group it was read for: of
    /// another one the file is in now, it is still to be read.
    pub(super) fn shown_diff(&self, frame: &Frame, ctx: &Ctx) -> Option<Shown> {
        let Body::Diff(drawn) = &frame.view.body else {
            return None;
        };
        let (pane, area) = (self.detail.pane.as_ref()?, frame.areas.list);
        Some(Shown {
            root: ctx.repo.root.clone()?,
            of: Of::of_group(self.detail.read?),
            only: Some(self.detail.path.clone()),
            diff: Arc::clone(pane.diff()),
            area,
            rows: area,
            pieces: pane.lines(area, drawn.top, frame.s, ctx.mono),
            range: Vec::new(),
        })
    }
}
