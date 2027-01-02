use super::*;
use crate::ui::{GlassView, menu_area};

const AT: Rect = Rect::new(460.0, 46.0, 520.0, 800.0);

#[test]
fn without_a_council_a_frame_is_what_it_was() {
    let (status, tabs) = (StatusInfo::default(), [TabInfo { title: "nyx".into(), active: true, ..TabInfo::default() }]);
    let base = build(&window((1440.0, 900.0), 2.0, &tabs, &status, None), &mut FakeMeasure);
    // One that is in no pane of this tab has its chip, and nothing else.
    let mut v = CouncilView { at: Rect::default(), ..rich() };
    let l = build(&window((1440.0, 900.0), 2.0, &tabs, &status, Some(&v)), &mut FakeMeasure);
    assert_eq!(base.over, l.over);
    let chip = l.hits.iter().filter(|(_, h)| matches!(h, Hit::Council(_))).collect::<Vec<_>>();
    assert!(matches!(chip[..], [(_, Hit::Council(CouncilHit::Chip))]), "{chip:?}");
    let without: Vec<_> = l.hits.iter().filter(|(_, h)| !matches!(h, Hit::Council(_))).copied().collect();
    assert_eq!(base.hits, without);
    let rest: Vec<&Prim> = l.under.iter().filter(|p| !base.under.contains(p)).collect();
    assert_eq!(base.under.len() + rest.len(), l.under.len());
    assert_eq!(rest.len(), 3, "a box, a word and the keys: {rest:?}");
    assert_eq!(v.kept.made(), 0, "nothing is laid out");
    v.form = Form::Rest;
}

#[test]
fn nothing_is_laid_out_again_while_nothing_changed() {
    let mut v = rich();
    let first = drawn(&mut v, AT, 2.0);
    for _ in 0..3 {
        assert_eq!(drawn(&mut v, AT, 2.0).over, first.over);
    }
    assert_eq!(v.kept.made(), 1);
    // Somewhere else it is the same layout.
    let moved = drawn(&mut v, Rect { x: 100.0, ..AT }, 2.0);
    assert_eq!((v.kept.made(), labels(&moved.over).len()), (1, labels(&first.over).len()));
    // Each of these is another one.
    let mut n = 1;
    let mut once = |v: &mut CouncilView, at: Rect, s: f32| {
        drawn(v, at, s);
        n += 1;
        assert_eq!(v.kept.made(), n);
    };
    once(&mut v, Rect { w: 500.0, ..AT }, 2.0);
    once(&mut v, Rect { w: 500.0, ..AT }, 1.0);
    v.revision += 1;
    once(&mut v, Rect { w: 500.0, ..AT }, 1.0);
    v.scrolled[Area::Plan as usize] = 20.0;
    once(&mut v, Rect { w: 500.0, ..AT }, 1.0);
    v.light = true;
    once(&mut v, Rect { w: 500.0, ..AT }, 1.0);
    // What moves it does not lay it out.
    v.motion.slide = 0.5;
    drawn(&mut v, Rect { w: 500.0, ..AT }, 1.0);
    assert_eq!(v.kept.made(), n);
}

#[test]
fn a_click_does_what_is_written_there() {
    let mut v = rich();
    let l = drawn(&mut v, AT, 2.0);
    for act in [CouncilAct::Show(View::Talk), CouncilAct::Show(View::Evidence), CouncilAct::Close, CouncilAct::Bigger, CouncilAct::Confirm("d4".into()), CouncilAct::Select("d1".into())] {
        let r = at(&l, &v, &act).unwrap_or_else(|| panic!("{act:?}"));
        assert_eq!(pressed(&l, &v, r), Some(act.clone()));
        assert!(r.h >= 24.0 * 2.0, "{act:?} is {} high", r.h / 2.0);
    }
    // Where there is nothing the click is still not for a pane.
    assert!(matches!(l.hit(v.at.x + 900.0, v.at.y + v.at.h - 3.0), Hit::Council(_)));
    assert!(!matches!(l.hit(v.at.x - 20.0, v.at.y + 300.0), Hit::Council(_)));
}

