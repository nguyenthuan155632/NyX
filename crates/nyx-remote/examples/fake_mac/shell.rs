//! Something like a shell: it echoes what is typed and knows a few commands.

use std::collections::VecDeque;

use nyx_remote::{Picture, TermColor, TermCursor, TermHistory, TermInput, TermKey, TermLine, TermRun, TermScreen};

use crate::gallery::Gallery;

/// Wider than a phone, as a window on a Mac is.
const COLS: u32 = 120;
const ROWS: u32 = 32;
/// Lines above the screen, before the oldest go.
const KEPT: usize = 3000;
const HELP: &str = "commands: seq N, colours, wide, long, pictures, thumbs N, sleep, vim, clear, echo TEXT, exit";

pub struct Shell {
    /// The name of the folder, before the prompt.
    place: String,
    printed: VecDeque<TermLine>,
    /// How many lines are gone already.
    gone: u64,
    input: Vec<char>,
    /// Where the cursor is in it.
    at: usize,
    before: Vec<String>,
    recalled: usize,
    /// What runs, and keeps the prompt away.
    pub running: Option<String>,
    revision: u64,
    gallery: Gallery,
}

/// What came of an input.
#[derive(PartialEq)]
pub enum Outcome {
    Shown,
    Exit,
}

impl Shell {
    pub fn new(place: &str) -> Self {
        let mut shell =
            Self { place: place.into(), printed: VecDeque::new(), gone: 0, input: vec![], at: 0, before: vec![], recalled: 0, running: None, revision: 1, gallery: Gallery::default() };
        shell.print(vec![run(HELP, TermColor::Ansi { index: 8 })]);
        shell
    }

    /// One that shows two pictures already.
    pub fn with_pictures(place: &str) -> Self {
        let mut shell = Self::new(place);
        shell.submit("pictures");
        shell
    }

    pub fn running(place: &str, command: &str) -> Self {
        let mut shell = Self::new(place);
        shell.submit(command);
        shell.running = Some(command.into());
        shell
    }

    pub fn print(&mut self, runs: Vec<TermRun>) {
        self.printed.push_back(TermLine { runs, wrapped: false });
        while self.printed.len() > KEPT {
            self.printed.pop_front();
            self.gone += 1;
            self.gallery.forget(self.gone);
        }
        self.revision += 1;
    }

    fn say(&mut self, text: &str) {
        self.print(vec![run(text, TermColor::Default)]);
    }

    fn prompt(&self) -> TermLine {
        let mut runs = vec![TermRun { bold: true, ..run(&self.place, TermColor::Ansi { index: 6 }) }, run(" ❯ ", TermColor::Ansi { index: 2 })];
        runs.extend(cells(&self.input.iter().collect::<String>()));
        TermLine { runs, wrapped: false }
    }

    /// Every line there is, with the prompt.
    fn lines(&self) -> Vec<TermLine> {
        let mut lines: Vec<_> = self.printed.iter().cloned().collect();
        lines.push(if self.running.is_some() { TermLine::default() } else { self.prompt() });
        lines
    }

    fn top(&self) -> u64 {
        self.gone + (self.printed.len() as u64 + 1).saturating_sub(ROWS.into())
    }

    pub fn screen(&self) -> TermScreen {
        let lines = self.lines();
        let above = (self.top() - self.gone) as usize;
        let typed: String = self.input[..self.at].iter().collect();
        let col = if self.running.is_some() { 0 } else { width(&self.place) + 3 + width(&typed) };
        let cursor = TermCursor { row: (lines.len() - 1 - above) as u32, col, ..TermCursor::default() };
        let (pictures, pictures_left_out) = self.gallery.within(self.top(), ROWS);
        let (top, lines) = (self.top(), lines[above..].to_vec());
        TermScreen { cols: COLS, rows: ROWS, top, lines, cursor, history_size: above as u32, revision: self.revision, pictures, pictures_left_out }
    }

