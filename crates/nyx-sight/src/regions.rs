//! From changed tiles to the few rectangles worth sending.

use crate::coords::Rect;
use crate::diff::Grid;

/// What one more image costs beyond its pixels, counted in pixels: small
/// ones near each other are cheaper, and easier to read, as one.
const IMAGE_COST: u64 = 20_000;
/// With more separate places than this, the frame has changed all over.
const MANY: usize = 64;

fn cost(r: &Rect<u32>) -> u64 {
    r.area() + IMAGE_COST
}

/// The groups of touching marked tiles, corners included.
pub fn connected(grid: &Grid, marked: &[bool]) -> Vec<Vec<usize>> {
    let columns = grid.columns as usize;
    let mut seen = vec![false; marked.len()];
    let mut groups = Vec::new();
    for start in 0..marked.len() {
        if !marked[start] || seen[start] {
            continue;
        }
        seen[start] = true;
        let mut group = vec![start];
        let mut done = 0;
        while let Some(&i) = group.get(done) {
            done += 1;
            let (column, row) = (i % columns, i / columns);
            for r in row.saturating_sub(1)..(row + 2).min(grid.rows as usize) {
                for c in column.saturating_sub(1)..(column + 2).min(columns) {
                    let n = r * columns + c;
                    if marked[n] && !seen[n] {
                        seen[n] = true;
                        group.push(n);
                    }
                }
            }
        }
        groups.push(group);
    }
    groups
}

/// The bounding boxes of the groups of touching marked tiles, or `None` when
/// they are too many to be worth telling apart.
pub fn groups(grid: &Grid, marked: &[bool]) -> Option<Vec<Rect<u32>>> {
    let groups = connected(grid, marked);
    let bounds = |group: &Vec<usize>| {
        let first = grid.rect(group[0]);
        group.iter().fold(first, |all, &i| all.union(&grid.rect(i)))
    };
    (groups.len() <= MANY).then(|| groups.iter().map(bounds).collect())
}

/// Joins boxes wherever one image costs no more than two, and then the
/// cheapest pairs until at most `most` are left.
pub fn merge(boxes: &mut Vec<Rect<u32>>, most: usize) {
    loop {
        let mut best: Option<(i64, usize, usize)> = None;
        for i in 0..boxes.len() {
            for j in i + 1..boxes.len() {
                let extra = cost(&boxes[i].union(&boxes[j])) as i64
                    - (cost(&boxes[i]) + cost(&boxes[j])) as i64;
                if best.is_none_or(|(e, ..)| extra < e) {
                    best = Some((extra, i, j));
                }
            }
        }
        match best {
            Some((extra, i, j)) if extra <= 0 || boxes.len() > most.max(1) => {
                let other = boxes.swap_remove(j);
                boxes[i] = boxes[i].union(&other);
            }
            _ => return,
        }
    }
}

/// `r` with `pad` pixels around it, and at least `least` pixels on a side,
/// as far as the frame allows.
pub fn pad(r: Rect<u32>, pad: u32, least: u32, frame: Rect<u32>) -> Rect<u32> {
    let along = |at: u32, len: u32, whole: u32| {
        let want = (len + 2 * pad).max(least).min(whole);
        let from = (at + len / 2).saturating_sub(want / 2).min(whole - want);
        (from, want)
    };
    let (x, width) = along(r.x, r.width, frame.width);
    let (y, height) = along(r.y, r.height, frame.height);
    Rect::new(x, y, width, height).union(&r)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marked(grid: &Grid, tiles: &[(u32, u32)]) -> Vec<bool> {
        let mut m = vec![false; grid.len()];
        for (c, r) in tiles {
            m[(r * grid.columns + c) as usize] = true;
        }
        m
    }

    #[test]
    fn touching_tiles_are_one_group() {
        let grid = Grid::new(640, 480, 32);
        let m = marked(&grid, &[(1, 1), (2, 2), (3, 1), (10, 10)]);
        let boxes = groups(&grid, &m).unwrap();
        assert_eq!(
            boxes,
            [Rect::new(32, 32, 96, 64), Rect::new(320, 320, 32, 32)]
        );
    }

    #[test]
    fn a_checkerboard_is_too_many() {
        let grid = Grid::new(1920, 1080, 32);
        let m: Vec<bool> = (0..grid.len())
            .map(|i| (i % 60) % 2 == 0 && (i / 60) % 2 == 0)
            .collect();
        assert_eq!(groups(&grid, &m), None);
    }

    #[test]
    fn near_boxes_join_and_far_ones_do_not() {
        let near = [Rect::new(0, 0, 64, 64), Rect::new(96, 0, 64, 64)];
        let far = Rect::new(1500, 900, 64, 64);
        let mut boxes = vec![near[0], far, near[1]];
        merge(&mut boxes, 8);
        boxes.sort_by_key(|r| r.x);
        assert_eq!(boxes, [Rect::new(0, 0, 160, 64), far]);
        merge(&mut boxes, 1);
        assert_eq!(boxes, [Rect::new(0, 0, 1564, 964)]);
    }

    #[test]
    fn padding_stays_inside_the_frame() {
        let frame = Rect::new(0, 0, 1000, 500);
        let middle = pad(Rect::new(320, 320, 32, 32), 16, 0, frame);
        assert_eq!(middle, Rect::new(304, 304, 64, 64));
        for r in [
            Rect::new(0, 0, 32, 32),
            Rect::new(968, 480, 32, 20),
            Rect::new(0, 100, 1000, 32),
        ] {
            let p = pad(r, 16, 200, frame);
            assert!(frame.contains(&p) && p.contains(&r), "{p:?}");
            assert!(p.width >= 200 && p.height >= 200);
        }
        // A frame smaller than the least size.
        let tiny = Rect::new(0, 0, 50, 40);
        assert_eq!(pad(Rect::new(0, 0, 32, 32), 16, 200, tiny), tiny);
    }
}
