//! Binary split tree of the panes in one tab, and the geometry derived from it.

use crate::scene::Rect;

/// How a split places its two children.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Split {
    /// Side by side; the new pane goes right.
    Right,
    /// Stacked; the new pane goes below.
    Down,
}

/// Direction for moving focus between panes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Clone, Debug, PartialEq)]
enum Node {
    Leaf(u64),
    Split {
        split: Split,
        /// Share of the space given to `a`, 0.0..1.0.
        ratio: f32,
        a: Box<Node>,
        b: Box<Node>,
    },
}

/// A draggable boundary between the two children of a split.
#[derive(Clone, Debug, PartialEq)]
pub struct Divider {
    /// Route from the root to the split: false = first child, true = second.
    pub path: Vec<bool>,
    pub split: Split,
    /// The whole area the split divides.
    pub area: Rect,
    /// The gap between the children.
    pub rect: Rect,
}

/// One node of a tree in preorder, see `Tree::walk`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Walk {
    Leaf(u64),
    Split(Split, f32),
}

/// Deepest nesting `Tree::from_walk` accepts, so bad input cannot overflow
/// the stack.
const MAX_DEPTH: usize = 64;

#[derive(Clone, Debug, PartialEq)]
pub struct Tree {
    root: Node,
}

/// How wide the gaps between the panes are: `all` of them, and one that is
/// another, the seam of a Council, by the path of its split. A path that leads
/// to no split changes nothing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gaps {
    pub all: f32,
    pub at: Option<(Vec<bool>, f32)>,
}

impl From<f32> for Gaps {
    fn from(all: f32) -> Self {
        Self { all, at: None }
    }
}

/// The gaps as one node of the tree sees them: the rest of the path that is
/// left to go, while it leads through here.
#[derive(Clone, Copy)]
struct GapsHere<'a> {
    all: f32,
    at: Option<(&'a [bool], f32)>,
}

impl<'a> GapsHere<'a> {
    fn of(gaps: &'a Gaps) -> Self {
        Self { all: gaps.all, at: gaps.at.as_ref().map(|(path, gap)| (path.as_slice(), *gap)) }
    }

    /// The gap of this split, which divides `rect`.
    fn here(&self, split: Split, rect: Rect) -> f32 {
        match self.at {
            // The one that is set for itself never takes more than there is.
            Some(([], gap)) => gap.min(if split == Split::Right { rect.w } else { rect.h }).max(0.0),
            _ => self.all,
        }
    }

    /// As one of its children sees them.
    fn below(&self, second: bool) -> Self {
        let at = self.at.and_then(|(path, gap)| {
            let (first, rest) = path.split_first()?;
            (*first == second).then_some((rest, gap))
        });
        Self { at, ..*self }
    }
}

const MIN_RATIO: f32 = 0.1;
const MAX_RATIO: f32 = 0.9;

impl Tree {
    pub fn new(id: u64) -> Self {
        Self {
            root: Node::Leaf(id),
        }
    }

    /// Pane ids in reading order (left to right, top to bottom within splits).
    pub fn ids(&self) -> Vec<u64> {
        let mut out = Vec::new();
        self.root.collect(&mut out);
        out
    }

    pub fn len(&self) -> usize {
        self.ids().len()
    }

    pub fn contains(&self, id: u64) -> bool {
        self.root.find(id)
    }

    /// Split pane `target`, putting `new` right of or below it. False when
    /// `target` is not in the tree.
    pub fn split(&mut self, target: u64, new: u64, split: Split) -> bool {
        self.root.split(target, new, split)
    }

    /// Puts `new` in the place of pane `old`. False when that is not in the
    /// tree.
    pub fn replace(&mut self, old: u64, new: u64) -> bool {
        self.split(old, new, Split::Right) && self.remove(old).is_some()
    }

    /// Remove pane `id` and return the pane that should take focus (the first
    /// pane of the sibling that grows into the freed space). `None` when `id`
    /// is not in the tree or is the only pane, which is left in place.
    pub fn remove(&mut self, id: u64) -> Option<u64> {
        self.root.remove(id)
    }