    pub fn history(&self, before: u64, count: u32) -> TermHistory {
        let range = TermHistory::range(before, count, self.gone..self.top());
        let first = range.start;
        let (pictures, pictures_left_out) = self.gallery.within(first, (range.end - first) as u32);
        TermHistory { first, lines: range.map(|line| self.printed[(line - self.gone) as usize].clone()).collect(), pictures, pictures_left_out }
    }

    pub fn picture(&self, id: &str, max: u32) -> Result<Picture, String> {
        self.gallery.picture(id, max)
    }

    /// As an agent shows two that it read: each with a line around it. After the
    /// first time they are small ones.
    fn pictures(&mut self) {
        self.print(vec![run("  Read ", TermColor::Default), TermRun { bold: true, ..run("2", TermColor::Default) }, run(" files", TermColor::Default)]);
        let (line, mut col, small) = (self.gone + self.printed.len() as u64 + 1, 3, !self.gallery.is_new());
        let mut frames = Vec::new();
        for _ in 0..2 {
            let (cols, rows) = self.gallery.put(line, col, small);
            col += cols + 2;
            frames.push((cols as usize, rows));
        }
        let row = |left: &str, fill: &str, right: &str| frames.iter().map(|(cols, _)| format!("{left}{}{right}", fill.repeat(*cols))).collect::<String>();
        self.say(&format!("  {}", row("╭", "─", "╮")));
        (0..frames[0].1).for_each(|_| self.say(&format!("  {}", row("│", " ", "│"))));
        self.say(&format!("  {}", row("╰", "─", "╯")));
    }

    /// As a program that shows a folder does: so many that not all are told of.
    fn thumbs(&mut self, count: u32) {
        let mut left = count;
        while left > 0 {
            let line = self.gone + self.printed.len() as u64;
            let mut rows = 0;
            for at in 0..left.min(COLS / 7) {
                rows = self.gallery.put(line, at * 7, true).1;
            }
            left = left.saturating_sub(COLS / 7);
            (0..rows).for_each(|_| self.print(Vec::new()));
        }
    }

    pub fn input(&mut self, input: TermInput) -> Outcome {
        self.revision += 1;
        match input {
            TermInput::Type(text) => self.insert(&text),
            TermInput::Paste(text) => {
                let mut lines = text.split('\n').peekable();
                while let Some(line) = lines.next() {
                    self.insert(line);
                    if lines.peek().is_some() && self.enter() == Outcome::Exit {
                        return Outcome::Exit;
                    }
                }
            }
            TermInput::Key { key, ctrl, .. } => return self.key(key, ctrl),
        }
        Outcome::Shown
    }

    fn insert(&mut self, text: &str) {
        if self.running.is_some() {
            return self.say(text);
        }
        for c in text.chars().filter(|c| !c.is_control()) {
            self.input.insert(self.at, c);
            self.at += 1;
        }
    }

    fn key(&mut self, key: TermKey, ctrl: bool) -> Outcome {
        match key {
            TermKey::Character('c') if ctrl => {
                let line = if self.running.take().is_some() { TermLine::default() } else { self.prompt() };
                self.print([line.runs, vec![run("^C", TermColor::Default)]].concat());
                self.set("");
            }
            TermKey::Character('l') if ctrl => self.clear(),
            TermKey::Character('u') if ctrl => self.set(""),
            TermKey::Character('a') if ctrl => self.at = 0,
            TermKey::Character('e') if ctrl => self.at = self.input.len(),
            TermKey::Character('d') if ctrl && self.input.is_empty() => return Outcome::Exit,
            _ if self.running.is_some() => {}
            TermKey::Enter => return self.enter(),
            TermKey::Backspace if self.at > 0 => {
                self.at -= 1;
                self.input.remove(self.at);
            }
            TermKey::Delete if self.at < self.input.len() => _ = self.input.remove(self.at),
            TermKey::Left => self.at = self.at.saturating_sub(1),
            TermKey::Right => self.at = (self.at + 1).min(self.input.len()),
            TermKey::Home => self.at = 0,
            TermKey::End => self.at = self.input.len(),
            TermKey::Up => self.recall(self.recalled.saturating_sub(1)),
            TermKey::Down => self.recall(self.recalled + 1),
            TermKey::Tab => self.insert("tab-completed "),
            TermKey::Esc => self.set(""),
            _ => {}
        }
        Outcome::Shown
    }

