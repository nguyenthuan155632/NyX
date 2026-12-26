//! Pictures of the Git panel's Review section, to be looked at.

use super::*;
use crate::gitpanel::findings::tests::World;
use crate::gitpanel::{Key, Mods, Panel};
use crate::ui::{self, Hit};

/// Draws the window with `panel` in it into `NYX_PICTURES`, as a PPM file.
fn picture(gpu: &mut Gpu, name: &str, panel: &Panel, (w, h): (f32, f32), hover: Hit) {
    let dir = std::path::PathBuf::from(std::env::var_os("NYX_PICTURES").expect("NYX_PICTURES"));
    let theme = crate::config::Colors::default().theme();
    let s = 2.0;
    let v = panel.view(s);
    let status = ui::StatusInfo::default();
    let tabs = [ui::TabInfo { title: "~/workspaces/shop".into(), active: true, ..Default::default() }];
    let st = ui::UiState {
        width: w * s,
        height: h * s,
        scale: s,
        window_focused: true,
        tabs: &tabs,
        status: &status,
        panes: &[],
        finder: None,
        history: None,
        glass: None,
        find: None,
        watermark: false,
        sidebar: None,
        git: panel.open.then_some(&v),
        hover,
        tab_scroll: 0,
        reveal_active: true,
        recent: Default::default(),
        web: Some(false),
        review: panel.findings(),
        popup: None,
        tip: None,
    };
    let layout = ui::build(&st, gpu);
    let metrics = CellMetrics::new(gpu, "Menlo", 14.0, s.into());
    let [r, g, b] = theme.bg.map(|v| v as f32 / 255.0);
    let scene = Scene {
        clear: [r, g, b, 1.0],
        watermark: layout.watermark,
        under: &layout.under,
        panes: Vec::new(),
        over: &layout.over,
        theme: &theme,
        font_family: "Menlo",
        ligatures: true,
        metrics,
    };
    let px = Surface::offscreen(gpu, (w * s) as u32, (h * s) as u32).pixels(gpu, &scene);
    let mut out = format!("P6 {} {} 255\n", px.w, px.h).into_bytes();
    out.extend(px.px.iter().flat_map(|p| [p[0], p[1], p[2]]));
    std::fs::write(dir.join(format!("{name}.ppm")), out).expect("the picture is written");
}

#[test]
#[ignore = "draws pictures; run with NYX_PICTURES=folder and --ignored"]
fn pictures_of_the_reviews() {
    let mut gpu = headless_gpu();
    let advances: Vec<f32> = {
        use crate::scene::Measure as _;
        (0x20u8..=0x7E).map(|b| gpu.text_width(&char::from(b).to_string(), crate::scene::Font::Ui, 100.0) / 100.0).collect()
    };
    let mut w = World::new("pictures");
    let press = |p: &mut Panel, key: Key| {
        p.key(&key, Mods::default());
        p.run_jobs();
    };
    for (size, tag) in [((1440.0, 900.0), "wide"), ((1100.0, 700.0), "narrow")] {
        let mut p = w.panel(size.0);
        p.set_window(size.0, size.1);
        if w.service.is_empty() {
            picture(&mut gpu, "review-none", &p, size, Hit::None);
            let (first, _) = w.start("Checkout, before the release");
            w.add(&first, "price", (12, 12));
            w.add_with(&first, "submit", (200, 201), 1, "Two requests are sent:\n\n```\nPOST /orders 201\nPOST /orders 201\n```\n\n- the button stays **enabled**\n- `submit()` has no guard");
            let (second, _) = w.start("A look at the prices");
            w.add(&second, "round", (12, 12));
            w.start("Nothing yet");
        }
        p = w.panel(size.0);
        p.set_window(size.0, size.1);
        p.set_ui_advances(advances.clone());
        press(&mut p, Key::Char("j".into()));
        let row = p.view(2.0).selected.unwrap();
        picture(&mut gpu, &format!("review-list-{tag}"), &p, size, Hit::GitRow(row + 1));
        press(&mut p, Key::Char("j".into()));
        press(&mut p, Key::Enter);
        picture(&mut gpu, &format!("review-finding-{tag}"), &p, size, Hit::None);
        press(&mut p, Key::Char("e".into()));
        picture(&mut gpu, &format!("review-words-{tag}"), &p, size, Hit::None);
    }
    let file = w.work.join("src/checkout.ts");
    let moved = std::fs::read_to_string(&file).unwrap().replace("line 100;\n", "line 100;\nnew();\n");
    crate::gitpanel::branches::tests::commit(&w.work, "src/checkout.ts", &moved, "Move");
    let mut p = w.panel(1440.0);
    p.set_ui_advances(advances);
    press(&mut p, Key::Char("j".into()));
    press(&mut p, Key::Char("j".into()));
    picture(&mut gpu, "review-list-stale", &p, (1440.0, 900.0), Hit::None);
    press(&mut p, Key::Enter);
    picture(&mut gpu, "review-finding-stale", &p, (1440.0, 900.0), Hit::None);
}
