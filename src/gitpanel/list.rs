//! The Git panel's list and navigation stack, shared by every screen:
//! rows of varying height, a selection kept in view, scrolling by points,
//! and the pages a section went through (list, then detail).

/// Space between two rows of a list, in points.
pub const ROW_GAP: f32 = 2.0;

/// Where each row starts, from the top of the list, in points.
pub fn tops(heights: &[f32]) -> Vec<f32> {
    let mut y = 0.0;
    heights
        .iter()
        .map(|h| {
            let top = y;
            y += h + ROW_GAP;
            top
        })
        .collect()
}

/// Height of all the rows, gaps between them included.
pub fn total(heights: &[f32]) -> f32 {
    let n = heights.len();
    heights.iter().sum::<f32>() + ROW_GAP * n.saturating_sub(1) as f32
}

/// The selection and scroll of one list. Row heights are given with each
/// call, so a list whose rows change (data arrived, a filter) needs no
/// rebuild: `clamp` keeps the selection on a row that exists.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListState {
    pub selected: Option<usize>,
    /// How far the list is scrolled, in points.
    pub top: f32,
}

impl ListState {
    /// The selection back on a row and the scroll inside the rows, after
    /// they changed.
    pub fn clamp(&mut self, heights: &[f32], view: f32) {
        self.selected = match self.selected {
            Some(_) if heights.is_empty() => None,
            Some(i) => Some(i.min(heights.len() - 1)),
            None => None,
        };
        self.top = self.top.clamp(0.0, (total(heights) - view).max(0.0));
    }

    /// Scroll so that the selected row shows whole (its top, when it is
    /// taller than the view).
    pub fn reveal(&mut self, heights: &[f32], view: f32) {
        self.clamp(heights, view);
        let Some(i) = self.selected else {
            return;
        };
        let top = tops(heights)[i];
        let bottom = top + heights[i];
        if bottom > self.top + view {
            self.top = bottom - view;
        }
        if top < self.top {
            self.top = top;
        }
        self.clamp(heights, view);
    }

    /// Select row `i` (clamped to the rows) and bring it into view.
    pub fn select(&mut self, i: usize, heights: &[f32], view: f32) {
        if heights.is_empty() {
            self.selected = None;
            return;
        }
        self.selected = Some(i.min(heights.len() - 1));
        self.reveal(heights, view);
    }

    /// Move the selection `delta` rows, stopping at the ends. With nothing
    /// selected, down selects the first row and up the last.
    pub fn step(&mut self, delta: isize, heights: &[f32], view: f32) {
        if heights.is_empty() {
            return;
        }
        let last = heights.len() - 1;
        let to = match self.selected {
            None if delta >= 0 => 0,
            None => last,
            Some(i) => i.saturating_add_signed(delta).min(last),
        };
        self.select(to, heights, view);
    }

    pub fn first(&mut self, heights: &[f32], view: f32) {
        self.select(0, heights, view);
    }

    pub fn last(&mut self, heights: &[f32], view: f32) {
        self.select(heights.len().saturating_sub(1), heights, view);
    }

    /// Move a view's worth of rows up (`dir` < 0) or down.
    pub fn page(&mut self, dir: isize, heights: &[f32], view: f32) {
        let Some(at) = self.selected else {
            return self.step(dir, heights, view);
        };
        // As many rows as fit in the view from the selection, at least one.
        let mut rows = 0isize;
        let mut room = view;
        let mut i = at as isize;
        loop {
            i += dir.signum();
            if i < 0 || i as usize >= heights.len() {
                break;
            }
            room -= heights[i as usize] + ROW_GAP;
            if room < 0.0 && rows > 0 {
                break;
            }
            rows += 1;
        }
        self.step(dir.signum() * rows.max(1), heights, view);
    }

    /// The selection moved `dir` (down when positive) onto a row that
    /// cannot be selected (a group's label, a card): on to the next one
    /// that can in that direction, else the other way. Going up past the
    /// first that can, the list shows its top.
    pub fn settle(&mut self, dir: isize, stops: &[bool], heights: &[f32], view: f32) {
        let Some(i) = self.selected else {
            return;
        };
        if stops.get(i).copied().unwrap_or(true) {
            return;
        }
        let fwd = (i..stops.len()).find(|&k| stops[k]);
        let back = (0..=i.min(stops.len().saturating_sub(1))).rev().find(|&k| stops[k]);
        let to = if dir >= 0 { fwd.or(back) } else { back.or(fwd) };
        match to {
            Some(k) => {
                if dir < 0 && back.is_none() {
                    self.top = 0.0;
                }
                self.select(k, heights, view);
            }
            None => self.selected = None,
        }
    }

    /// Scroll by `points` (down when positive); the selection stays.
    pub fn scroll_by(&mut self, points: f32, heights: &[f32], view: f32) {
        self.top += points;
        self.clamp(heights, view);
    }

