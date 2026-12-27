//! The panel that pairs a phone, as drawn.

use std::sync::Arc;

use super::*;
use crate::remote::panel::{Code, Panel, Phone, Shown, Sights, Status, Talk};
use crate::remote::{qr::Qr, tests::phone as device};
use crate::ui::{self, Hit};

const LINK: &str = "nyx://pair?h=studio.tail1234.ts.net,100.101.102.103&p=47600&c=ABC234&n=Studio";

fn on(names: &[&str]) -> Shown {
    let phones = names.iter().enumerate().map(|(i, name)| Phone {
        id: device(&format!("a{i:x}"), "").id,
        name: name.to_string(),
        connected: i == 0,
        seen: if i == 0 { "Connected" } else { "Last here 2h ago" }.into(),
    });
    Shown {
        status: Status::On,
        code: Some(Code { text: "ABC 234".into(), left: 102, qr: Qr::of(LINK).map(Arc::new) }),
        paused: None,
        place: "studio.tail1234.ts.net".into(),
        phones: phones.collect(),
        talk: Some(Talk { pane: 7, name: Some("Claude"), kept: false }),
        sights: Sights { pages: true, screen: false, pictures: true, control: false },
        controls: None,
        said: None,
    }
}

fn drawn(gpu: &mut Gpu, both: &(Panel, Shown), (w, h, s): (f32, f32, f32)) -> (ui::Layout, Pixels) {
    let theme = crate::config::Colors::default().theme();
    let status = ui::StatusInfo::default();
    let tabs = [ui::TabInfo { title: "~/shop".into(), active: true, ..Default::default() }];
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
        workers: None,
        phone: Some(both),
        controlled: both.1.controls.as_deref(),
        watermark: true,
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
    (layout, px)
}

/// Draws the panel into the folder `NYX_PICTURES`, as PPM files, to be looked
/// at.
#[test]
#[ignore = "draws pictures; run with NYX_PICTURES=folder and --ignored"]
fn pictures_of_the_phone_panel() {
    let dir = std::path::PathBuf::from(std::env::var_os("NYX_PICTURES").expect("NYX_PICTURES"));
    let mut gpu = headless_gpu();
    let three = ["Pixel 9", "Tablet in the kitchen", "An old phone with a name that does not end so soon at all"];
    let mut asks = Panel::open();
    asks.step(&on(&three).phones, 1);
    asks.step(&on(&three).phones, 1);
    let lit = asks;
    asks.asks = Some(on(&three).phones[1].id);
    let off = |status| Shown { status, ..Shown::default() };
    let failed = "Port 47600 is in use by another program. Set another port under [remote] in the config file.";
    for (name, both, size) in [
        ("phone", (Panel::open(), Shown { said: Some("Paired with Pixel 9".into()), ..on(&three) }), (1440.0, 700.0, 2.0)),
        ("phone-kept", (Panel::open(), Shown { talk: Some(Talk { pane: 7, name: Some("Codex"), kept: true }), ..on(&three) }), (900.0, 700.0, 2.0)),
        ("phone-asks", (asks, on(&three)), (900.0, 600.0, 2.0)),
        ("phone-1x", (lit, on(&three)), (900.0, 600.0, 1.0)),
        ("phone-none", (Panel::open(), on(&[])), (900.0, 600.0, 2.0)),
        ("phone-paused", (Panel::open(), Shown { code: None, paused: Some(crate::remote::panel::paused(std::time::Duration::from_secs(500))), ..on(&three) }), (900.0, 600.0, 2.0)),
        ("phone-controls", (Panel::open(), Shown { sights: Sights { pages: true, screen: true, pictures: true, control: true }, controls: Some("Pixel 9 can control this Mac".into()), ..on(&three) }), (900.0, 700.0, 2.0)),
        ("phone-least", (Panel::default(), on(&three)), (360.0, 240.0, 2.0)),
        ("phone-narrow", (lit, on(&three)), (400.0, 520.0, 2.0)),
        ("phone-low", (lit, on(&three)), (700.0, 300.0, 2.0)),
        ("phone-off", (Panel::open(), off(Status::Off)), (900.0, 400.0, 2.0)),
        ("phone-waiting", (Panel::open(), off(Status::Waiting(crate::remote::route::OFF.into()))), (900.0, 400.0, 2.0)),
        ("phone-failed", (Panel::open(), off(Status::Failed(failed.into()))), (900.0, 400.0, 2.0)),
    ] {
        let (_, px) = drawn(&mut gpu, &both, size);
        let mut out = format!("P6 {} {} 255\n", px.w, px.h).into_bytes();
        out.extend(px.px.iter().flat_map(|p| [p[0], p[1], p[2]]));
        std::fs::write(dir.join(format!("{name}.ppm")), out).expect("the picture is written");
    }
}

#[test]
fn the_qr_code_is_drawn_black_on_white() {
    let mut gpu = headless_gpu();
    let both = (Panel::open(), on(&[]));
    let (layout, px) = drawn(&mut gpu, &both, (900.0, 600.0, 2.0));
    let white = layout.over.iter().find_map(|p| match p {
        crate::scene::Prim::Quad(q) if q.fill == [1.0; 4] => Some(q.rect),
        _ => None,
    });
    let white = white.expect("the white square");
    let colours: std::collections::HashSet<[u8; 3]> = px.area(white.x + 16.0, white.y + 16.0, white.x + white.w - 16.0, white.y + white.h - 16.0).map(|p| [p[0], p[1], p[2]]).collect();
    assert_eq!(colours, [[0, 0, 0], [255, 255, 255]].into(), "only black and white, with sharp edges");
}
