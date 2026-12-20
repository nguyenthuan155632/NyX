//! The commit graph laid out as data: for each row of the log, the lane of
//! the commit and the edges to draw down to the next row.
//!
//! Lanes are columns. A line keeps its lane for as long as it runs (lanes are
//! not compacted when a line to their left ends), so a branch stays in one
//! column. A freed lane is reused by the next line that starts. When two
//! lines lead to the same commit, the one on the right joins the one on the
//! left with a diagonal edge, on the row where that becomes known; the
//! drawing is straight lanes with 45° joins.
//!
//! Each line also has a colour id, kept while it runs and new for each line
//! that starts, which the panel maps to a palette.

/// A line segment from the centre of one row to the centre of the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edge {
    /// The lane at this row.
    pub from: usize,
    /// The lane at the next row. Equal to `from` for a straight segment.
    pub to: usize,
    /// The colour id of the line the segment belongs to.
    pub color: usize,
}

/// The graph for one row of the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphRow {
    /// The lane of the commit's dot.
    pub lane: usize,
    /// The colour id of the commit's line.
    pub color: usize,
    /// The commit has more than one parent: drawn as a square, not a dot.
    pub merge: bool,
    /// A line comes into the commit from the row above. False for a branch
    /// tip (the newest commit of its line).
    pub from_above: bool,
    /// Segments from this row to the next: lines passing by, and the lines
    /// from the commit to its parents. Sorted by `from`, then `to`.
    pub edges: Vec<Edge>,
    /// Number of lanes this row uses (commit, edge ends and lines passing
    /// through), for sizing the graph column.
    pub width: usize,
}

/// A lane's line: the commit it leads down to, and its colour.
#[derive(Clone, Debug)]
struct Line {
    sha: String,
    color: usize,
}

/// Lays out the graph one commit at a time, in log order (children before
/// parents, as `git log --topo-order` prints). Keep one `Graph` per list and
/// feed it each page in turn; the layout continues across pages.
#[derive(Clone, Debug, Default)]
pub struct Graph {
    lanes: Vec<Option<Line>>,
    next_color: usize,
}

impl Graph {
    /// An empty graph, for the first row of a list.
    pub fn new() -> Self {
        Self::default()
    }

