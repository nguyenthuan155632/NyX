use super::*;

impl Editor {
    /// Saves, unless the file changed on disk: then asks first. Whether the
    /// file now holds the text.
    pub fn save(&mut self) -> bool {
        self.save_then(false)
    }

    /// Saves, and with `quit` quits once saved (also after the question
    /// about a file changed on disk).
    pub(super) fn save_then(&mut self, quit: bool) -> bool {
        let saved = match self.doc.disk(false) {
            Some(Disk::Changed(bytes, stamp)) if bytes != self.doc.encode() => {
                if self.edited() {
                    self.disk_note = Some(DiskNote::Changed);
                    self.mode = Mode::Conflict { quit };
                    return false;
                }
                // Nothing of ours to write over the newer file.
                self.reload(bytes, stamp)
            }
            // Changed into what the buffer holds: nothing to ask.
            Some(Disk::Changed(bytes, stamp)) => {
                self.doc.based_on(&bytes, stamp);
                self.write()
            }
            // Changed into a file too large to read: ask, edited or not.
            Some(Disk::TooBig(_)) => {
                self.disk_note = Some(DiskNote::Changed);
                self.mode = Mode::Conflict { quit };
                return false;
            }
            _ => self.write(),
        };
        if !saved {
            return false;
        }
        if quit {
            self.quit = true;
        }
        true
    }

    fn write(&mut self) -> bool {
        match self.doc.save() {
            Ok(()) => {
                self.saved_id = self.state_id();
                self.group_break = true;
                self.disk_note = None;
                self.set_message("Saved", Tone::Good);
                true
            }
            Err(err) => {
                self.set_message(format!("Cannot save: {err}"), Tone::Error);
                false
            }
        }
    }

    /// The file changed on disk and the buffer has changes: (O)verwrite,
    /// (R)eload and lose them, or Esc.
    pub(super) fn conflict_key(&mut self, key: Key, quit: bool) {
        let plain = key.mods.base() == Mods::NONE;
        match key.code {
            Code::Char('o' | 'O') if plain => {
                self.mode = Mode::Edit;
                if self.write() && quit {
                    self.quit = true;
                }
            }
            Code::Char('r' | 'R') if plain => {
                self.mode = Mode::Edit;
                let ok = match self.doc.read_now() {
                    Ok((bytes, stamp)) => self.reload(bytes, stamp),
                    Err(err) => {
                        self.reload_failed = true;
                        self.set_message(format!("Cannot reload: {err}"), Tone::Error);
                        false
                    }
                };
                if ok && quit {
                    self.quit = true;
                }
            }
            Code::Esc => self.mode = Mode::Edit,
            // Closing while asking: the answer then closes too.
            Code::Char('w' | 'W' | 'q' | 'Q') if matches!(key.mods.base(), Mods::CMD | Mods::CTRL) => {
                self.mode = Mode::Conflict { quit: true };
            }
            _ => {}
        }
    }

    /// Looks whether the file changed on disk (a stat; it is read only when
    /// that has changed since the last look) and acts: a buffer without
    /// changes is reloaded, one with changes gets a notice.
    pub fn check_disk(&mut self) {
        // The changes that held a reload back are undone: read it now. A
        // reload that failed is not tried again until the file changes.
        if self.disk_note == Some(DiskNote::Changed) && !self.edited() && !self.reload_failed {
            self.doc.look_again();
        }
        let Some(disk) = self.doc.disk(true) else {
            return;
        };
        self.reload_failed = false;
        match disk {
            Disk::Same => self.disk_note = None,
            Disk::Gone => self.disk_note = Some(DiskNote::Deleted),
            Disk::TooBig(size) => {
                self.disk_note = Some(DiskNote::Changed);
                if !self.edited() {
                    self.reload_failed = true;
                    self.set_message(format!("Cannot reload: {}", OpenError::TooBig(size)), Tone::Error);
                }
            }
            Disk::Changed(bytes, stamp) => {
                if bytes == self.doc.encode() {
                    // Changed into what the buffer holds.
                    self.doc.based_on(&bytes, stamp);
                    self.saved_id = self.state_id();
                    self.disk_note = None;
                } else if self.edited() {
                    self.disk_note = Some(DiskNote::Changed);
                } else {
                    self.reload(bytes, stamp);
                }
            }
        }
    }

