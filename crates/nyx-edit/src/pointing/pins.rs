//! What was given out of the text, followed for as long as it is the same.

use std::ops::Range;

use ropey::Rope;

use super::door::{Got, Take, Taken, What};
use super::view::Part;
use crate::editor::Editor;
use crate::text;

/// Most that are followed: NyX points at three things at once, and says when
/// it needs one no more. The oldest gives way.
const MOST: usize = 16;

/// The most lines and characters given out at once, whatever is asked for.
const LINES: usize = 200;
const CHARS: usize = 20_000;

#[derive(Default)]
pub struct Pins {
    count: u64,
    all: Vec<Pin>,
}

struct Pin {
    id: u64,
    chars: Range<usize>,
    /// All of the lines it is on, without the break after the last.
    lines: Range<usize>,
}

impl Pins {
    pub(super) fn iter(&self) -> impl Iterator<Item = (u64, Range<usize>)> {
        self.all.iter().map(|pin| (pin.id, pin.chars.clone()))
    }

    fn add(&mut self, chars: Range<usize>, lines: Range<usize>) -> u64 {
        if self.all.len() == MOST {
            self.all.remove(0);
        }
        self.count += 1;
        self.all.push(Pin { id: self.count, chars, lines });
        self.count
    }

    pub(super) fn drop(&mut self, id: u64) {
        self.all.retain(|pin| pin.id != id);
    }

    /// `removed` chars at `at` became `inserted` ones, in what is `rope` now.
    /// A pin goes along when its lines are moved, and is gone when any of
    /// them is another now, also when that is undone.
    pub(crate) fn edited(&mut self, rope: &Rope, at: usize, removed: usize, inserted: usize) {
        self.all.retain_mut(|pin| {
            let lines = pin.lines.clone();
            if at >= lines.end {
                // After it: the last line still ends there.
                return rope.get_char(lines.end).is_none_or(|c| c == '\n');
            }
            if at + removed > lines.start {
                return false;
            }
            let moved = |p: usize| p - removed + inserted;
            (pin.chars, pin.lines) = (moved(pin.chars.start)..moved(pin.chars.end), moved(lines.start)..moved(lines.end));
            // Before it: the first line still starts there.
            pin.lines.start == 0 || rope.char(pin.lines.start - 1) == '\n'
        });
    }
}

/// Gives out what `ask` is about, and pins it. The pin is told of first in
/// what is told as number `seq`.
pub(super) fn take(ed: &mut Editor, ask: &Take, seq: u64) -> Got {
    if ask.rev != ed.version {
        return Got::Moved;
    }
    let rope = ed.rope();
    let all = match &ask.what {
        What::Line(line) if *line < rope.len_lines() => rope.line_to_char(*line)..text::line_end(rope, *line),
        What::Chars { chars, .. } if chars.start < chars.end && chars.end <= rope.len_chars() => chars.clone(),
        _ => return Got::Nothing,
    };
    let (first, last) = Part::of(ed, all.clone(), false).lines;
    let near = if let What::Chars { near, .. } = ask.what { near.clamp(first, last) } else { first };
    let end = all.end.min(text::line_end(rope, last));
    let line = |n: usize| rope.line_to_char(n).max(all.start)..text::line_end(rope, n).min(end);
    // From the line that is pointed at outwards, as much as fits.
    let most = (ask.most.lines.min(LINES), ask.most.chars.min(CHARS));
    let whole = line(near);
    let mut chars = whole.start..whole.end.min(whole.start + most.1);
    let (mut from, mut to) = (near, near);
    let mut grows = chars == whole;
    while grows {
        grows = false;
        let fits = |c: &Range<usize>, lines: usize| lines <= most.0 && c.len() <= most.1;
        if to < last {
            let more = chars.start..line(to + 1).end;
            if fits(&more, to + 2 - from) {
                (chars, to, grows) = (more, to + 1, true);
            }
        }
        if from > first {
            let more = line(from - 1).start..chars.end;
            if fits(&more, to + 2 - from) {
                (chars, from, grows) = (more, from - 1, true);
            }
        }
    }
    let given = rope.slice(chars.clone()).to_string();
    if given.trim().is_empty() {
        return Got::Nothing;
    }
    let cut = chars != (all.start..end);
    let lines = rope.line_to_char(from)..text::line_end(rope, to);
    let file = crate::tty::absolute(&ed.doc.path);
    let pin = ed.pins.add(chars.clone(), lines);
    Got::Taken(Taken { pin, seq, rev: ed.version, chars, lines: (from, to), unsaved: ed.modified(), cut, file, text: given })
}