    /// The row at `y` points from the top of the list's view, if any (not
    /// the gap between two rows).
    // The UI hits rows by their rects (`Hit::GitRow`); only tests ask it.
    #[allow(dead_code)]
    pub fn row_at(&self, y: f32, heights: &[f32]) -> Option<usize> {
        let y = y + self.top;
        let tops = tops(heights);
        let i = tops.partition_point(|&t| t <= y).checked_sub(1)?;
        (y < tops[i] + heights[i]).then_some(i)
    }

    /// The rows in view, with where each starts from the top of the view
    /// (negative for one cut at the top).
    // The UI draws the rows whole in view by itself; only tests ask it.
    #[allow(dead_code)]
    pub fn visible(&self, heights: &[f32], view: f32) -> Vec<(usize, f32)> {
        tops(heights)
            .into_iter()
            .enumerate()
            .filter(|&(i, t)| t + heights[i] > self.top && t < self.top + view)
            .map(|(i, t)| (i, t - self.top))
            .collect()
    }
}

/// What a page of a section shows: its list, or one of its items.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Page {
    List,
    /// An item opened from the list, by an id its screen chose (a pull
    /// request's number, a commit's SHA, a branch's name).
    Detail(String),
}

/// One level of a section: its page and that page's list.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub page: Page,
    pub list: ListState,
}

/// The pages a section went through: ↩ pushes, Esc pops. The list at the
/// bottom is never popped, and each level keeps its own selection and
/// scroll, so going back finds the list as it was.
#[derive(Clone, Debug, PartialEq)]
pub struct Stack {
    frames: Vec<Frame>,
}

impl Default for Stack {
    fn default() -> Self {
        Stack { frames: vec![Frame { page: Page::List, list: ListState::default() }] }
    }
}

impl Stack {
    pub fn top(&self) -> &Frame {
        self.frames.last().expect("a stack keeps its list")
    }

    pub fn top_mut(&mut self) -> &mut Frame {
        self.frames.last_mut().expect("a stack keeps its list")
    }

    pub fn frames(&self) -> &[Frame] {
        &self.frames
    }

    pub fn frames_mut(&mut self) -> &mut [Frame] {
        &mut self.frames
    }

    /// How many levels: 1 on the list.
    pub fn depth(&self) -> usize {
        self.frames.len()
    }

    pub fn push(&mut self, page: Page) {
        self.frames.push(Frame { page, list: ListState::default() });
    }

