use super::*;

fn bar(w: f32, tabs: usize, v: Option<&CouncilView>, review: Option<usize>) -> Layout {
    let tabs: Vec<TabInfo> = (0..tabs).map(|n| TabInfo { title: format!("session {n}"), active: n == 0, ..TabInfo::default() }).collect();
    let status = StatusInfo::default();
    build(&UiState { review, ..window((w, 600.0), 1.0, &tabs, &status, v) }, &mut FakeMeasure)
}

fn chip(l: &Layout) -> Option<Rect> {
    l.hits.iter().find(|(_, h)| *h == Hit::Council(CouncilHit::Chip)).map(|(r, _)| *r)
}

fn quiet() -> CouncilView {
    let mut v = CouncilView { at: Rect::default(), form: Form::Rest, ..rich() };
    v.head.needs_you = false;
    v
}

#[test]
fn the_chip_comes_with_a_council_and_moves_nothing() {
    let v = quiet();
    let mut seen = 0;
    for w in 200..1800 {
        for review in [None, Some(2)] {
            let (without, with) = (bar(w as f32, 3, None, review), bar(w as f32, 3, Some(&v), review));
            let others: Vec<_> = with.hits.iter().filter(|(_, h)| !matches!(h, Hit::Council(_))).copied().collect();
            assert_eq!(without.hits, others, "{w}");
            let Some(r) = chip(&with) else { continue };
            seen += 1;
            for (o, h) in others.iter().filter(|(_, h)| *h != Hit::TitleBar) {
                assert!(!overlap(&r, o), "{w}: over {h:?}");
            }
        }
    }
    assert!(seen > 400, "{seen}");
}

#[test]
fn it_says_that_it_is_new_and_turns_orange_for_the_person() {
    let mut v = quiet();
    let text = |l: &Layout| labels(&l.under).iter().map(|l| l.text.clone()).collect::<Vec<_>>();
    let l = bar(1800.0, 1, Some(&v), None);
    assert!(text(&l).contains(&"Council preview".to_owned()) && text(&l).contains(&"⇧⌘U".to_owned()));
    let color = |l: &Layout| labels(&l.under).into_iter().find(|l| l.text.starts_with("Council")).unwrap().color;
    assert_ne!(color(&l), colors::DARK.need);
    v.head.needs_you = true;
    assert_eq!(color(&bar(1800.0, 1, Some(&v), None)), colors::DARK.need);
    // And then it is there in more windows than it is else.
    let widths = |v: &CouncilView| (200..1800).filter(|w| chip(&bar(*w as f32, 3, Some(v), None)).is_some()).count();
    assert!(widths(&v) > widths(&quiet()));
}