#[test]
fn a_click_that_was_aimed_at_something_else_does_nothing() {
    let mut v = samples().into_iter().find(|(n, _)| *n == "approve").unwrap().1;
    let l = drawn(&mut v, Rect { h: 830.0, ..AT }, 1.0);
    let approve = CouncilAct::Approve(nyx_council::Hash("7be2".repeat(16)));
    let (_, hit) = *l.hits.iter().find(|(_, h)| matches!(h, Hit::Council(h) if v.act_of(*h) == Some(approve.clone()))).expect("the button is in view");
    let Hit::Council(hit) = hit else { unreachable!() };
    assert!(v.shows(&approve));
    v.revision += 1;
    assert_eq!(v.act_of(hit), None, "before the new one is drawn");
    drawn(&mut v, AT, 1.0);
    assert_eq!(v.act_of(hit), None, "and after");
}

#[test]
fn a_turn_has_its_own_buttons_over_it() {
    let mut v = samples().into_iter().find(|(n, _)| *n == "talk").unwrap().1;
    (v.talk.turns, v.talk.older) = (v.talk.turns[3..4].to_vec(), 0);
    let l = drawn(&mut v, AT, 1.0);
    let make = CouncilAct::MakePoint("m4".into());
    let r = at(&l, &v, &make).expect("its button");
    assert_eq!(pressed(&l, &v, r), Some(make));
    // Its text chooses it.
    let text = labels(&l.over).into_iter().find(|l| l.text.starts_with("Operations and not")).map(place).unwrap();
    assert_eq!(pressed(&l, &v, text), Some(CouncilAct::SelectTurn("m4".into())));
}

#[test]
fn a_click_in_the_field_puts_the_caret_there() {
    let mut v = samples().into_iter().find(|(n, _)| *n == "talk").unwrap().1;
    let l = drawn(&mut v, AT, 2.0);
    let field = labels(&l.over).into_iter().find(|l| l.text.starts_with("Is the order")).map(place).unwrap();
    let act = |x: f32| match l.hit(x, field.y + 2.0) {
        Hit::Council(h) => v.act_of(h),
        _ => None,
    };
    assert_eq!(act(field.x + 1.0), Some(CouncilAct::Write(FieldId::Say, Some(0))));
    // "Is the" ends at 6.
    assert_eq!(act(field.x + 5.8 * 13.0 * 2.0 * 0.6), Some(CouncilAct::Write(FieldId::Say, Some(6))));
    assert_eq!(act(field.x - 10.0), Some(CouncilAct::Write(FieldId::Say, None)));
    let caret = l.caret.expect("the field has the keys");
    assert!((caret.x - (field.x + field.w)).abs() < 2.0, "{caret:?} {field:?}");
}

#[test]
fn what_opens_over_it_covers_its_text() {
    let mut v = rich();
    v.at = Rect::new(900.0, 46.0, 520.0, 800.0);
    let status = StatusInfo::default();
    let glass = GlassView { fill: 0.5, blur: 20.0 };
    let mut st = window((1440.0, 900.0), 1.0, &[], &status, Some(&v));
    st.glass = Some(&glass);
    let l = build(&st, &mut FakeMeasure);
    let top = l.hits.iter().find(|(_, h)| *h == Hit::Glass).unwrap().0;
    let own: Vec<String> = {
        st.council = None;
        labels(&build(&st, &mut FakeMeasure).over).iter().map(|l| l.text.clone()).collect()
    };
    for l in labels(&l.over).iter().filter(|l| !own.contains(&l.text)) {
        assert!(!overlap(&place(l), &top), "{:?} shows through", l.text);
    }
    let _ = menu_area;
}

#[test]
fn while_it_slides_it_is_cut_and_nothing_sticks_out() {
    for t in [0.0, 0.3, 0.9] {
        let mut v = rich();
        v.motion.slide = t;
        let l = drawn(&mut v, AT, 2.0);
        let w = (14.0 + (520.0 - 14.0) * t) * 2.0;
        let (left, right) = (v.at.x + (v.at.w - w) / 2.0 - 0.5, v.at.x + (v.at.w + w) / 2.0 + 0.5);
        for q in quads(&l.over) {
            assert!(q.rect.x >= left && q.rect.x + q.rect.w <= right, "{t}: {:?}", q.rect);
        }
        for r in labels(&l.over).iter().map(|l| place(l)) {
            assert!(r.x >= left && r.x + r.w <= right, "{t}: {r:?}");
        }
    }
}

