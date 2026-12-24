use super::*;

mod blocks;
mod candidates;
mod prober;
mod remote;

fn chars(s: &str) -> Vec<char> {
    s.chars().collect()
}

/// The candidates under the first `^` of `mark`, drawn under `text`.
fn at(text: &str, mark: &str) -> Vec<(String, Option<usize>, Option<usize>, String)> {
    let t = chars(text);
    let i = mark.chars().position(|c| c == '^').unwrap();
    candidates(&t, i)
        .into_iter()
        .map(|c| (c.path, c.line, c.col, t[c.range].iter().collect()))
        .collect()
}

fn one(path: &str, line: Option<usize>, col: Option<usize>, shown: &str) -> (String, Option<usize>, Option<usize>, String) {
    (path.into(), line, col, shown.into())
}