    /// Lays out every commit of a list at once.
    pub fn layout<'a>(commits: impl IntoIterator<Item = (&'a str, &'a [String])>) -> Vec<GraphRow> {
        let mut graph = Graph::new();
        commits.into_iter().map(|(sha, parents)| graph.row(sha, parents)).collect()
    }

    fn color(&mut self) -> usize {
        let c = self.next_color;
        self.next_color += 1;
        c
    }

    fn free_lane(&mut self) -> usize {
        match self.lanes.iter().position(Option::is_none) {
            Some(i) => i,
            None => {
                self.lanes.push(None);
                self.lanes.len() - 1
            }
        }
    }

    fn lane_of(&self, sha: &str) -> Option<usize> {
        self.lanes.iter().position(|l| l.as_ref().is_some_and(|l| l.sha == sha))
    }

    /// The row for the next commit, given its full SHA and parents' SHAs.
    pub fn row(&mut self, sha: &str, parents: &[String]) -> GraphRow {
        let expected = self.lane_of(sha);
        let from_above = expected.is_some();
        let (lane, color) = match expected {
            Some(i) => {
                let line = self.lanes[i].take().expect("lane_of found it");
                (i, line.color)
            }
            None => {
                let i = self.free_lane();
                let c = self.color();
                (i, c)
            }
        };
        let mut edges = Vec::new();
        // Lines that pass this row, unless one is moved below.
        let mut passing: Vec<(usize, usize)> = self.lanes.iter().enumerate().filter_map(|(i, l)| Some((i, l.as_ref()?.color))).collect();
        for (k, parent) in parents.iter().enumerate() {
            if let Some(j) = self.lane_of(parent) {
                if k == 0 && j > lane && self.lanes[lane].is_none() {
                    // A line further right waits for the first parent: it
                    // joins this lane instead, so the line that goes on stays
                    // to the left, as in `git log --graph`.
                    let other = self.lanes[j].take().expect("lane_of found it");
                    passing.retain(|&(i, _)| i != j);
                    edges.push(Edge { from: j, to: lane, color: other.color });
                    edges.push(Edge { from: lane, to: lane, color });
                    self.lanes[lane] = Some(Line { sha: parent.clone(), color });
                    continue;
                }
                // Another line already leads to this parent: join it.
                let c = if k == 0 { color } else { self.lanes[j].as_ref().expect("lane_of found it").color };
                edges.push(Edge { from: lane, to: j, color: c });
                continue;
            }
            let (j, c) = if k == 0 && self.lanes.get(lane).is_some_and(Option::is_none) {
                // The first parent continues the commit's own line.
                (lane, color)
            } else {
                let j = self.free_lane();
                (j, self.color())
            };
            self.lanes[j] = Some(Line { sha: parent.clone(), color: c });
            edges.push(Edge { from: lane, to: j, color: c });
        }
        edges.extend(passing.into_iter().map(|(i, color)| Edge { from: i, to: i, color }));
        while self.lanes.last().is_some_and(Option::is_none) {
            self.lanes.pop();
        }
        edges.sort_by_key(|e| (e.from, e.to));
        let width = edges.iter().map(|e| e.from.max(e.to) + 1).fold(lane + 1, usize::max);
        GraphRow { lane, color, merge: parents.len() > 1, from_above, edges, width }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lays out `(sha, "parent parent")` pairs.
    fn layout(commits: &[(&str, &str)]) -> Vec<GraphRow> {
        let mut g = Graph::new();
        commits
            .iter()
            .map(|(sha, parents)| {
                let parents: Vec<String> = parents.split_whitespace().map(String::from).collect();
                g.row(sha, &parents)
            })
            .collect()
    }

    /// Edges as `from>to` pairs.
    fn edges(row: &GraphRow) -> Vec<(usize, usize)> {
        row.edges.iter().map(|e| (e.from, e.to)).collect()
    }

    #[test]
    fn linear_history() {
        let rows = layout(&[("c", "b"), ("b", "a"), ("a", "")]);
        assert!(rows.iter().all(|r| r.lane == 0 && !r.merge && r.color == 0));
        assert_eq!(edges(&rows[0]), [(0, 0)]);
        assert_eq!(edges(&rows[1]), [(0, 0)]);
        // The root commit ends its line.
        assert_eq!(edges(&rows[2]), []);
        assert!(!rows[0].from_above && rows[1].from_above && rows[2].from_above);
        assert_eq!(rows.iter().map(|r| r.width).collect::<Vec<_>>(), [1, 1, 1]);
    }

    #[test]
    fn branch_and_merge() {
        // m merges topic (t2, t1) into main (b); both fork from a.
        //   m
        //   | \
        //   b  t2
        //   |  t1
        //   | /
        //   a
        let rows = layout(&[("m", "b t2"), ("b", "a"), ("t2", "t1"), ("t1", "a"), ("a", "")]);
        assert!(rows[0].merge);
        assert_eq!(rows[0].lane, 0);
        assert_eq!(edges(&rows[0]), [(0, 0), (0, 1)]);
        assert_eq!(rows[0].width, 2);
        let topic = rows[0].edges[1].color;
        assert_ne!(topic, rows[0].color);

        assert_eq!((rows[1].lane, edges(&rows[1])), (0, vec![(0, 0), (1, 1)]));
        assert_eq!((rows[2].lane, rows[2].color), (1, topic));
        assert_eq!(edges(&rows[2]), [(0, 0), (1, 1)]);
        // t1's parent is already awaited in lane 0: the topic line joins it.
        assert_eq!(rows[3].lane, 1);
        assert_eq!(edges(&rows[3]), [(0, 0), (1, 0)]);
        assert_eq!(rows[3].edges[1].color, topic);
        assert_eq!((rows[4].lane, rows[4].width), (0, 1));
        assert_eq!(edges(&rows[4]), []);
    }

    #[test]
    fn two_open_branches() {
        // Two tips that are not merged anywhere, both from a.
        let rows = layout(&[("x2", "x1"), ("y1", "a"), ("x1", "a"), ("a", "")]);
        assert_eq!((rows[0].lane, rows[0].from_above), (0, false));
        assert_eq!(edges(&rows[0]), [(0, 0)]);
        // y1 starts a new line in the next free lane, with a new colour.
        assert_eq!((rows[1].lane, rows[1].from_above), (1, false));
        assert_ne!(rows[1].color, rows[0].color);
        assert_eq!(edges(&rows[1]), [(0, 0), (1, 1)]);
        // x1 → a, which lane 1 awaits already: lane 1 joins lane 0, so the
        // line that goes on stays on the left.
        assert_eq!(rows[2].lane, 0);
        assert_eq!(edges(&rows[2]), [(0, 0), (1, 0)]);
        assert_eq!(rows[2].edges[1].color, rows[1].color);
        assert_eq!(rows[2].edges[0].color, rows[0].color);
        assert_eq!(rows[3].lane, 0);
        assert_eq!((edges(&rows[3]), rows[3].width), (vec![], 1));
    }

    #[test]
    fn freed_lanes_are_reused_and_lanes_stay_put() {
        // Lane 0 ends at root r1 while lane 1 keeps going (it is not shifted
        // left); a later tip takes lane 0 back.
        let rows = layout(&[("a", "r1"), ("b", "c"), ("r1", ""), ("x", "y"), ("c", ""), ("y", "")]);
        assert_eq!(rows.iter().map(|r| r.lane).collect::<Vec<_>>(), [0, 1, 0, 0, 1, 0]);
        assert_eq!(edges(&rows[2]), [(1, 1)]);
        assert_eq!(edges(&rows[3]), [(0, 0), (1, 1)]);
        assert_eq!(edges(&rows[4]), [(0, 0)]);
    }

    #[test]
    fn octopus_merge() {
        let rows = layout(&[("o", "a b c"), ("a", "r"), ("b", "r"), ("c", "r"), ("r", "")]);
        assert!(rows[0].merge);
        assert_eq!(edges(&rows[0]), [(0, 0), (0, 1), (0, 2)]);
        assert_eq!(rows[0].width, 3);
        let colors: Vec<_> = rows[0].edges.iter().map(|e| e.color).collect();
        assert_eq!(colors.len(), 3);
        assert!(colors[0] != colors[1] && colors[1] != colors[2] && colors[0] != colors[2]);
        assert_eq!(edges(&rows[1]), [(0, 0), (1, 1), (2, 2)]);
        // b's parent r is awaited by lane 0 now: b's lane joins it.
        assert_eq!(edges(&rows[2]), [(0, 0), (1, 0), (2, 2)]);
        assert_eq!(edges(&rows[3]), [(0, 0), (2, 0)]);
        assert_eq!(rows[3].lane, 2);
        assert_eq!(rows[3].width, 3);
        assert_eq!((rows[4].lane, edges(&rows[4])), (0, vec![]));
    }

    #[test]
    fn root_commits() {
        // Two unrelated histories merged: two roots.
        let rows = layout(&[("m", "a x"), ("x", ""), ("a", "")]);
        assert_eq!(edges(&rows[0]), [(0, 0), (0, 1)]);
        assert_eq!((rows[1].lane, edges(&rows[1])), (1, vec![(0, 0)]));
        assert_eq!((rows[2].lane, edges(&rows[2])), (0, vec![]));
        // A lone root commit.
        let rows = layout(&[("r", "")]);
        assert_eq!((rows[0].lane, rows[0].width, rows[0].edges.len()), (0, 1, 0));
    }

    #[test]
    fn layout_continues_across_pages() {
        let all = layout(&[("m", "b t"), ("b", "a"), ("t", "a"), ("a", "")]);
        let mut g = Graph::new();
        let s = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let mut paged = vec![g.row("m", &s(&["b", "t"])), g.row("b", &s(&["a"]))];
        paged.push(g.row("t", &s(&["a"])));
        paged.push(g.row("a", &[]));
        assert_eq!(all, paged);
        // Parents outside the list keep their lines open.
        let rows = layout(&[("x", "not-loaded")]);
        assert_eq!(edges(&rows[0]), [(0, 0)]);
    }
}
