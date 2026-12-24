use super::*;

fn status_of(f: &nyx_git::github::PrFile) -> Status {
    Status::of(f.status)
}

/// SHA-256 of `data`, as GitHub names a file's anchor on the Files page
/// (`#diff-` and the hex of its path's hash).
pub fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74,
        0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d,
        0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e,
        0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5,
        0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for block in msg.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([block[4 * i], block[4 * i + 1], block[4 * i + 2], block[4 * i + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7].wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(maj);
            v = [t1.wrapping_add(t2), v[0], v[1], v[2], v[3].wrapping_add(t1), v[4], v[5], v[6]];
        }
        for (a, b) in h.iter_mut().zip(v) {
            *a = a.wrapping_add(b);
        }
    }
    let mut out = [0u8; 32];
    for (i, x) in h.iter().enumerate() {
        out[4 * i..4 * i + 4].copy_from_slice(&x.to_be_bytes());
    }
    out
}

/// The link to `path` on the Files page of the pull request at `url`.
pub fn file_url(url: &str, path: &str) -> String {
    let hex: String = sha256(path.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    format!("{url}/files#diff-{hex}")
}

impl Review {
    // The tree --------------------------------------------------------------

    pub(super) fn file_index(&self, path: &str) -> Option<usize> {
        self.files.as_ref()?.files.iter().position(|f| f.path == path)
    }

    /// The tree's rows: directories in path order, each with its files;
    /// a directory past the one above it shows the rest of its path,
    /// indented. While the filter has text, only the files that match, and
    /// no directory is folded.
    pub(super) fn entries(&self) -> Vec<Entry> {
        let Some(files) = &self.files else {
            return Vec::new();
        };
        let needle = self.filter.text.trim().to_lowercase();
        let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
        let mut at: HashMap<String, usize> = HashMap::new();
        for (i, f) in files.files.iter().enumerate() {
            if !needle.is_empty() && !f.path.to_lowercase().contains(&needle) {
                continue;
            }
            let dir = split_path(&f.path).0.trim_end_matches('/').to_string();
            match at.get(&dir) {
                Some(&g) => groups[g].1.push(i),
                None => {
                    at.insert(dir.clone(), groups.len());
                    groups.push((dir, vec![i]));
                }
            }
        }
        groups.sort_by(|a, b| a.0.cmp(&b.0));
        let mut out = Vec::new();
        let mut parent: Option<String> = None;
        for (dir, mut members) in groups {
            members.sort_by(|&a, &b| split_path(&files.files[a].path).1.cmp(split_path(&files.files[b].path).1));
            let nested = parent.as_ref().filter(|p| !p.is_empty() && dir.starts_with(&format!("{p}/")));
            let (name, indent) = match nested {
                Some(p) => (dir[p.len() + 1..].to_string(), 14.0),
                None => (dir.clone(), 0.0),
            };
            if !nested.is_some() {
                parent = Some(dir.clone());
            }
            let folded = needle.is_empty() && self.folded.get(&dir).copied().unwrap_or(members.len() > FOLD_ABOVE);
            let viewed = members.iter().filter(|&&i| files.files[i].viewed == FileViewed::Viewed).count();
            if !dir.is_empty() {
                out.push(Entry::Dir { dir: dir.clone(), name, indent, folded, files: members.len(), viewed });
            }
            if !folded {
                let fi = if dir.is_empty() { 0.0 } else { indent + 20.0 };
                out.extend(members.into_iter().map(|index| Entry::File { index, indent: fi }));
            }
        }
        out
    }

    /// Where `n` and `p` stop: files, and folded directories (↩ unfolds).
    fn stops(entries: &[Entry]) -> Vec<usize> {
        entries.iter().enumerate().filter(|(_, e)| matches!(e, Entry::File { .. } | Entry::Dir { folded: true, .. })).map(|(k, _)| k).collect()
    }

    fn entry_sel(&self, e: &Entry) -> Option<Sel> {
        match e {
            Entry::Dir { dir, .. } => Some(Sel::Dir(dir.clone())),
            Entry::File { index, .. } => self.files.as_ref().map(|f| Sel::File(f.files[*index].path.clone())),
        }
    }

    fn sel_entry(&self, entries: &[Entry]) -> Option<usize> {
        let sel = self.sel.as_ref()?;
        entries.iter().position(|e| self.entry_sel(e).as_ref() == Some(sel))
    }

    /// Show the file at `path`, its directory unfolded.
    pub(super) fn show(&mut self, path: &str) {
        if self.current.as_deref() != Some(path) {
            self.current = Some(path.to_string());
            self.cursor = None;
            self.top = 0.0;
        }
        self.sel = Some(Sel::File(path.to_string()));
        let dir = split_path(path).0.trim_end_matches('/').to_string();
        if self.entries().iter().any(|e| matches!(e, Entry::Dir { dir: d, folded: true, .. } if *d == dir)) {
            self.folded.insert(dir, false);
        }
    }

    /// The first file not viewed, in the tree's order, else the first.
    pub(super) fn show_first(&mut self) {
        let Some(files) = &self.files else {
            return;
        };
        let order = self.order();
        let first = order.iter().find(|&&i| files.files[i].viewed != FileViewed::Viewed).or(order.first()).map(|&i| files.files[i].path.clone());
        if let Some(p) = first {
            self.show(&p);
        }
    }

    /// Every file in the tree's order, folded or not.
    fn order(&self) -> Vec<usize> {
        let Some(files) = &self.files else {
            return Vec::new();
        };
        let mut v: Vec<usize> = (0..files.files.len()).collect();
        let key = |i: &usize| {
            let (d, n) = split_path(&files.files[*i].path);
            (d.trim_end_matches('/').to_string(), n.to_string())
        };
        v.sort_by_key(key);
        v
    }

    /// `n` (1) or `p` (-1): the next file or folded directory of the tree.
    pub(super) fn step_file(&mut self, dir: isize) {
        let entries = self.entries();
        let stops = Self::stops(&entries);
        if stops.is_empty() {
            return;
        }
        let at = self.sel_entry(&entries);
        let next = match at {
            None => Some(if dir > 0 { stops[0] } else { stops[stops.len() - 1] }),
            Some(e) => {
                if dir > 0 {
                    stops.iter().copied().find(|&s| s > e)
                } else {
                    stops.iter().rev().copied().find(|&s| s < e)
                }
            }
        };
        if let Some(k) = next {
            match &entries[k] {
                Entry::File { index, .. } => {
                    let p = self.files.as_ref().map(|f| f.files[*index].path.clone()).unwrap_or_default();
                    self.show(&p);
                }
                Entry::Dir { dir, .. } => self.sel = Some(Sel::Dir(dir.clone())),
            }
        }
    }

    /// Fold or unfold directory `dir`; the selection goes to it when it
    /// held the file selected.
    pub(super) fn toggle_dir(&mut self, dir: &str) {
        let entries = self.entries();
        let Some(Entry::Dir { folded, .. }) = entries.iter().find(|e| matches!(e, Entry::Dir { dir: d, .. } if d == dir)) else {
            return;
        };
        let now = !folded;
        self.folded.insert(dir.to_string(), now);
        if now && let Some(Sel::File(p)) = &self.sel
            && split_path(p).0.trim_end_matches('/') == dir
        {
            self.sel = Some(Sel::Dir(dir.to_string()));
        }
    }

    /// `v`: the file shown marked viewed or not, at once; marking it
    /// viewed goes on to the next file not viewed.
    pub(super) fn toggle_viewed(&mut self, path: &str, advance: bool, d: Option<&PullRequestDetail>, ctx: &Ctx) -> Reply {
        let gh = match self.writer(ctx) {
            Ok(gh) => gh,
            Err(why) => return self.refuse("Not marked.", why),
        };
        let Some(pr_id) = d.map(|d| d.summary.id.clone()) else {
            return self.refuse("Not marked.", "The pull request is still loading.");
        };
        let Some(i) = self.file_index(path) else {
            return Reply::Handled;
        };
        let Some(files) = self.files.as_mut() else {
            return Reply::Handled;
        };
        let before = files.files[i].viewed;
        let viewed = before != FileViewed::Viewed;
        files.files[i].viewed = if viewed { FileViewed::Viewed } else { FileViewed::Unviewed };
        self.viewed_seq += 1;
        let seq = self.viewed_seq;
        // The first mark of a file keeps what it was before any.
        let first = self.inflight.get(path).map_or(before, |&(_, b)| b);
        self.inflight.insert(path.to_string(), (seq, first));
        self.failed = None;
        let (n, p) = (self.number.unwrap_or_default(), path.to_string());
        ctx.run(Job::new(WRITE_LANE, "rv-viewed", move |_| Ok::<_, Error>((n, p.clone(), seq, gh.set_viewed(&pr_id, &p, viewed)))));
        if viewed && advance {
            self.next_unviewed(path);
        }
        Reply::Handled
    }

    /// The next file after `path` (in the tree's order, round to the
    /// first) not viewed; its directory unfolds.
    fn next_unviewed(&mut self, path: &str) {
        let Some(files) = &self.files else {
            return;
        };
        let order = self.order();
        let at = order.iter().position(|&i| files.files[i].path == path).unwrap_or(0);
        let next = (1..order.len()).map(|k| order[(at + k) % order.len()]).find(|&i| files.files[i].viewed != FileViewed::Viewed).map(|i| files.files[i].path.clone());
        if let Some(p) = next {
            self.show(&p);
        }
    }

    pub(super) fn filter_key(&mut self, key: &Key, m: Mods) -> Reply {
        let input = &mut self.filter;
        if m.cmd {
            match key {
                Key::Backspace => input.delete_to_start(),
                Key::Char(c) if c.eq_ignore_ascii_case("a") => input.select_all(),
                Key::Char(c) if c.eq_ignore_ascii_case("v") => return Reply::Paste,
                _ => return Reply::Ignored,
            }
            return Reply::Handled;
        }
        match key {
            Key::Escape => {
                self.filtering = false;
                return Reply::Handled;
            }
            Key::Enter => {
                self.filtering = false;
                if !matches!(self.sel, Some(Sel::File(_))) || self.sel_entry(&self.entries()).is_none() {
                    self.sel = None;
                    self.step_file(1);
                }
                return Reply::Handled;
            }
            Key::Down => self.step_file(1),
            Key::Up => self.step_file(-1),
            Key::Left => input.left(),
            Key::Right => input.right(),
            Key::Home => input.home(),
            Key::End => input.end(),
            Key::Backspace if m.alt => input.delete_word(),
            Key::Backspace => input.backspace(),
            Key::Delete => input.delete(),
            Key::Char(c) if !m.ctrl => input.insert(c),
            _ => {}
        }
        Reply::Handled
    }

    pub(super) fn totals(&self) -> Option<Totals> {
        let f = self.files.as_ref()?;
        Some(Totals { files: f.count(), viewed: f.viewed(), added: f.additions(), removed: f.deletions() })
    }

    /// How far the tree is scrolled: where the wheel left it while the
    /// selection stays, else only as far as keeps the selection in view.
    pub(super) fn tree_start(&self, room: f32) -> f32 {
        let (kept, from) = match &self.tree_top {
            Some((sel, top)) => (*sel == self.sel, *top),
            None => (false, 0.0),
        };
        if kept {
            return from;
        }
        // The selection moved: no further than brings it into view.
        match self.sel_entry(&self.entries()) {
            Some(k) => from.min(k as f32 * TREE_PITCH).max((k + 1) as f32 * TREE_PITCH - room),
            None => from,
        }
    }

    /// The tree's rows in view: where the wheel left them, or scrolled
    /// only as far as keeps the selection in view.
    pub(super) fn tree_view(&self, g: &Geometry, reading: bool) -> (TreeView, Vec<usize>) {
        let entries = self.entries();
        let room = g.tree_rows.h;
        let total = entries.len() as f32 * TREE_PITCH;
        let top = self.tree_start(room);
        let (mut v, slots) = self.tree_rows(&entries, room, top.clamp(0.0, (total - room).max(0.0)));
        if v.loading && !reading {
            v.loading = false;
            v.note = Some("The files were not read: GitHub can't be reached.".into());
        }
        (v, slots)
    }

    fn tree_rows(&self, entries: &[Entry], room: f32, tree_top: f32) -> (TreeView, Vec<usize>) {
        let files = self.files.as_ref();
        let sel = self.sel_entry(entries);
        let first = (tree_top / TREE_PITCH).floor() as usize;
        let mut rows = Vec::new();
        let mut slots = Vec::new();
        for (k, e) in entries.iter().enumerate().skip(first) {
            let y = k as f32 * TREE_PITCH - tree_top;
            if y + TREE_PITCH > room + 0.5 {
                break;
            }
            let slot = slots.len();
            let hit = (slot < TREE_SLOTS).then_some(TREE + slot as u8);
            slots.push(k);
            let kind = match e {
                Entry::Dir { name, indent, folded, files: n, viewed, .. } => {
                    TreeKind::Dir { name: name.clone(), indent: *indent, folded: *folded, count: folded.then(|| format!("{n} · {viewed} viewed")) }
                }
                Entry::File { index, indent } => {
                    let Some(f) = files.map(|fs| &fs.files[*index]) else {
                        continue;
                    };
                    TreeKind::File {
                        status: status_of(f),
                        name: split_path(&f.path).1.to_string(),
                        indent: *indent,
                        added: f.additions,
                        removed: f.deletions,
                        viewed: f.viewed == FileViewed::Viewed,
                    }
                }
            };
            let box_hit = matches!(e, Entry::File { .. }).then_some(TREE_BOX + slot as u8).filter(|_| slot < TREE_SLOTS);
            rows.push((y, TreeRow { kind, selected: sel == Some(k), hit, box_hit }));
        }
        let note = (self.files.is_some() && entries.is_empty()).then(|| {
            if self.filter.text.trim().is_empty() { "No files changed.".to_string() } else { format!("No file matches “{}”.", self.filter.text.trim()) }
        });
        let view = TreeView {
            totals: self.totals(),
            filter: self.filter.view(self.filtering, "Filter files"),
            filter_hit: FILTER,
            rows,
            loading: self.files.is_none() && self.files_error.is_none(),
            note: note.or_else(|| self.files_error.as_ref().filter(|_| self.files.is_none()).map(|e| format!("Files not read: {e}"))),
        };
        (view, slots)
    }

    pub(super) fn file_head(&self) -> FileHead {
        let path = self.current.clone().unwrap_or_default();
        let (dir, name) = split_path(&path);
        let f = self.file_index(&path).and_then(|i| self.files.as_ref().map(|fs| &fs.files[i]));
        let is_viewed = f.is_some_and(|f| f.viewed == FileViewed::Viewed);
        FileHead {
            status: f.map(status_of),
            dir: dir.to_string(),
            name: name.to_string(),
            added: f.map_or(0, |f| f.additions),
            removed: f.map_or(0, |f| f.deletions),
            comment: ActionView { button: ButtonView { icon: Some(Icon::Comment), ..button("Comment", Some("c"), ButtonKind::Ghost) }, action: COMMENT },
            viewed: ActionView { button: button("Viewed", Some("v"), ButtonKind::Default), action: VIEWED },
            is_viewed,
        }
    }

    /// The row after the last of a file: the next file, or the end.
    pub(super) fn next_row(&self) -> Row {
        let entries = self.entries();
        let stops = Self::stops(&entries);
        let at = self.sel_entry(&entries);
        let files = self.files.as_ref();
        let next = stops.iter().copied().find(|&s| at.is_none_or(|a| s > a)).and_then(|k| match &entries[k] {
            Entry::File { index, .. } => files.map(|f| &f.files[*index]),
            _ => None,
        });
        match next {
            Some(f) => Row::Next { status: status_of(f), path: f.path.clone(), added: f.additions, removed: f.deletions, hit: NEXT },
            None => Row::End("The last file. Submit the review from the bar below.".into()),
        }
    }
}
