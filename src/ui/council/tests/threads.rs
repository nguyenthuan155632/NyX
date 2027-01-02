use super::super::threads::{Figure, Row, threads};
use super::*;
use crate::scene::Rgba;
use colors::{DARK, LIGHT};

const LANES: [Lane; 2] = [Lane { ink: 0, gone: false }, Lane { ink: 1, gone: false }];

fn figure(lanes: &[Lane]) -> Figure<'_> {
    Figure { lanes, cx: 50.0, d: 20.0, edge: 0.0, scale: 1.0, tight: false, blind: false, paused: false, past: false, ground: DARK.surface, meets: None }
}

fn draw(f: &Figure, shapes: &[Shape]) -> Vec<Quad> {
    let rows: Vec<Row> = shapes.iter().enumerate().map(|(n, shape)| Row { shape: *shape, y: n as f32 * 100.0, h: 100.0, ..Row::default() }).collect();
    let mut out = Vec::new();
    threads(&mut out, &DARK, f, &rows);
    quads(&out).into_iter().cloned().collect()
}

/// Where a colour is at the height `y`, by the middles of its boxes.
fn at(all: &[Quad], y: f32, color: Rgba) -> Vec<f32> {
    let mut xs: Vec<f32> = all.iter().filter(|q| q.fill == color && q.rect.y <= y && q.rect.y + q.rect.h >= y).map(|q| q.rect.x + q.rect.w / 2.0).collect();
    xs.sort_by(f32::total_cmp);
    xs.dedup();
    xs
}

const A: Rgba = DARK.seats[0];
const B: Rgba = DARK.seats[1];

#[test]
fn each_shape_runs_as_it_means() {
    let f = figure(&LANES);
    // One line, in the colour of text: nobody has won.
    for shape in [Shape::Agree, Shape::Replaced, Shape::Yours] {
        let q = draw(&f, &[shape]);
        assert!(at(&q, 20.0, A).is_empty() && at(&q, 20.0, B).is_empty(), "{shape:?}");
        assert!(quads_at(&q, 50.0), "{shape:?}");
    }
    let q = draw(&f, &[Shape::Dispute]);
    assert_eq!((at(&q, 20.0, A), at(&q, 20.0, B)), (vec![30.0], vec![70.0]));
    let q = draw(&f, &[Shape::Open]);
    assert_eq!((at(&q, 20.0, A), at(&q, 50.0, A), at(&q, 80.0, B)), (vec![38.0], vec![], vec![62.0]), "both end before a gap");
    let q = draw(&f, &[Shape::Later]);
    assert!(at(&q, 2.0, A) == [40.0] && at(&q, 7.0, A).is_empty(), "dashed");
    // The line of the person comes from the edge, and ends in the middle.
    let you: Vec<Quad> = draw(&f, &[Shape::Yours]).into_iter().filter(|q| q.fill == DARK.you).collect();
    assert_eq!((you[0].rect.x, you[0].rect.x + you[0].rect.w), (0.0, 50.0));
    // Over the objection of the second, which stays apart.
    let q = draw(&f, &[Shape::Over(2)]);
    assert!(at(&q, 20.0, A).is_empty() && at(&q, 20.0, B) == [66.0]);
    // Sealed: dark ground between them, and they do not touch it.
    let q = draw(&f, &[Shape::Sealed(false)]);
    let wall = q.iter().find(|q| q.fill == DARK.sealed).unwrap().rect;
    assert!(wall.x > 31.0 && wall.x + wall.w < 69.0 && wall.h == 100.0, "{wall:?}");
    assert!(draw(&f, &[Shape::Sealed(true)]).iter().filter(|q| q.fill == DARK.sealed).count() > 5, "dotted");
    // A concern has the colour of who keeps it.
    assert!(draw(&f, &[Shape::Concern(1)]).iter().any(|q| q.fill == B) && !draw(&f, &[Shape::Concern(1)]).iter().any(|q| q.fill == A));
}

fn quads_at(all: &[Quad], x: f32) -> bool {
    all.iter().any(|q| q.fill == DARK.text && q.rect.x <= x && q.rect.x + q.rect.w >= x)
}