    /// Puts `bytes`, the file as read now, in the buffer as one undo step
    /// (undo gives back what was there). The cursor keeps its line and
    /// column, the view its place.
    fn reload(&mut self, bytes: Vec<u8>, stamp: Stamp) -> bool {
        let fresh = match Doc::from_bytes(self.doc.path.clone(), bytes.clone()) {
            Ok(doc) => doc,
            Err(err) => {
                self.disk_note = Some(DiskNote::Changed);
                self.reload_failed = true;
                self.set_message(format!("Cannot reload: {err}"), Tone::Error);
                return false;
            }
        };
        let rope = &self.doc.rope;
        let line_col = |p: usize| {
            let line = rope.char_to_line(p);
            (line, p - rope.line_to_char(line))
        };
        let (head, anchor) = (line_col(self.sel.head), line_col(self.sel.anchor));
        let view = (self.top, self.top_row, self.left);
        let old: String = rope.to_string();
        let new: String = fresh.rope.to_string();
        // Only what differs: a small undo step, and colours kept elsewhere.
        let prefix = old.bytes().zip(new.bytes()).take_while(|(a, b)| a == b).count();
        let prefix = (0..=prefix).rev().find(|&i| old.is_char_boundary(i) && new.is_char_boundary(i)).unwrap_or(0);
        let room = old.len().min(new.len()) - prefix;
        let suffix = old.bytes().rev().zip(new.bytes().rev()).take(room).take_while(|(a, b)| a == b).count();
        let suffix = (0..=suffix)
            .rev()
            .find(|&i| old.is_char_boundary(old.len() - i) && new.is_char_boundary(new.len() - i))
            .unwrap_or(0);
        let from = text::byte_to_char(&old, prefix);
        let to = from + old[prefix..old.len() - suffix].chars().count();
        let before = self.sel;
        let mut changes = Vec::new();
        self.replace(&mut changes, from..to, &new[prefix..new.len() - suffix]);
        self.group_break = true;
        let format = [(self.doc.ending, self.doc.bom), (fresh.ending, fresh.bom)];
        let id = self.state_id();
        self.commit(changes, before, Kind::Other);
        // Undo puts the old line ending and byte order mark back too; a
        // change of only those is a step of its own.
        if format[0] != format[1] {
            if self.state_id() == id {
                let id = self.next_id;
                self.next_id += 1;
                let sel = self.sel;
                self.history -= self.redo.iter().map(step_bytes).sum::<usize>();
                self.redo.clear();
                self.undo.push(Step { changes: Vec::new(), before: sel, after: sel, kind: Kind::Other, id, format: None });
            }
            if let Some(step) = self.undo.last_mut() {
                step.format = Some(format);
            }
        }
        self.saved_id = self.state_id();
        self.doc.ending = fresh.ending;
        self.doc.bom = fresh.bom;
        self.doc.indent = fresh.indent;
        self.doc.bytes = fresh.bytes;
        self.doc.based_on(&bytes, stamp);
        let rope = &self.doc.rope;
        let at = |(line, col): (usize, usize)| {
            let line = line.min(rope.len_lines() - 1);
            let pos = rope.line_to_char(line) + col.min(text::line_len(rope, line));
            // Not inside a grapheme cluster.
            let text = text::line_text(rope, line);
            let start = rope.line_to_char(line);
            let byte = text::char_to_byte(&text, pos - start);
            let byte = text.grapheme_indices(true).map(|(i, _)| i).take_while(|&i| i <= byte).last().unwrap_or(0);
            start + text::byte_to_char(&text, if pos - start >= text::line_len(rope, line) { text.len() } else { byte })
        };
        self.sel = Sel { anchor: at(anchor), head: at(head) };
        (self.top, self.top_row, self.left) = view;
        self.clamp_top();
        (self.top, self.top_row) = (self.top, self.top_row).min(self.max_top());
        self.scroll_to_cursor();
        self.goal = None;
        self.drag = None;
        self.disk_note = None;
        self.look_again();
        if self.mode == Mode::Find {
            self.search(false);
        }
        self.set_message("Reloaded", Tone::Good);
        true
    }

    pub(super) fn close(&mut self) {
        if self.modified() {
            self.mode = Mode::Close;
        } else {
            self.quit = true;
        }
    }

    pub(super) fn close_key(&mut self, key: Key) {
        let save = key.code == Code::Enter || (key.code == Code::Char('s') && (key.mods.cmd() || key.mods.ctrl()));
        if save {
            self.mode = Mode::Edit;
            self.save_then(true);
        } else if matches!(key.code, Code::Char('d' | 'D')) && key.mods.base() == Mods::NONE {
            self.quit = true;
        } else if key.code == Code::Esc {
            self.mode = Mode::Edit;
        }
    }
}