    fn set(&mut self, text: &str) {
        self.input = text.chars().collect();
        self.at = self.input.len();
    }

    fn recall(&mut self, which: usize) {
        self.recalled = which.min(self.before.len());
        let line = self.before.get(self.recalled).cloned().unwrap_or_default();
        self.set(&line);
    }

    fn clear(&mut self) {
        self.gone += self.printed.len() as u64;
        self.printed.clear();
        self.gallery.forget(self.gone);
    }

    fn enter(&mut self) -> Outcome {
        let line: String = self.input.iter().collect();
        self.submit(&line)
    }

    fn submit(&mut self, line: &str) -> Outcome {
        self.set(line);
        let prompt = self.prompt();
        self.print(prompt.runs);
        self.set("");
        if !line.trim().is_empty() {
            self.before.push(line.into());
        }
        self.recalled = self.before.len();
        let (command, rest) = line.trim().split_once(' ').unwrap_or((line.trim(), ""));
        match command {
            "" => {}
            "seq" => (1..=rest.parse().unwrap_or(100).min(20_000)).for_each(|n: u32| self.say(&n.to_string())),
            "colours" | "colors" => self.colours(),
            "wide" => self.print(cells("Tiếng Việt có dấu, 日本語の行 and an emoji 🎉 in one line")),
            "long" => self.say(&(1..=24).map(|n| format!("col{:03}", n * 5)).collect::<Vec<_>>().join("")[..COLS as usize]),
            "pictures" => self.pictures(),
            "thumbs" => self.thumbs(rest.parse().unwrap_or(150).min(1000)),
            "sleep" | "vim" => self.running = Some(line.trim().into()),
            "clear" => self.clear(),
            "echo" => self.print(cells(rest)),
            "help" => self.say(HELP),
            "exit" => return Outcome::Exit,
            other => self.print(vec![run("zsh: ", TermColor::Default), run(&format!("command not found: {other}"), TermColor::Ansi { index: 1 })]),
        }
        Outcome::Shown
    }

    fn colours(&mut self) {
        for first in [0, 8] {
            let blocks = (first..first + 8).map(|index| TermRun { bg: TermColor::Ansi { index }, ..run(&format!(" {index:2} "), TermColor::Default) });
            self.print(blocks.collect());
        }
        let shades = (0..32).map(|n| TermRun { bg: TermColor::Rgb { value: (n * 8) << 16 | (255 - n * 8) << 8 | 0x80 }, ..run(" ", TermColor::Default) });
        self.print(shades.collect());
        let plain = |text: &str| run(text, TermColor::Default);
        self.print(vec![
            TermRun { bold: true, ..plain("bold ") },
            TermRun { italic: true, ..plain("italic ") },
            TermRun { underline: true, ..plain("underline ") },
            TermRun { dim: true, ..plain("dim ") },
            TermRun { strike: true, ..plain("strike") },
            plain(" "),
            TermRun { inverse: true, ..plain("inverse") },
        ]);
    }
}

pub fn run(text: &str, fg: TermColor) -> TermRun {
    TermRun { text: text.into(), fg, ..TermRun::default() }
}

/// Good enough for what is typed here.
fn is_wide(c: char) -> bool {
    matches!(c as u32, 0x1100..=0x115f | 0x2e80..=0xa4cf | 0xac00..=0xd7a3 | 0xf900..=0xfaff | 0xff00..=0xff60 | 0x1f300..=0x1faff)
}

fn width(text: &str) -> u32 {
    text.chars().map(|c| if is_wide(c) { 2 } else { 1 }).sum()
}

/// Wide characters are in runs of their own.
fn cells(text: &str) -> Vec<TermRun> {
    let mut runs: Vec<TermRun> = Vec::new();
    for c in text.chars() {
        match runs.last_mut() {
            Some(last) if last.wide == is_wide(c) => last.text.push(c),
            _ => runs.push(TermRun { wide: is_wide(c), ..run(&c.to_string(), TermColor::Default) }),
        }
    }
    runs
}
