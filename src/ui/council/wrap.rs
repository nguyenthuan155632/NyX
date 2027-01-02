//! Text in lines. Words are measured one by one, as the same words come again
//! and again, and what was broken into lines once is kept.

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;

use unicode_segmentation::UnicodeSegmentation;

use super::colors::Ink;
use crate::scene::{Font, Measure};

/// A part of a text with its own look.
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub text: String,
    pub font: Font,
    pub ink: Ink,
}

impl Span {
    pub fn new(text: impl Into<String>, ink: Ink) -> Self {
        Self { text: text.into(), font: Font::Ui, ink }
    }

    pub fn bold(self) -> Self {
        Self { font: Font::UiMedium, ..self }
    }

    pub fn mono(self) -> Self {
        Self { font: Font::Mono, ..self }
    }
}

/// A part of one span on one line.
#[derive(Clone, Debug, PartialEq)]
pub struct Bit {
    pub span: usize,
    pub range: Range<usize>,
    pub x: f32,
    pub w: f32,
}

pub type Lines = Rc<Vec<Vec<Bit>>>;

/// Broken texts. Those that were not asked for since the last turn are let go.
#[derive(Debug, Default)]
pub struct Wraps {
    now: HashMap<u64, Lines>,
    before: HashMap<u64, Lines>,
}

impl Wraps {
    /// A new layout begins.
    pub fn turn(&mut self) {
        if !self.now.is_empty() {
            self.before = std::mem::take(&mut self.now);
        }
    }

    pub fn lines(&mut self, m: &mut dyn Measure, spans: &[Span], size: f32, max: f32) -> Lines {
        let mut h = DefaultHasher::new();
        (size.to_bits(), max.to_bits(), spans.len()).hash(&mut h);
        for s in spans {
            (&s.text, s.font).hash(&mut h);
        }
        let key = h.finish();
        if let Some(lines) = self.now.get(&key) {
            return lines.clone();
        }
        let lines = self.before.remove(&key).unwrap_or_else(|| Rc::new(wrap(m, spans, size, max)));
        self.now.insert(key, lines.clone());
        lines
    }
}

/// Breaks `spans` between words, and in a word only where it is wider than a
/// line. There is always one line, and no line is wider than `max` unless one
/// letter is.
pub fn wrap(m: &mut dyn Measure, spans: &[Span], size: f32, max: f32) -> Vec<Vec<Bit>> {
    let mut lines: Vec<Vec<Bit>> = vec![Vec::new()];
    let mut x = 0.0;
    for (n, span) in spans.iter().enumerate() {
        for (at, word) in span.text.split_word_bound_indices() {
            if matches!(word, "\n" | "\r\n") {
                lines.push(Vec::new());
                x = 0.0;
                continue;
            }
            let blank = word.chars().all(char::is_whitespace);
            let w = m.text_width(word, span.font, size);
            // A mark such as a comma stays with the word before it, by taking
            // that word with it to the next line.
            if x + w > max && !blank && x > 0.0 {
                let line = lines.last_mut().expect("there is always a line");
                let fits = line.last().is_some_and(|b| b.w + w <= max);
                let moved = (fits && glued(line, spans, n, at)).then(|| line.split_off(line.len() - 1));
                lines.push(Vec::new());
                x = 0.0;
                for bit in moved.into_iter().flatten() {
                    x = add(&mut lines, Bit { x, ..bit });
                }
            }
            if w <= max || blank {
                // A space at the start of a line that was broken is left out.
                if !(blank && x == 0.0 && lines.len() > 1 && span.text[..at].chars().next_back().is_none_or(|c| c != '\n')) {
                    x = add(&mut lines, Bit { span: n, range: at..at + word.len(), x, w });
                }
                continue;
            }
            for (i, g) in word.grapheme_indices(true) {
                let w = m.text_width(g, span.font, size);
                if x + w > max && x > 0.0 {
                    lines.push(Vec::new());
                    x = 0.0;
                }
                x = add(&mut lines, Bit { span: n, range: at + i..at + i + g.len(), x, w });
            }
        }
    }
    lines.into_iter().map(|line| joined(line, spans)).collect()
}

/// If what comes at `at` of span `n` belongs to the last word of the line.
fn glued(line: &[Bit], spans: &[Span], n: usize, at: usize) -> bool {
    line.len() > 1
        && line.last().is_some_and(|b| {
            let blank = |b: &Bit| spans[b.span].text[b.range.clone()].chars().all(char::is_whitespace);
            let next = spans[n].text[at..].chars().next();
            b.span == n && b.range.end == at && !blank(b) && blank(&line[line.len() - 2]) && next.is_some_and(|c| c.is_ascii_punctuation() && !"([{\"'".contains(c))
        })
}

fn add(lines: &mut [Vec<Bit>], bit: Bit) -> f32 {
    let end = bit.x + bit.w;
    lines.last_mut().expect("there is always a line").push(bit);
    end
}

/// Neighbours of one span become one piece; spaces at the end go.
fn joined(line: Vec<Bit>, spans: &[Span]) -> Vec<Bit> {
    let mut out: Vec<Bit> = Vec::new();
    for bit in line {
        match out.last_mut() {
            Some(last) if last.span == bit.span && last.range.end == bit.range.start => {
                last.range.end = bit.range.end;
                last.w += bit.w;
            }
            _ => out.push(bit),
        }
    }
    while let Some(last) = out.last_mut() {
        let text = &spans[last.span].text[last.range.clone()];
        let kept = text.trim_end().len();
        if kept > 0 {
            last.range.end = last.range.start + kept;
            break;
        }
        out.pop();
    }
    out
}

/// The lines of a text that is being written: every byte is in one of them,
/// but for the ends of lines, so that the caret has a place everywhere.
pub fn rows(m: &mut dyn Measure, text: &str, font: Font, size: f32, max: f32) -> Vec<Range<usize>> {
    let (mut out, mut from, mut x) = (Vec::new(), 0, 0.0);
    for (at, word) in text.split_word_bound_indices() {
        if matches!(word, "\n" | "\r\n") {
            out.push(from..at);
            (from, x) = (at + word.len(), 0.0);
            continue;
        }
        let w = m.text_width(word, font, size);
        let blank = word.chars().all(char::is_whitespace);
        if x + w > max && x > 0.0 && !blank {
            out.push(from..at);
            (from, x) = (at, 0.0);
        }
        if w <= max || blank {
            x += w;
            continue;
        }
        for (i, g) in word.grapheme_indices(true) {
            let w = m.text_width(g, font, size);
            if x + w > max && x > 0.0 {
                out.push(from..at + i);
                (from, x) = (at + i, 0.0);
            }
            x += w;
        }
    }
    out.push(from..text.len());
    out
}

/// `text`, with "…" at its end where it is wider than `max`.
pub fn cut(m: &mut dyn Measure, text: &str, font: Font, size: f32, max: f32) -> String {
    let text = text.split('\n').next().unwrap_or_default();
    if m.text_width(text, font, size) <= max {
        return text.to_owned();
    }
    let ends: Vec<usize> = text.grapheme_indices(true).map(|(i, _)| i).collect();
    let fit = ends.partition_point(|&end| m.text_width(&format!("{}…", text[..end].trim_end()), font, size) <= max);
    match fit {
        0 => String::new(),
        n => format!("{}…", text[..ends[n - 1]].trim_end()),
    }
}
