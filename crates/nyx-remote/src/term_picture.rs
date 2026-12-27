//! The pictures that a program draws in a terminal: where each of them is in the
//! lines that are sent. The picture itself is asked for by its id.
//!
//! What moves with the text is not sent again: both ends move the pictures with
//! the rows of a [`Delta`](crate::delta::Delta), in the same steps.

use serde::{Deserialize, Serialize};

use crate::limits::{MAX_PICTURE_ID, MAX_TERM_PICTURES};

/// A picture in the lines of a screen or of the history. It covers a box of cells
/// that can begin above the first line, and end below the last one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TermPicture {
    /// The same for the same pixels, and never for others.
    pub id: String,
    /// The first row and column of its box. Rows are counted from the first line
    /// that is sent with it, from 0; less than 0 is above that, or to the left.
    pub row: i32,
    pub col: i32,
    /// How many cells its box has.
    pub rows: u32,
    pub cols: u32,
    /// How large it is in pixels, for how it fits into the box and for how large
    /// a phone asks for it.
    pub width: u32,
    pub height: u32,
    /// What is higher is drawn over what is lower. Less than 0 is under the text.
    #[serde(default, skip_serializing_if = "is_default")]
    pub z: i32,
    /// It fills its box. Else it keeps its proportions, in the middle of it.
    #[serde(default, skip_serializing_if = "is_default")]
    pub fill: bool,
    /// The only cells of the box where it shows. `None` is all that are in the
    /// lines.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clip: Option<TermClip>,
}

/// Some cells of the lines, counted as in [`TermPicture`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TermClip {
    pub row: i32,
    pub col: i32,
    pub rows: u32,
    pub cols: u32,
}

/// The pictures that were too many to be told of. Those that are told of are the
/// first ones as one reads, by where they show, and from this cell on they are not.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TermLeftOut {
    pub count: u32,
    pub row: i32,
    pub col: i32,
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

impl TermClip {
    /// The cells that are in this and in `other`.
    fn and(self, other: Self) -> Option<Self> {
        let side = |(a, a_len): (i32, u32), (b, b_len): (i32, u32)| {
            let end = (i64::from(a) + i64::from(a_len)).min(i64::from(b) + i64::from(b_len));
            let start = a.max(b);
            u32::try_from(end - i64::from(start)).ok().filter(|len| *len > 0).map(|len| (start, len))
        };
        let (row, rows) = side((self.row, self.rows), (other.row, other.rows))?;
        let (col, cols) = side((self.col, self.cols), (other.col, other.cols))?;
        Some(Self { row, col, rows, cols })
    }
}

impl TermPicture {
    /// All of its box that is in the first `rows` lines.
    fn within(&self, rows: u32) -> Option<TermClip> {
        let lines = TermClip { row: 0, col: 0, rows, cols: u32::MAX };
        TermClip { row: self.row, col: self.col, rows: self.rows, cols: self.cols }.and(lines)
    }

    /// Where it shows in the first `rows` lines, if it does.
    fn seen(&self, rows: u32) -> Option<TermClip> {
        let all = self.within(rows)?;
        self.clip.map_or(Some(all), |clip| clip.and(all))
    }

    /// The same without a clip that says nothing. `false` when it does not show.
    fn settle(&mut self, rows: u32) -> bool {
        let seen = self.seen(rows);
        self.clip = seen.filter(|_| seen != self.within(rows));
        seen.is_some()
    }

    fn up(&mut self, by: i32) {
        self.row = self.row.saturating_sub(by);
        if let Some(clip) = &mut self.clip {
            clip.row = clip.row.saturating_sub(by);
        }
    }
}

impl TermLeftOut {
    /// Leaves of `all`, which are in `rows` lines, only as many as are told of, in
    /// the order that they have, and says which are left out. `of` is the picture
    /// of one: a host cuts them before it looks at their pixels.
    pub fn cut<T>(all: &mut Vec<T>, rows: u32, of: impl Fn(&T) -> &TermPicture) -> Option<Self> {
        if all.len() <= MAX_TERM_PICTURES {
            return None;
        }
        // What does not show comes last.
        let place = |one: &T| of(one).seen(rows).map_or((i32::MAX, 0), |seen| (seen.row, seen.col));
        let mut order: Vec<_> = all.iter().enumerate().map(|(at, one)| (place(one), at)).collect();
        order.sort_unstable();
        let ((row, col), _) = order[MAX_TERM_PICTURES];
        let mut stays = vec![false; all.len()];
        order[..MAX_TERM_PICTURES].iter().for_each(|(_, at)| stays[*at] = true);
        let count = (all.len() - MAX_TERM_PICTURES) as u32;
        let mut stays = stays.into_iter();
        all.retain(|_| stays.next().unwrap_or(false));
        Some(Self { count, row, col })
    }
}

/// The `pictures` of `rows` lines as they are sent: none that does not show or
/// cannot be asked for, and no more than may be.
pub(crate) fn tidy(pictures: &mut Vec<TermPicture>, left_out: &mut Option<TermLeftOut>, rows: u32) {
    pictures.retain_mut(|one| one.width > 0 && one.height > 0 && (1..=MAX_PICTURE_ID).contains(&one.id.len()) && one.settle(rows));
    *left_out = TermLeftOut::cut(pictures, rows, |one| one).or(*left_out);
}

/// The same after the lines went up by `by`, and there are `rows` of them.
pub(crate) fn scrolled(pictures: &mut Vec<TermPicture>, left_out: &mut Option<TermLeftOut>, by: u32, rows: u32) {
    let by = i32::try_from(by).unwrap_or(i32::MAX);
    if by > 0 {
        pictures.iter_mut().for_each(|one| one.up(by));
        if let Some(first) = left_out {
            first.row = first.row.saturating_sub(by);
        }
    }
    tidy(pictures, left_out, rows);
}

/// More bytes than `pictures` are written as.
pub(crate) fn weight(pictures: &[TermPicture]) -> usize {
    /// More than one has beside its id.
    const EACH: usize = 280;
    pictures.iter().map(|one| EACH + 6 * one.id.len()).sum()
}
