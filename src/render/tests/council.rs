//! Pictures of a Council, to be looked at.

use super::*;
use crate::ui::council::{CouncilView, Form, Kept, samples};
use crate::ui::{self, Hit};

/// Draws every state in every form into the folder `NYX_PICTURES`, as PPM
/// files.
#[test]
#[ignore = "draws pictures; run with NYX_PICTURES=folder and --ignored"]
fn pictures_of_a_council() {
    let dir = std::path::PathBuf::from(std::env::var_os("NYX_PICTURES").expect("NYX_PICTURES"));
    let mut gpu = headless_gpu();
    for (name, sample) in samples() {
        for (form, light) in [(Form::Open, false), (Form::Open, true), (Form::Focused, false), (Form::Compact, false), (Form::Rest, false)] {
            // At rest and narrow only the plan differs.
            if matches!(form, Form::Rest | Form::Compact) && !matches!(name, "plan" | "sealed" | "past" | "blind" | "five") {
                continue;
            }
            let mut v = CouncilView { form, light, kept: Kept::default(), ..sample.clone() };
            let file = dir.join(format!("council-{name}-{form:?}{}.ppm", if light { "-light" } else { "" }).to_lowercase());
            paint(&mut gpu, &mut v, &file);
        }
    }
}

fn paint(gpu: &mut Gpu, v: &mut CouncilView, file: &std::path::Path) {
    let (w, h, s) = (1100.0, 800.0, 2.0);
    let (pw, ph) = (w * s, h * s);
    let theme = crate::config::Colors::default().theme();
    let status = ui::StatusInfo::default();
    let tabs = [ui::TabInfo { title: "~/workspaces/nyx".into(), active: true, ..Default::default() }];
    let area = ui::content_rect(pw, ph, s);
    let wide = match v.form {
        Form::Rest => 14.0 * s,
        Form::Compact => 176.0 * s,
        Form::Open => 520.0 * s,
        Form::Focused => area.w,
    };
    v.at = Rect::new(((area.w - wide) / 2.0).round(), area.y, wide, area.h);
    let half = v.at.x;
    let pane = |x: f32, focused| ui::PaneChrome { rect: Rect::new(x, area.y, half, area.h), focused, chip: None, web: None };
    let panes = [pane(0.0, true), pane(half + wide, false)];
    let st = ui::UiState {
        width: pw,
        height: ph,
        scale: s,
        window_focused: true,
        tabs: &tabs,
        status: &status,
        panes: if half > 0.0 { &panes } else { &[] },
        finder: None,
        history: None,
        glass: None,
        find: None,
        workers: None,
        phone: None,
        watermark: false,
        sidebar: None,
        git: None,
        hover: Hit::None,
        tab_scroll: 0,
        reveal_active: true,
        recent: Default::default(),
        web: Some(false),
        review: None,
        popup: None,
        tip: None,
        pilot: None,
        found: None,
        council: Some(v),
    };
    let layout = ui::build(&st, gpu);
    let metrics = CellMetrics::new(gpu, "Menlo", 14.0, s.into());
    let (_pty, term) = pane_term(60, 30, &theme, "$ claude\r\n");
    let mut scene = scene(&theme, metrics, &term, (Rect::new(0.0, area.y, half.max(40.0), area.h), area), "");
    scene.clear[3] = 1.0;
    if half <= 0.0 {
        scene.panes.clear();
    }
    (scene.under, scene.over) = (&layout.under, &layout.over);
    let px = Surface::offscreen(gpu, pw as u32, ph as u32).pixels(gpu, &scene);
    let mut out = format!("P6 {} {} 255\n", px.w, px.h).into_bytes();
    out.extend(px.px.iter().flat_map(|p| [p[0], p[1], p[2]]));
    std::fs::write(file, out).expect("the picture is written");
}
