use super::*;

/// The widths of the open forms, in points, with the height.
const OPEN: [(f32, f32); 5] = [(520.0, 840.0), (360.0, 620.0), (300.0, 300.0), (520.0, 260.0), (700.0, 380.0)];
const FOCUSED: [(f32, f32); 3] = [(1440.0, 820.0), (900.0, 600.0), (520.0, 700.0)];

fn sizes(form: Form) -> Vec<(f32, f32)> {
    match form {
        Form::Rest => vec![(14.0, 820.0), (14.0, 90.0)],
        Form::Compact => vec![(176.0, 820.0), (176.0, 200.0)],
        Form::Open => OPEN.to_vec(),
        Form::Focused => FOCUSED.to_vec(),
    }
}

#[test]
fn every_state_is_whole_in_every_form_width_and_theme() {
    for (name, sample) in samples() {
        for form in [Form::Rest, Form::Compact, Form::Open, Form::Focused] {
            for (w, h) in sizes(form) {
                for (s, light) in [(1.0, false), (2.0, true)] {
                    let mut v = CouncilView { form, light, ..sample.clone() };
                    v.kept = Kept::default();
                    let l = drawn(&mut v, Rect::new(0.0, 46.0, w, h.min(900.0 - 46.0 - crate::ui::STATUS_H)), s);
                    let bad = problems(&v, &l, s);
                    assert!(bad.is_empty(), "{name} {form:?} {w}x{h} at {s}: {:#?}", &bad[..bad.len().min(6)]);
                }
            }
        }
    }
}

/// However far each part is scrolled.
#[test]
fn nothing_leaves_its_part_when_it_is_scrolled() {
    for (name, sample) in samples() {
        for far in [37.0, 400.0, f32::INFINITY] {
            let mut v = CouncilView { scrolled: [far; Area::COUNT], ..sample.clone() };
            v.kept = Kept::default();
            let l = drawn(&mut v, Rect::new(300.0, 46.0, 520.0, 500.0), 2.0);
            let bad = problems(&v, &l, 2.0);
            assert!(bad.is_empty(), "{name} at {far}: {:#?}", &bad[..bad.len().min(6)]);
        }
    }
}

/// What a state has to say is in the surface.
#[test]
fn each_state_says_what_it_is() {
    let all = samples();
    let text = |name: &str| {
        let mut v = all.iter().find(|(n, _)| *n == name).unwrap_or_else(|| panic!("{name}")).1.clone();
        v.kept = Kept::default();
        says(&drawn(&mut v, Rect::new(0.0, 46.0, 900.0, 800.0), 1.0))
    };
    for (name, words) in [
        ("sealed", "Neither sees the other's work. Claude Code is ready, Codex writes."),
        ("no-plan", "It begins when you make a point of something that was said."),
        ("no-talk", "Nobody has said anything yet."),
        ("no-evidence", "No evidence yet."),
        ("all-agree", "They agree on all 9 points."),
        ("cannot-save", "Council cannot save. Nothing new is accepted until it can."),
        ("has-news", "NyX Council: something is waiting for you. Look in your council inbox."),
        ("whisper", "Only Codex gets this. Claude Code is not told."),
        ("lost-seat", "A new one, with the brief"),
        ("past", "Only looking: nothing runs, nobody is told."),
        ("past-damaged", "The record cannot be read after this point."),
        ("start", "Two agents think alone, then compare. You decide."),
        ("start", "It makes changes without asking you."),
        ("start", "is in another Council"),
        ("start-ready", "At most this often"),
        ("approve", "It approves exactly this revision. Nothing reaches your branch before you land it."),
        ("approve-changed", "Changed since plan 2 · 91ac"),
        ("approve-changed", "The rest stays approved and goes on."),
        ("compare", "7 points are the same in both."),
        ("compare-same", "They do not differ."),
        ("memory-empty", "Nothing was decided here yet."),
        ("recovered", "Nothing goes on by itself."),
    ] {
        // Lines end anywhere between two words.
        let squeezed = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(squeezed(&text(name)).contains(words), "{name}: {words:?} in {}", text(name));
    }
}

/// Waking is not ticked until the person ticks it, and its limit comes with it.
#[test]
fn the_limit_shows_only_with_the_tick() {
    let all = samples();
    let has = |name: &str, act: &CouncilAct| {
        let mut v = all.iter().find(|(n, _)| *n == name).unwrap().1.clone();
        v.kept = Kept::default();
        let l = drawn(&mut v, Rect::new(0.0, 46.0, 900.0, 800.0), 1.0);
        at(&l, &v, act).is_some()
    };
    let limit = CouncilAct::Write(FieldId::Limit, None);
    assert!(has("start", &CouncilAct::Wake) && !has("start", &limit) && has("start-ready", &limit));
    // What is not ready cannot be started.
    assert!(!has("start", &CouncilAct::Start) && has("start-ready", &CouncilAct::Start));
}
