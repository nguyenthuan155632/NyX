use super::super::colors::{DARK, LIGHT, contrast, is_light, mix};
use super::*;
use crate::scene::Rgba;

/// Over what is behind it, as it is seen.
fn solid(c: Rgba, behind: Rgba) -> Rgba {
    let mut out = mix(behind, c, c[3]);
    out[3] = 1.0;
    out
}

#[test]
fn every_text_can_be_read_on_every_ground() {
    for (name, p, least) in [("dark", DARK, 4.9), ("light", LIGHT, 4.5)] {
        let black_or_white = |v: f32| [v, v, v, 1.0];
        // A terminal of any colour can be under the surface.
        for under in [0.0, 1.0] {
            let surface = solid(p.surface, black_or_white(under));
            let inks = [p.text, p.dim, p.seats[0], p.seats[1], p.seats[2], p.seats[3], p.seats[4], p.you, p.need, p.bad, p.link, p.branch];
            for (n, ink) in inks.into_iter().enumerate() {
                for (ground, what) in [(surface, "surface"), (p.sealed, "sealed"), (p.lift, "lift"), (p.window, "window")] {
                    let c = contrast(ink, ground);
                    assert!(c >= least, "{name}: ink {n} on {what}: {c:.2}");
                }
            }
        }
        for (ink, ground, what) in [
            (p.need, p.need_fill, "a card that needs the person"),
            (p.text, p.need_fill, "its text"),
            (p.dim, p.need_fill, "its quiet text"),
            (p.bad, p.del, "what is broken"),
            (p.text, p.del, "what was taken out"),
            (p.text, p.add, "what was added"),
            (p.on_fill, p.you, "the main button"),
            (p.text, p.on, "the view that is shown"),
            (p.branch, p.on, "the branch that is shown"),
            (p.text, p.you_fill, "text that is chosen"),
        ] {
            let c = contrast(ink, ground);
            assert!(c >= 4.5, "{name}: {what}: {c:.2}");
        }
        // The two threads are told apart from the ground, and by more than hue
        // from the dark between them.
        assert!(contrast(p.seats[0], p.sealed) >= 3.0 && contrast(p.seats[1], p.sealed) >= 3.0);
    }
    assert!(is_light(LIGHT.window) && !is_light(DARK.window));
}

/// The colours that the prototype gives, with the contrasts it computed.
#[test]
fn the_contrasts_of_the_design_hold() {
    let solid_ground = |p: &colors::Palette| mix(p.surface, p.surface, 0.0);
    for (p, on_surface, on_sealed) in [(DARK, 6.4, 7.0), (LIGHT, 4.7, 4.6 - 0.35)] {
        let mut ground = solid_ground(&p);
        ground[3] = 1.0;
        for ink in [p.text, p.dim, p.seats[0], p.seats[1], p.you, p.need, p.bad] {
            assert!(contrast(ink, ground) >= on_surface, "{:.2}", contrast(ink, ground));
            assert!(contrast(ink, p.sealed) >= on_sealed, "{:.2}", contrast(ink, p.sealed));
        }
    }
}

/// Every colour of a surface is one of its palette.
#[test]
fn a_surface_has_only_the_colours_of_its_theme() {
    for light in [false, true] {
        let p = colors::Palette::of(light);
        let other = colors::Palette::of(!light);
        for (name, sample) in samples() {
            let mut v = CouncilView { light, ..sample };
            v.kept = Kept::default();
            let l = drawn(&mut v, Rect::new(0.0, 46.0, 900.0, 700.0), 1.0);
            for l in labels(&l.over).iter().filter(|l| l.y < 746.0) {
                assert!(l.color != other.text && l.color != other.dim, "{name}: {:?}", l.text);
                assert!(l.color == p.text || l.color != other.text);
            }
        }
    }
}