    /// The path of the split that parts the panes `ids`: the lowest one that
    /// has all of them under it. `None` for fewer than two, or when one is not
    /// in the tree.
    // Until the windows hold a Council.
    #[allow(dead_code)]
    pub fn parting(&self, ids: &[u64]) -> Option<Vec<bool>> {
        if ids.iter().any(|id| !self.contains(*id)) || ids.iter().all(|id| Some(id) == ids.first()) {
            return None;
        }
        let (mut node, mut path) = (&self.root, Vec::new());
        while let Node::Split { a, b, .. } = node {
            let second = match (ids.iter().all(|id| a.find(*id)), ids.iter().all(|id| b.find(*id))) {
                (true, _) => false,
                (_, true) => true,
                _ => break,
            };
            path.push(second);
            node = if second { b } else { a };
        }
        Some(path)
    }

    /// Outer rect of every pane, in `ids` order. `gaps` are the widths of the
    /// dividers.
    pub fn layout(&self, rect: Rect, gaps: impl Into<Gaps>) -> Vec<(u64, Rect)> {
        self.layout_without(rect, gaps, &[])
    }

    /// The same with the panes `hidden` left out, as if they were not in the
    /// tree: what is beside them gets their room.
    pub fn layout_without(&self, rect: Rect, gaps: impl Into<Gaps>, hidden: &[u64]) -> Vec<(u64, Rect)> {
        let mut out = Vec::new();
        self.root.layout(rect, GapsHere::of(&gaps.into()), hidden, &mut out);
        out
    }

    /// The dividers between the panes, those `hidden` left out. Their paths
    /// are those of the whole tree, so `set_ratio` takes them either way.
    pub fn dividers(&self, rect: Rect, gaps: impl Into<Gaps>, hidden: &[u64]) -> Vec<Divider> {
        let mut out = Vec::new();
        self.root.dividers(rect, GapsHere::of(&gaps.into()), hidden, &mut Vec::new(), &mut out);
        out
    }

    /// The tree in preorder: each split is followed by its two children.
    pub fn walk(&self) -> Vec<Walk> {
        let mut out = Vec::new();
        self.root.walk(&mut out);
        out
    }

    /// Rebuild a tree from `walk` output. `None` unless the items form
    /// exactly one tree. Ratios are clamped as in `set_ratio`.
    pub fn from_walk(items: &[Walk]) -> Option<Self> {
        let mut rest = items.iter();
        let root = Node::from_walk(&mut rest, 0)?;
        rest.next().is_none().then_some(Self { root })
    }

    /// Set the ratio of the split at `path`, clamped so no pane collapses.
    pub fn set_ratio(&mut self, path: &[bool], ratio: f32) {
        let mut node = &mut self.root;
        for &second in path {
            match node {
                Node::Split { a, b, .. } => node = if second { b } else { a },
                Node::Leaf(_) => return,
            }
        }
        if let Node::Split { ratio: r, .. } = node {
            *r = ratio.clamp(MIN_RATIO, MAX_RATIO);
        }
    }
}

impl Node {
    fn collect(&self, out: &mut Vec<u64>) {
        match self {
            Node::Leaf(id) => out.push(*id),
            Node::Split { a, b, .. } => {
                a.collect(out);
                b.collect(out);
            }
        }
    }

    fn walk(&self, out: &mut Vec<Walk>) {
        match self {
            Node::Leaf(id) => out.push(Walk::Leaf(*id)),
            Node::Split { split, ratio, a, b } => {
                out.push(Walk::Split(*split, *ratio));
                a.walk(out);
                b.walk(out);
            }
        }
    }