#[test]
fn at_rest_it_is_light_to_draw_and_marks_where_the_person_is_needed() {
    let all: Vec<RowView> = rich().rows.into_iter().filter(|r| r.folded == 0).collect();
    for lying in [false, true] {
        let mut v = CouncilView { form: Form::Rest, lying, ..rich() };
        v.rows = (0..60).map(|n| RowView { id: format!("d{n}").as_str().into(), needs_you: n == 30, ..all[if n % 10 == 3 { 3 } else { 0 }].clone() }).collect();
        let at = if lying { Rect::new(0.0, 400.0, 1400.0, 14.0) } else { Rect::new(700.0, 46.0, 14.0, 820.0) };
        let l = drawn(&mut v, at, 2.0);
        assert!(l.over.iter().all(|p| matches!(p, Prim::Label(_) | Prim::Quad(_))) && labels(&l.over).is_empty());
        let mine: Vec<_> = quads(&l.under).into_iter().filter(|q| super::overlap(&q.rect, &v.at)).collect();
        assert!(mine.len() < 120, "{} boxes", mine.len());
        assert_eq!(problems(&v, &l, 2.0), Vec::<String>::new());
        let mark = super::at(&l, &v, &CouncilAct::OpenAt("d30".into())).expect("the mark can be clicked");
        assert!(mark.w.max(mark.h) >= 48.0, "{mark:?}");
        assert!(matches!(l.hit(v.at.x + 2.0, v.at.y + 2.0), Hit::Council(CouncilHit::Seam)));
    }
}

/// Rows with no room of their own are drawn in groups, with the worst of each.
#[test]
fn too_many_rows_are_grouped_by_the_worst() {
    let mut v = rich();
    v.rows = (0..100).map(|n| RowView { shape: if n == 42 { Shape::Dispute } else { Shape::Agree }, ..v.rows[0].clone() }).collect();
    let groups = seam::groups(&v, 400.0, 1.0);
    assert_eq!(groups.len(), 50);
    assert!(groups.iter().all(|(r, of)| r.h >= 8.0 && (r.shape == Shape::Dispute) == of.contains(&42)));
    assert_eq!(groups.iter().map(|(_, of)| of.len()).sum::<usize>(), 100);
    // With room each is by itself.
    assert_eq!(seam::groups(&v, 1600.0, 2.0).len(), 100);
}

#[test]
fn a_part_scrolls_and_says_how_far() {
    let mut v = rich();
    drawn(&mut v, AT, 2.0);
    let (x, y) = (v.at.x + 200.0, v.at.y + v.at.h - 100.0);
    let (area, most) = v.area_at(x, y).expect("the plan is there");
    assert!(area == Area::Plan && most > 0.0);
    assert_eq!(v.area_at(v.at.x - 5.0, y), None);
    v.scrolled[Area::Plan as usize] = f32::INFINITY;
    let l = drawn(&mut v, AT, 2.0);
    assert!(says(&l).contains("7 points") && !says(&l).contains("What is sent"));
}

/// How long a frame takes with the surface in it; numbers to be read, as they
/// depend on the machine.
#[test]
#[ignore = "prints times; run with --release --ignored --nocapture"]
fn times_of_a_frame() {
    let (status, runs) = (StatusInfo::default(), 2000);
    for form in [Form::Rest, Form::Open] {
        let mut v = CouncilView { form, ..rich() };
        let at = if form == Form::Rest { Rect { w: 14.0, ..AT } } else { AT };
        drawn(&mut v, at, 2.0);
        let time = |v: Option<&CouncilView>| {
            let start = std::time::Instant::now();
            for _ in 0..runs {
                std::hint::black_box(build(&window((1440.0, 900.0), 2.0, &[], &status, v), &mut FakeMeasure));
            }
            start.elapsed().as_secs_f64() * 1000.0 / f64::from(runs)
        };
        let (without, with) = (time(None), time(Some(&v)));
        println!("{form:?}: {:.4} ms more than {without:.4} ms", with - without);
    }
}
