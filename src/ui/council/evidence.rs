//! What was run and read: each piece with who saw it, what it touches, and
//! whose mind it changed.

use super::act::{CouncilAct, Follow};
use super::cards::{empty, experiment};
use super::colors::Ink;
use super::pen::{BODY, Pen, SMALL};
use super::view::{By, CouncilView, PieceView};
use super::wrap::Span;

/// Lines of output that are shown here.
pub const OUTPUT: usize = 60;
/// As long as it is not chosen.
const SHORT: usize = 4;

pub fn draw(p: &mut Pen, v: &CouncilView) {
    let e = &v.evidence;
    if e.pieces.is_empty() && e.running.is_empty() {
        return empty(p, "No evidence yet.", "It comes from commands that NyX saw end, from files and pages, and from what you point at.");
    }
    p.gap(12.0);
    p.within(16.0, 16.0, |p| {
        for x in &e.running {
            experiment(p, x);
            p.gap(8.0);
        }
        for (n, piece) in e.pieces.iter().enumerate() {
            if n > 0 {
                p.gap(10.0);
                p.rule();
                p.gap(10.0);
            }
            draw_piece(p, v, piece);
        }
    });
    p.gap(14.0);
}

fn draw_piece(p: &mut Pen, v: &CouncilView, e: &PieceView) {
    let (top, s) = (p.y, p.s());
    p.strong(&e.title, BODY, Ink::Text);
    let by = match e.by {
        By::Lane(n) | By::Whisper(n) | By::Asks(n) => v.who(n),
        By::You => ("You", Ink::You),
        By::Nyx => ("NyX", Ink::Dim),
    };
    p.text(&[Span::new(by.0, by.1).bold(), Span::new(format!("  {}", e.seen), if e.told { Ink::Need } else { Ink::Dim })], SMALL, 3);
    let head = crate::scene::Rect::new(p.x, top, p.w, (p.y - top).max(super::pen::TARGET * s));
    p.sheet.hit(head, CouncilAct::Follow(Follow::Evidence(e.id.clone())));
    if !e.shows.is_empty() {
        p.gap(3.0);
        p.para(&e.shows, 12.5, Ink::Text);
    }
    if let Some(command) = &e.command {
        p.gap(4.0);
        p.text(&[Span::new("$ ", Ink::Dim).mono(), Span::new(command, Ink::Text).mono()], 12.0, 4);
    }
    if !e.head.trim().is_empty() {
        p.gap(6.0);
        let (most, lines) = (if e.selected { OUTPUT } else { SHORT }, e.head.lines().count());
        p.code(&e.head, most);
        let rest = e.rest + lines.saturating_sub(most);
        if rest > 0 {
            p.gap(3.0);
            p.para(&format!("{rest} more {}", if rest == 1 { "line" } else { "lines" }), SMALL, Ink::Dim);
        }
    }
    for (lane, what) in &e.changed {
        let (name, ink) = v.who(*lane);
        p.gap(4.0);
        p.text(&[Span::new("It changed the mind of ", Ink::Dim), Span::new(name, ink).bold(), Span::new(format!(" on {what}"), Ink::Dim)], 12.5, 3);
    }
    for (text, act) in &e.touches {
        p.link(text, act.clone());
    }
}