    fn from_walk<'a>(items: &mut impl Iterator<Item = &'a Walk>, depth: usize) -> Option<Node> {
        if depth > MAX_DEPTH {
            return None;
        }
        Some(match *items.next()? {
            Walk::Leaf(id) => Node::Leaf(id),
            Walk::Split(split, ratio) => Node::Split {
                split,
                ratio: if ratio.is_nan() { 0.5 } else { ratio.clamp(MIN_RATIO, MAX_RATIO) },
                a: Box::new(Node::from_walk(items, depth + 1)?),
                b: Box::new(Node::from_walk(items, depth + 1)?),
            },
        })
    }

    fn find(&self, id: u64) -> bool {
        match self {
            Node::Leaf(leaf) => *leaf == id,
            Node::Split { a, b, .. } => a.find(id) || b.find(id),
        }
    }

    fn first(&self) -> u64 {
        match self {
            Node::Leaf(id) => *id,
            Node::Split { a, .. } => a.first(),
        }
    }

    fn split(&mut self, target: u64, new: u64, split: Split) -> bool {
        match self {
            Node::Leaf(id) if *id == target => {
                *self = Node::Split {
                    split,
                    ratio: 0.5,
                    a: Box::new(Node::Leaf(target)),
                    b: Box::new(Node::Leaf(new)),
                };
                true
            }
            Node::Leaf(_) => false,
            Node::Split { a, b, .. } => a.split(target, new, split) || b.split(target, new, split),
        }
    }

    fn remove(&mut self, id: u64) -> Option<u64> {
        let Node::Split { a, b, .. } = self else {
            return None;
        };
        let survivor = if **a == Node::Leaf(id) {
            std::mem::replace(&mut **b, Node::Leaf(0))
        } else if **b == Node::Leaf(id) {
            std::mem::replace(&mut **a, Node::Leaf(0))
        } else {
            return a.remove(id).or_else(|| b.remove(id));
        };
        *self = survivor;
        Some(self.first())
    }

    /// Whether a pane in it is not one of `hidden`.
    fn shows(&self, hidden: &[u64]) -> bool {
        match self {
            Node::Leaf(id) => !hidden.contains(id),
            Node::Split { a, b, .. } => a.shows(hidden) || b.shows(hidden),
        }
    }

    fn layout(&self, rect: Rect, gaps: GapsHere, hidden: &[u64], out: &mut Vec<(u64, Rect)>) {
        match self {
            Node::Leaf(id) if hidden.contains(id) => {}
            Node::Leaf(id) => out.push((*id, rect)),
            Node::Split { split, ratio, a, b } => {
                let (ra, rb) = match (a.shows(hidden), b.shows(hidden)) {
                    (true, true) => {
                        let (ra, _, rb) = split_rect(rect, *split, *ratio, gaps.here(*split, rect));
                        (ra, rb)
                    }
                    // The one that shows has all of it.
                    _ => (rect, rect),
                };
                a.layout(ra, gaps.below(false), hidden, out);
                b.layout(rb, gaps.below(true), hidden, out);
            }
        }
    }

    fn dividers(&self, rect: Rect, gaps: GapsHere, hidden: &[u64], path: &mut Vec<bool>, out: &mut Vec<Divider>) {
        let Node::Split { split, ratio, a, b } = self else {
            return;
        };
        // Nothing to drag between a side that shows and one that does not.
        if !a.shows(hidden) || !b.shows(hidden) {
            for (second, node) in [(false, a), (true, b)] {
                path.push(second);
                node.dividers(rect, gaps.below(second), hidden, path, out);
                path.pop();
            }
            return;
        }
        let (ra, divider, rb) = split_rect(rect, *split, *ratio, gaps.here(*split, rect));
        out.push(Divider {
            path: path.clone(),
            split: *split,
            area: rect,
            rect: divider,
        });
        path.push(false);
        a.dividers(ra, gaps.below(false), hidden, path, out);
        path.pop();
        path.push(true);
        b.dividers(rb, gaps.below(true), hidden, path, out);
        path.pop();
    }
}

