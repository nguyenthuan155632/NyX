use super::*;
use crate::scene::Measure;

mod list;
mod page;

struct Fake;
impl Measure for Fake {
    fn text_width(&mut self, text: &str, _font: Font, size: f32) -> f32 {
        text.chars().count() as f32 * size * 0.6
    }
}

fn ui(m: &mut Fake, s: f32) -> Ui<'_> {
    Ui { s, hair: s.round().max(1.0), hover: Hit::None, m, under: Vec::new(), over: Vec::new(), hits: Vec::new(), caret: None }
}

/// Every primitive's box: quads whole, labels as wide as measured (cut
/// to their most) and from their centre line.
fn bounds(out: &[Prim]) -> Rect {
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for p in out {
        let (a, b, c, d) = match p {
            Prim::Quad(q) => (q.rect.x, q.rect.y, q.rect.x + q.rect.w, q.rect.y + q.rect.h),
            Prim::Label(l) => {
                let w = Fake.text_width(&l.text, l.font, l.size).min(l.max_width.unwrap_or(f32::MAX));
                (l.x, l.y - l.size / 2.0, l.x + w, l.y + l.size / 2.0)
            }
        };
        (x0, y0, x1, y1) = (x0.min(a), y0.min(b), x1.max(c), y1.max(d));
    }
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

fn inside(b: Rect, r: Rect) -> bool {
    b.x >= r.x - 0.6 && b.y >= r.y - 0.6 && b.x + b.w <= r.x + r.w + 0.6 && b.y + b.h <= r.y + r.h + 0.6
}

fn labels(out: &[Prim]) -> Vec<String> {
    out.iter().filter_map(|p| if let Prim::Label(l) = p { Some(l.text.clone()) } else { None }).collect()
}

fn actions(u: &Ui) -> Vec<u8> {
    u.hits.iter().filter_map(|(_, h)| if let Hit::GitAction(a) = h { Some(*a) } else { None }).collect()
}
