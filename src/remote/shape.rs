//! The splits of a tab, as a phone is told them.

use nyx_remote::Layout;

use crate::panes::{Split, Walk};

/// The layout that `walk`, the preorder of a tab's tree, stands for. `None`
/// when it is no whole tree.
pub fn layout(walk: &[Walk]) -> Option<Layout> {
    let mut rest = walk.iter();
    let layout = next(&mut rest)?;
    rest.next().is_none().then_some(layout)
}

fn next(rest: &mut std::slice::Iter<Walk>) -> Option<Layout> {
    Some(match *rest.next()? {
        Walk::Leaf(pane) => Layout::Pane { pane },
        Walk::Split(split, ratio) => Layout::Split { vertical: split == Split::Right, ratio, first: Box::new(next(rest)?), second: Box::new(next(rest)?) },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panes::Tree;

    #[test]
    fn panes_side_by_side_are_a_vertical_split() {
        let mut tree = Tree::new(1);
        tree.split(1, 2, Split::Right);
        tree.split(2, 3, Split::Down);
        let pane = |pane| Box::new(Layout::Pane { pane });
        let under = Layout::Split { vertical: false, ratio: 0.5, first: pane(2), second: pane(3) };
        assert_eq!(layout(&tree.walk()), Some(Layout::Split { vertical: true, ratio: 0.5, first: pane(1), second: Box::new(under) }));
        assert_eq!(layout(&Tree::new(4).walk()), Some(Layout::Pane { pane: 4 }));
    }

    #[test]
    fn what_is_no_tree_has_no_layout() {
        for bad in [&[][..], &[Walk::Split(Split::Down, 0.5), Walk::Leaf(1)], &[Walk::Leaf(1), Walk::Leaf(2)]] {
            assert_eq!(layout(bad), None, "{bad:?}");
        }
    }
}