/// First child, divider gap, second child. Edges land on whole pixels.
fn split_rect(rect: Rect, split: Split, ratio: f32, gap: f32) -> (Rect, Rect, Rect) {
    match split {
        Split::Right => {
            let aw = ((rect.w - gap).max(0.0) * ratio).round();
            let bx = rect.x + aw + gap;
            (
                Rect::new(rect.x, rect.y, aw, rect.h),
                Rect::new(rect.x + aw, rect.y, gap, rect.h),
                Rect::new(bx, rect.y, (rect.x + rect.w - bx).max(0.0), rect.h),
            )
        }
        Split::Down => {
            let ah = ((rect.h - gap).max(0.0) * ratio).round();
            let by = rect.y + ah + gap;
            (
                Rect::new(rect.x, rect.y, rect.w, ah),
                Rect::new(rect.x, rect.y + ah, rect.w, gap),
                Rect::new(rect.x, by, rect.w, (rect.y + rect.h - by).max(0.0)),
            )
        }
    }
}

impl Divider {
    /// Ratio that puts this divider's centre under the mouse.
    pub fn ratio_at(&self, x: f32, y: f32, gap: f32) -> f32 {
        let (pos, start, len) = match self.split {
            Split::Right => (x, self.area.x, self.area.w),
            Split::Down => (y, self.area.y, self.area.h),
        };
        let len = (len - gap).max(1.0);
        ((pos - start - gap / 2.0) / len).clamp(MIN_RATIO, MAX_RATIO)
    }
}