/// The third of five is in the middle by chance: it ends where all end.
#[test]
fn one_in_the_middle_is_not_all_of_them() {
    let lanes: Vec<Lane> = (0..5).map(|ink| Lane { ink, gone: false }).collect();
    for shape in [Shape::Open, Shape::Sealed(false), Shape::Later, Shape::Only(0)] {
        let q = draw(&figure(&lanes), &[shape]);
        assert!(q.iter().all(|q| q.fill != DARK.text), "{shape:?}");
        assert!(shape != Shape::Open || at(&q, 50.0, DARK.seats[2]).is_empty());
    }
}

/// From one row to the next a thread has no gap, whatever they are.
#[test]
fn a_thread_goes_over_without_a_gap() {
    let shapes = [Shape::Agree, Shape::Dispute, Shape::Only(0), Shape::Only(1), Shape::Part, Shape::Sealed(false), Shape::Over(1), Shape::Dispute];
    for tight in [false, true] {
        let f = Figure { tight, ..figure(&LANES) };
        for a in shapes {
            for b in shapes {
                let q = draw(&f, &[a, b]);
                let mut y = 75.0;
                while y < 125.0 {
                    let here = q.iter().any(|q| q.fill != DARK.sealed && q.rect.y <= y + 0.01 && q.rect.y + q.rect.h >= y - 0.01);
                    assert!(here, "{a:?} {b:?} tight {tight}: nothing at {y}");
                    y += 0.5;
                }
            }
        }
    }
}

#[test]
fn between_two_disputes_it_is_narrow() {
    let q = draw(&figure(&LANES), &[Shape::Dispute, Shape::Dispute]);
    let near = |y: f32, x: f32| at(&q, y, A).iter().all(|at| (at - x).abs() < 1.0) && !at(&q, y, A).is_empty();
    assert!(near(50.0, 30.0) && near(100.0, 43.0) && near(150.0, 30.0));
}

#[test]
fn blind_has_no_colour_of_anyone_and_paused_is_dashed() {
    let all = [Shape::Dispute, Shape::Only(0), Shape::Concern(1), Shape::Open, Shape::Part, Shape::Agree];
    let q = draw(&Figure { blind: true, ..figure(&LANES) }, &all);
    assert!(q.iter().all(|q| !DARK.seats.contains(&q.fill)));
    // One is solid, the other dashed.
    let long = |q: &[Quad], x: f32| q.iter().filter(|q| (q.rect.x + q.rect.w / 2.0 - x).abs() < 0.1).map(|q| q.rect.h).fold(0.0, f32::max);
    let q = draw(&Figure { blind: true, ..figure(&LANES) }, &[Shape::Dispute]);
    assert!(long(&q, 30.0) == 100.0 && long(&q, 70.0) < 6.0);
    let q = draw(&Figure { paused: true, ..figure(&LANES) }, &[Shape::Dispute]);
    assert!(long(&q, 30.0) < 6.0 && long(&q, 70.0) < 6.0);
}

#[test]
fn threads_meet_as_far_as_they_have_come() {
    let x = |t| at(&draw(&Figure { meets: Some((0, t)), ..figure(&LANES) }, &[Shape::Agree]), 50.0, A);
    assert_eq!((x(0.0), x(0.5), x(1.0)), (vec![30.0], vec![40.0], vec![]));
}

#[test]
fn of_five_a_lens_shows_sides() {
    let lanes: Vec<Lane> = (0..5).map(|ink| Lane { ink, gone: false }).collect();
    let f = figure(&lanes);
    let mut out = Vec::new();
    threads(&mut out, &LIGHT, &f, &[Row { shape: Shape::Dispute, sides: [-1, -1, 1, 0, 1], y: 0.0, h: 100.0 }]);
    let xs: Vec<f32> = (0..5).map(|n| quads(&out).iter().find(|q| q.fill == LIGHT.seats[n]).map(|q| q.rect.x + q.rect.w / 2.0).unwrap()).collect();
    assert!(xs[0] < 45.0 && xs[1] < 45.0 && xs[2] > 55.0 && xs[4] > 55.0 && (45.0..=55.0).contains(&xs[3]), "{xs:?}");
    assert!(xs.iter().all(|x| (20.0..=80.0).contains(x)));
}