    /// Back one level; false on the list, which stays.
    pub fn pop(&mut self) -> bool {
        if self.frames.len() > 1 {
            self.frames.pop();
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A screen's mixed rows: a label, two-line rows, one-line rows.
    fn rows() -> Vec<f32> {
        vec![26.0, 56.0, 56.0, 28.0, 28.0, 28.0, 56.0, 28.0, 28.0, 28.0]
    }

    #[test]
    fn tops_add_heights_and_gaps() {
        assert_eq!(tops(&[10.0, 20.0, 5.0]), vec![0.0, 12.0, 34.0]);
        assert_eq!(total(&[10.0, 20.0, 5.0]), 39.0);
        assert_eq!(total(&[]), 0.0);
    }

    /// Stepping down keeps the selected row whole in view, and the list
    /// never scrolls past its end.
    #[test]
    fn the_selection_stays_in_view() {
        let h = rows();
        let view = 120.0;
        let mut l = ListState::default();
        for i in 0..h.len() + 3 {
            l.step(1, &h, view);
            let s = l.selected.unwrap();
            assert_eq!(s, i.min(h.len() - 1));
            let top = tops(&h)[s];
            assert!(top >= l.top && top + h[s] <= l.top + view + 0.01, "row {s}: top {top}, scroll {}", l.top);
        }
        assert_eq!(l.top, total(&h) - view);
        for _ in 0..h.len() + 3 {
            l.step(-1, &h, view);
        }
        assert_eq!((l.selected, l.top), (Some(0), 0.0));
    }

    #[test]
    fn nothing_selected_goes_to_an_end() {
        let h = rows();
        let mut l = ListState::default();
        l.step(-1, &h, 100.0);
        assert_eq!(l.selected, Some(h.len() - 1));
        let mut l = ListState::default();
        l.step(1, &h, 100.0);
        assert_eq!(l.selected, Some(0));
        let mut l = ListState::default();
        l.step(1, &[], 100.0);
        assert_eq!(l, ListState::default());
    }

    #[test]
    fn first_last_and_pages() {
        let h = rows();
        let view = 120.0;
        let mut l = ListState::default();
        l.last(&h, view);
        assert_eq!(l.selected, Some(9));
        assert_eq!(l.top, total(&h) - view);
        l.first(&h, view);
        assert_eq!((l.selected, l.top), (Some(0), 0.0));
        // 120 points from row 0 hold rows 1 and 2 (56 + 2 each) but not 3.
        l.page(1, &h, view);
        assert_eq!(l.selected, Some(2));
        // Rows 3, 4 and 5 (28 + 2 each) fit; 6 does not.
        l.page(1, &h, view);
        assert_eq!(l.selected, Some(5));
        l.page(-1, &h, view);
        assert_eq!(l.selected, Some(2));
        // A row taller than the view still moves one.
        let tall = [500.0, 500.0, 500.0];
        let mut l = ListState::default();
        l.first(&tall, view);
        l.page(1, &tall, view);
        assert_eq!(l.selected, Some(1));
        assert_eq!(l.top, tops(&tall)[1], "the top of a tall row shows");
    }

    #[test]
    fn rows_are_found_under_the_pointer() {
        let h = rows();
        let mut l = ListState::default();
        assert_eq!(l.row_at(0.0, &h), Some(0));
        assert_eq!(l.row_at(25.9, &h), Some(0));
        assert_eq!(l.row_at(27.0, &h), None, "the gap");
        assert_eq!(l.row_at(28.0, &h), Some(1));
        assert_eq!(l.row_at(10_000.0, &h), None);
        assert_eq!(l.row_at(-1.0, &h), None);
        l.scroll_by(28.0, &h, 100.0);
        assert_eq!(l.row_at(0.0, &h), Some(1));
        let v = l.visible(&h, 100.0);
        assert_eq!(v.first(), Some(&(1, 0.0)));
        assert!(v.iter().all(|&(i, y)| y < 100.0 && y + h[i] > 0.0));
    }

    /// The wheel scrolls without moving the selection, within the rows.
    #[test]
    fn scrolling_keeps_the_selection() {
        let h = rows();
        let mut l = ListState::default();
        l.select(1, &h, 100.0);
        l.scroll_by(10_000.0, &h, 100.0);
        assert_eq!((l.selected, l.top), (Some(1), total(&h) - 100.0));
        l.scroll_by(-10_000.0, &h, 100.0);
        assert_eq!(l.top, 0.0);
        // A view taller than the rows does not scroll.
        l.scroll_by(50.0, &h, 10_000.0);
        assert_eq!(l.top, 0.0);
    }

    /// Fewer rows than before (a filter, new data): the selection and the
    /// scroll come back inside them.
    #[test]
    fn fewer_rows_clamp_the_selection() {
        let h = rows();
        let mut l = ListState::default();
        l.last(&h, 60.0);
        l.clamp(&h[..3], 60.0);
        assert_eq!(l.selected, Some(2));
        assert!(l.top <= total(&h[..3]) - 60.0);
        l.clamp(&[], 60.0);
        assert_eq!((l.selected, l.top), (None, 0.0));
    }

    /// Labels and cards are passed over, in the direction moved.
    #[test]
    fn the_selection_settles_on_rows_that_take_it() {
        let h = [100.0, 26.0, 28.0, 28.0, 26.0, 28.0, 12.0];
        let stops = [false, false, true, true, false, true, false];
        let mut l = ListState::default();
        l.step(1, &h, 400.0);
        l.settle(1, &stops, &h, 400.0);
        assert_eq!(l.selected, Some(2));
        l.step(-1, &h, 400.0);
        l.settle(-1, &stops, &h, 400.0);
        assert_eq!((l.selected, l.top), (Some(2), 0.0), "nothing above: back down, at the top");
        l.select(3, &h, 400.0);
        l.step(1, &h, 400.0);
        l.settle(1, &stops, &h, 400.0);
        assert_eq!(l.selected, Some(5), "over the label");
        l.step(1, &h, 400.0);
        l.settle(1, &stops, &h, 400.0);
        assert_eq!(l.selected, Some(5), "nothing below: back up");
        l.settle(-1, &stops, &h, 400.0);
        assert_eq!(l.selected, Some(5), "on a row that takes it, nothing moves");
        l.selected = Some(0);
        l.settle(1, &[false; 7], &h, 400.0);
        assert_eq!(l.selected, None, "no row takes it");
    }

    #[test]
    fn the_stack_keeps_its_list() {
        let mut s = Stack::default();
        assert_eq!((s.depth(), &s.top().page), (1, &Page::List));
        s.top_mut().list.selected = Some(4);
        s.push(Page::Detail("418".into()));
        assert_eq!((s.depth(), &s.top().page), (2, &Page::Detail("418".into())));
        assert_eq!(s.top().list.selected, None);
        assert!(s.pop());
        assert_eq!(s.top().list.selected, Some(4), "back where it was");
        assert!(!s.pop());
        assert_eq!(s.depth(), 1);
    }
}