/// The pane next to `from` in direction `dir`: the closest one on that side
/// that overlaps it along the other axis, preferring the largest overlap.
pub fn neighbor(rects: &[(u64, Rect)], from: u64, dir: Dir) -> Option<u64> {
    let (_, f) = *rects.iter().find(|(id, _)| *id == from)?;
    let overlap = |a0: f32, a1: f32, b0: f32, b1: f32| a1.min(b1) - a0.max(b0);
    let mut best: Option<(f32, f32, u64)> = None;
    for &(id, r) in rects {
        if id == from {
            continue;
        }
        let (distance, shared) = match dir {
            Dir::Left => (f.x - (r.x + r.w), overlap(f.y, f.y + f.h, r.y, r.y + r.h)),
            Dir::Right => (r.x - (f.x + f.w), overlap(f.y, f.y + f.h, r.y, r.y + r.h)),
            Dir::Up => (f.y - (r.y + r.h), overlap(f.x, f.x + f.w, r.x, r.x + r.w)),
            Dir::Down => (r.y - (f.y + f.h), overlap(f.x, f.x + f.w, r.x, r.x + r.w)),
        };
        // Allow for rounding at the edges.
        if distance < -0.5 || shared <= 0.0 {
            continue;
        }
        let better = match best {
            None => true,
            Some((d, s, _)) => distance < d - 0.5 || (distance <= d + 0.5 && shared > s),
        };
        if better {
            best = Some((distance, shared, id));
        }
    }
    best.map(|(_, _, id)| id)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect::new(0.0, 0.0, 201.0, 101.0);

    /// 1 | 2 over 3, i.e. 1 on the left, 2 top right, 3 bottom right.
    fn three() -> Tree {
        let mut t = Tree::new(1);
        assert!(t.split(1, 2, Split::Right));
        assert!(t.split(2, 3, Split::Down));
        t
    }

    #[test]
    fn split_and_layout() {
        let t = three();
        assert_eq!(t.ids(), vec![1, 2, 3]);
        assert_eq!(t.len(), 3);
        assert!(t.contains(3) && !t.contains(4));
        let rects = t.layout(AREA, 1.0);
        assert_eq!(rects[0], (1, Rect::new(0.0, 0.0, 100.0, 101.0)));
        assert_eq!(rects[1], (2, Rect::new(101.0, 0.0, 100.0, 50.0)));
        assert_eq!(rects[2], (3, Rect::new(101.0, 51.0, 100.0, 50.0)));
    }

    #[test]
    fn split_unknown_target_does_nothing() {
        let mut t = Tree::new(1);
        assert!(!t.split(9, 2, Split::Right));
        assert_eq!(t, Tree::new(1));
    }

    #[test]
    fn another_pane_takes_the_place_of_one() {
        let rect = Rect::new(0.0, 0.0, 900.0, 600.0);
        let mut t = Tree::new(1);
        t.split(1, 2, Split::Right);
        t.split(2, 3, Split::Down);
        let before = t.layout(rect, 2.0);
        assert!(t.replace(2, 9));
        let after: Vec<_> = before.into_iter().map(|(id, r)| (if id == 2 { 9 } else { id }, r)).collect();
        assert_eq!(t.layout(rect, 2.0), after);
        assert!(!t.replace(2, 10) && !t.contains(10));
        // Also the only one.
        let mut t = Tree::new(1);
        assert!(t.replace(1, 2));
        assert_eq!(t.ids(), [2]);
    }

    #[test]
    fn remove_promotes_sibling() {
        let mut t = three();
        assert_eq!(t.remove(1), Some(2));
        assert_eq!(t.ids(), vec![2, 3]);
        let rects = t.layout(AREA, 1.0);
        assert_eq!(rects[0], (2, Rect::new(0.0, 0.0, 201.0, 50.0)));

        let mut t = three();
        assert_eq!(t.remove(3), Some(2));
        assert_eq!(t.ids(), vec![1, 2]);
        assert_eq!(t.remove(2), Some(1));
        assert_eq!(t.remove(1), None);
        assert_eq!(t.ids(), vec![1]);
        assert_eq!(t.remove(7), None);
    }

    #[test]
    fn dividers_and_ratio() {
        let mut t = three();
        let divs = t.dividers(AREA, 1.0, &[]);
        assert_eq!(divs.len(), 2);
        assert_eq!(divs[0].path, Vec::<bool>::new());
        assert_eq!(divs[0].rect, Rect::new(100.0, 0.0, 1.0, 101.0));
        assert_eq!(divs[1].path, vec![true]);
        assert_eq!(divs[1].split, Split::Down);
        assert_eq!(divs[1].rect, Rect::new(101.0, 50.0, 100.0, 1.0));

        let r = divs[0].ratio_at(50.5, 0.0, 1.0);
        assert!((r - 0.25).abs() < 1e-6);
        t.set_ratio(&divs[0].path, r);
        assert_eq!(t.layout(AREA, 1.0)[0].1.w, 50.0);
        t.set_ratio(&[], 5.0);
        assert_eq!(t.layout(AREA, 1.0)[0].1.w, 180.0);
        // Ratio of the nested split.
        t.set_ratio(&[true], 0.0);
        assert_eq!(t.layout(AREA, 1.0)[1].1.h, 10.0);
    }

    #[test]
    fn hidden_panes_take_no_room_and_keep_their_place() {
        let mut t = three();
        t.set_ratio(&[], 0.3);
        let whole = t.clone();
        // As if they had been removed.
        for hidden in [vec![1], vec![2], vec![3], vec![2, 3], vec![1, 3]] {
            let mut without = t.clone();
            for &id in &hidden {
                without.remove(id);
            }
            assert_eq!(t.layout_without(AREA, 1.0, &hidden), without.layout(AREA, 1.0), "{hidden:?}");
            let rects = |t: &Tree, hidden: &[u64]| t.dividers(AREA, 1.0, hidden).into_iter().map(|d| (d.area, d.rect)).collect::<Vec<_>>();
            assert_eq!(rects(&t, &hidden), rects(&without, &[]), "{hidden:?}");
        }
        assert_eq!(t, whole);
        assert_eq!(t.layout_without(AREA, 1.0, &[]), t.layout(AREA, 1.0));
        assert!(t.layout_without(AREA, 1.0, &[1, 2, 3]).is_empty());
    }

    #[test]
    fn a_divider_dragged_beside_hidden_panes_moves_its_own_split() {
        let mut t = three();
        let divs = t.dividers(AREA, 1.0, &[1]);
        assert_eq!(divs.len(), 1);
        assert_eq!(divs[0].path, vec![true], "the split of 2 and 3 in the whole tree");
        t.set_ratio(&divs[0].path, divs[0].ratio_at(0.0, 25.5, 1.0));
        assert_eq!(t.layout_without(AREA, 1.0, &[1])[0], (2, Rect::new(0.0, 0.0, 201.0, 25.0)));
        assert_eq!(t.walk()[0], Walk::Split(Split::Right, 0.5));
    }

    /// Every split of the tree, by its path.
    fn paths(t: &Tree) -> Vec<Vec<bool>> {
        t.dividers(AREA, 0.0, &[]).into_iter().map(|d| d.path).collect()
    }

    /// 1 over 4 | 2 over 3, and 5 right of 3.
    fn five() -> Tree {
        let mut t = three();
        assert!(t.split(1, 4, Split::Down) && t.split(3, 5, Split::Right));
        t
    }

    #[test]
    fn one_gap_can_be_another_and_moves_only_what_is_in_its_split() {
        let t = five();
        for all in [0.0, 1.0] {
            let (before, rects) = (t.dividers(AREA, all, &[]), t.layout(AREA, all));
            for path in paths(&t) {
                let gaps = Gaps { all, at: Some((path.clone(), 14.0)) };
                let after = t.dividers(AREA, gaps.clone(), &[]);
                for (old, new) in before.iter().zip(&after) {
                    assert_eq!((&old.path, old.split), (&new.path, new.split));
                    let wide = if new.split == Split::Right { new.rect.w } else { new.rect.h };
                    if new.path == path {
                        assert_eq!((wide, new.area), (14.0, old.area), "{path:?}");
                    } else {
                        assert_eq!(wide, all, "{path:?}");
                        // Those outside it are where they were.
                        if !new.path.starts_with(&path) {
                            assert_eq!(new, old, "{path:?}");
                        }
                    }
                }
                let area = after.iter().find(|d| d.path == path).unwrap().area;
                let inside = |r: &Rect| r.x >= area.x && r.y >= area.y && r.x + r.w <= area.x + area.w && r.y + r.h <= area.y + area.h;
                for (old, new) in rects.iter().zip(t.layout(AREA, gaps)) {
                    assert!(inside(&old.1) && inside(&new.1) || *old == new, "{path:?}: {old:?} {new:?}");
                }
            }
        }
    }

    #[test]
    fn a_gap_of_its_own_works_in_both_directions() {
        for split in [Split::Right, Split::Down] {
            let mut t = Tree::new(1);
            t.split(1, 2, split);
            let gaps = Gaps { all: 0.0, at: Some((Vec::new(), 14.0)) };
            let rects = t.layout(Rect::new(10.0, 20.0, 214.0, 114.0), gaps);
            let want = match split {
                Split::Right => (Rect::new(10.0, 20.0, 100.0, 114.0), Rect::new(124.0, 20.0, 100.0, 114.0)),
                Split::Down => (Rect::new(10.0, 20.0, 214.0, 50.0), Rect::new(10.0, 84.0, 214.0, 50.0)),
            };
            assert_eq!((rects[0].1, rects[1].1), want);
        }
    }

    #[test]
    fn a_gap_whose_split_is_gone_or_hidden_changes_nothing() {
        let t = five();
        let at = |path: &[bool]| Gaps { all: 1.0, at: Some((path.to_vec(), 176.0)) };
        for path in [&[true, true, true][..], &[false, false], &[true, false, true, false]] {
            assert_eq!(t.layout(AREA, at(path)), t.layout(AREA, 1.0), "{path:?}");
            assert_eq!(t.dividers(AREA, at(path), &[]), t.dividers(AREA, 1.0, &[]), "{path:?}");
        }
        // One side of it is hidden: there is no gap.
        assert_eq!(t.layout_without(AREA, at(&[true]), &[2]), t.layout_without(AREA, 1.0, &[2]));
        // It never takes more than there is.
        for (_, r) in t.layout(AREA, Gaps { all: 0.0, at: Some((vec![true], 900.0)) }) {
            assert!(r.w >= 0.0 && r.h >= 0.0 && r.x + r.w <= AREA.w && r.y + r.h <= AREA.h, "{r:?}");
        }
    }

    #[test]
    fn the_split_that_parts_panes_is_the_lowest_over_all_of_them() {
        let t = five();
        assert_eq!(t.parting(&[1, 2]), Some(vec![]));
        assert_eq!(t.parting(&[1, 4]), Some(vec![false]));
        assert_eq!(t.parting(&[5, 2]), Some(vec![true]));
        assert_eq!(t.parting(&[5, 3]), Some(vec![true, true]));
        assert_eq!(t.parting(&[5, 3, 4]), Some(vec![]));
        assert_eq!((t.parting(&[5]), t.parting(&[]), t.parting(&[5, 9]), t.parting(&[5, 5])), (None, None, None, None));
    }

    #[test]
    fn walk_round_trip() {
        let mut t = three();
        t.set_ratio(&[], 0.3);
        t.set_ratio(&[true], 0.7);
        let items = t.walk();
        assert_eq!(
            items,
            vec![
                Walk::Split(Split::Right, 0.3),
                Walk::Leaf(1),
                Walk::Split(Split::Down, 0.7),
                Walk::Leaf(2),
                Walk::Leaf(3),
            ]
        );
        assert_eq!(Tree::from_walk(&items), Some(t));
        assert_eq!(Tree::from_walk(&[Walk::Leaf(4)]), Some(Tree::new(4)));
        // Missing or extra items, and bad ratios.
        assert_eq!(Tree::from_walk(&[]), None);
        assert_eq!(Tree::from_walk(&items[..4]), None);
        assert_eq!(Tree::from_walk(&[Walk::Leaf(1), Walk::Leaf(2)]), None);
        let odd = [Walk::Split(Split::Down, f32::NAN), Walk::Leaf(1), Walk::Leaf(2)];
        assert_eq!(Tree::from_walk(&odd).unwrap().walk()[0], Walk::Split(Split::Down, 0.5));
        let odd = [Walk::Split(Split::Down, 3.0), Walk::Leaf(1), Walk::Leaf(2)];
        assert_eq!(Tree::from_walk(&odd).unwrap().walk()[0], Walk::Split(Split::Down, MAX_RATIO));
        // Too deep.
        let mut deep = vec![Walk::Split(Split::Right, 0.5); MAX_DEPTH + 1];
        deep.extend((0..MAX_DEPTH as u64 + 2).map(Walk::Leaf));
        assert_eq!(Tree::from_walk(&deep), None);
    }

    #[test]
    fn focus_moves_to_neighbors() {
        let rects = three().layout(AREA, 1.0);
        assert_eq!(neighbor(&rects, 1, Dir::Right), Some(2));
        assert_eq!(neighbor(&rects, 1, Dir::Left), None);
        assert_eq!(neighbor(&rects, 2, Dir::Down), Some(3));
        assert_eq!(neighbor(&rects, 3, Dir::Up), Some(2));
        assert_eq!(neighbor(&rects, 3, Dir::Left), Some(1));
        assert_eq!(neighbor(&rects, 2, Dir::Up), None);
        assert_eq!(neighbor(&rects, 9, Dir::Up), None);
    }

    #[test]
    fn focus_prefers_closest_then_largest_overlap() {
        // Four columns of panes: 1 | 2 | 3, and 4 under 2 and 3.
        let rects = [
            (1, Rect::new(0.0, 0.0, 10.0, 20.0)),
            (2, Rect::new(11.0, 0.0, 10.0, 10.0)),
            (3, Rect::new(22.0, 0.0, 10.0, 10.0)),
            (4, Rect::new(11.0, 11.0, 21.0, 9.0)),
        ];
        assert_eq!(neighbor(&rects, 1, Dir::Right), Some(2));
        assert_eq!(neighbor(&rects, 3, Dir::Left), Some(2));
        assert_eq!(neighbor(&rects, 4, Dir::Left), Some(1));
        assert_eq!(neighbor(&rects, 4, Dir::Up), Some(2));
    }
}
