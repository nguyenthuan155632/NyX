//! Pictures of the Git panel's Review section, to be looked at.

use super::*;
use crate::gitpanel::findings::tests::World;
use crate::gitpanel::{Key, Mods, Panel};
use crate::pilot::AgentKind;
use crate::ui::pilotbar::{Chip, Found, Goes, PilotView};
use crate::ui::{self, Hit};

/// Draws the window with `panel` in it into `NYX_PICTURES`, as a PPM file.
fn picture(gpu: &mut Gpu, name: &str, panel: &Panel, size: (f32, f32), hover: Hit) {
    picture_with(gpu, name, panel, size, hover, None, None);
}

/// The same with the editor `beside` the panel.
fn picture_beside(gpu: &mut Gpu, name: &str, panel: &Panel, size: (f32, f32), hover: Hit, beside: Option<&mut nyx_edit::Editor>) {
    picture_with(gpu, name, panel, size, hover, beside, None);
}

/// The same with Pilot's strip. The page of a finding has its mark.
fn picture_with(gpu: &mut Gpu, name: &str, panel: &Panel, (w, h): (f32, f32), hover: Hit, beside: Option<&mut nyx_edit::Editor>, pilot: Option<&PilotView>) {
    let dir = std::path::PathBuf::from(std::env::var_os("NYX_PICTURES").expect("NYX_PICTURES"));
    let theme = crate::config::Colors::default().theme();
    let s = 2.0;
    let (v, found) = (panel.view(s), panel.lit_in((w * s, h * s), s).and_then(|lit| Found::on_page(&lit)));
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
        workers: None,
        phone: None,
        controlled: None,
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
        pilot,
        found: found.as_ref(),
    };
    let layout = ui::build(&st, gpu);
    let metrics = CellMetrics::new(gpu, "Menlo", 14.0, s.into());
    let [r, g, b] = theme.bg.map(|v| v as f32 / 255.0);
    let mut rect = ui::content_rect(w * s, h * s, s);
    rect.w -= crate::gitpanel::docked(panel.open, w) * s;
    let area = rect.inset(8.0 * s);
    let term = beside.map(|editor| {
        let (cols, lines) = ((area.w / metrics.cell_w) as usize, (area.h / metrics.cell_h) as usize);
        editor.resize(cols, lines);
        let mut bytes = Vec::new();
        nyx_edit::view::Screen::new("~/workspaces/shop".into()).draw(editor, &mut bytes);
        pane_term(cols, lines, &theme, &String::from_utf8(bytes).unwrap())
    });
    let scene = Scene {
        clear: [r, g, b, 1.0],
        watermark: layout.watermark,
        under: &layout.under,
        panes: term.iter().map(|(_, term)| PaneView { id: 1, term, rect, area, focused: true, preedit: "", link: None, find: None }).collect(),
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
        let request = Chip { label: "Finding submit".into(), lines: 31, around: None, gone: false };
        let mut pilot = PilotView { request: Some(request), keys: true, full: true, ..PilotView::default() };
        pilot.goes = Goes::To(AgentKind::Claude, "Claude · shop".into());
        picture_with(&mut gpu, &format!("review-fix-{tag}"), &p, size, Hit::None, None, Some(&pilot));
        press(&mut p, Key::Char("e".into()));
        picture(&mut gpu, &format!("review-words-{tag}"), &p, size, Hit::None);
    }
    pictures_of_going_about(&mut gpu, &advances);
    pictures_of_several_reviewers(&mut gpu, &advances);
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

/// A finding with several places: both sides of its diff, a removed line, the
/// list with a filter, the editor with its lines marked and with others, and
/// lines that moved.
fn pictures_of_going_about(gpu: &mut Gpu, advances: &[f32]) {
    use crate::gitpanel::findings::{At, InEditor};
    use crate::gitpanel::branches::tests::commit;
    use nyx_edit::reviewed::{Reviewed, Show, digest};
    use serde_json::json;
    let size = (1440.0, 900.0);
    let mut w = World::new("pictures-about");
    let (review, _) = w.start("Checkout, before the release");
    let at = |side: &str, start: u32, end: u32| json!({"kind": "diff", "path": "src/checkout.ts", "side": side, "start": start, "end": end});
    let evidence = "The handler is attached twice, so one click sends two requests:\n\n```\nPOST /orders 201\nPOST /orders 201\n```";
    w.publish(&review, ("submit", 1, evidence), json!([at("new", 200, 201), at("old", 200, 200), {"kind": "file", "path": "src/order.ts", "start": 4, "end": 9}]));
    w.publish(&review, ("price", 1, "It is computed on each render."), json!([at("new", 12, 12)]));
    for i in 0..9 {
        w.publish(&review, (&format!("order-{i}"), 1, "Why."), json!([{"kind": "file", "path": "src/order.ts", "start": i + 1, "end": i + 2}]));
    }
    let press = |p: &mut Panel, key: &str| {
        let key = if key == "↩" { Key::Enter } else { Key::Char(key.into()) };
        p.key(&key, Mods::default());
        p.run_jobs();
    };
    let panel = |w: &World, (width, height): (f32, f32)| {
        let mut p = w.panel(width);
        p.set_window(width, height);
        p.set_ui_advances(advances.to_vec());
        p
    };
    let mut p = panel(&w, size);
    press(&mut p, "/");
    p.paste("file:order sev:high");
    picture(gpu, "review-filter", &p, size, Hit::GitRow(0));
    p.paste(" cat:perf");
    picture(gpu, "review-filter-none", &p, size, Hit::None);

    let mut p = panel(&w, size);
    press(&mut p, "↩");
    picture(gpu, "review-places", &p, size, Hit::None);
    press(&mut p, "d");
    picture(gpu, "review-split", &p, size, Hit::None);
    press(&mut p, "]");
    picture(gpu, "review-split-removed", &p, size, Hit::None);
    press(&mut p, "d");
    press(&mut p, "]");
    picture(gpu, "review-place-file", &p, size, Hit::None);
    press(&mut p, "?");
    picture(gpu, "review-sheet", &p, size, Hit::None);

    let mut p = panel(&w, size);
    press(&mut p, "↩");
    let doc = nyx_edit::doc::Doc::open(&w.work.join("src/checkout.ts")).unwrap();
    let mut editor = nyx_edit::Editor::new(doc, Default::default());
    editor.resize(80, 40);
    let lines = Reviewed { start: 200, end: 201, digest: digest(["submit();", "submit();"]) };
    for (same, name) in [(true, "review-editor"), (false, "review-editor-other")] {
        let lines = if same { lines } else { Reviewed { digest: 7, ..lines } };
        editor.show(Show::Lines(lines));
        p.show_in_editor(&[InEditor { at: At { review: review.clone(), finding: nyx_review::FindingId::new(0, "submit"), location: 0 }, same }]);
        picture_beside(gpu, name, &p, size, Hit::None, Some(&mut editor));
    }

    let was = std::fs::read_to_string(w.work.join("src/checkout.ts")).unwrap();
    commit(&w.work, "src/checkout.ts", &format!("import {{ guard }} from './guard';\n\n{was}"), "Move");
    let mut p = panel(&w, size);
    press(&mut p, "↩");
    picture(gpu, "review-moved", &p, size, Hit::None);
    press(&mut p, "X");
    picture(gpu, "review-dismiss", &p, size, Hit::None);
}

const CHECKOUT: &str = "import { api } from './api';
import { total } from './order';

export function Checkout({ cart }) {
  const [error, setError] = useState(null);

  async function submit() {
    setError(null);
    try {
      const order = await api.post('/orders', cart);
      navigate(`/orders/${order.id}`);
    } catch (e) {
      setError(e.message);
    }
  }

  return (
    <form>
      <Summary lines={cart.lines} total={total(cart)} />
      {error && <Alert>{error}</Alert>}
      <Button onClick={submit}>Place order</Button>
    </form>
  );
}
";

/// Two reviewers of one branch, who found the same and say otherwise of it:
/// the list with statuses, rows marked and its menu, the page of the two, its
/// menu, and the dialog that asks for a name.
fn pictures_of_several_reviewers(gpu: &mut Gpu, advances: &[f32]) {
    use crate::gitpanel::branches::tests::{commit, git};
    use nyx_review::{FindingId, Status};
    use serde_json::{Value, json};
    let mut w = World::new("pictures-several");
    git(&w.work, &["switch", "-q", "main"]);
    std::fs::create_dir_all(w.work.join("src/pages")).unwrap();
    commit(&w.work, "src/pages/checkout.tsx", &CHECKOUT.replace("    setError(null);\n", "    if (busy.current) return;\n    busy.current = true;\n"), "Checkout page");
    commit(&w.work, "src/pages/order.ts", "export function total(cart) {\n  return cart.total;\n}\n", "Order total");
    git(&w.work, &["switch", "-q", "-c", "checkout-errors"]);
    commit(&w.work, "src/pages/checkout.tsx", CHECKOUT, "Say what went wrong");
    commit(&w.work, "src/pages/order.ts", "export function total(cart) {\n  return cart.lines.reduce((sum, l) => sum + l.price * l.count, 0);\n}\n", "Add the lines up");
    let (review, _) = w.start("Checkout says what went wrong");
    let (safety, perf) = (w.join(&review, "safety"), w.join(&review, "performance"));
    let finding = |id: &str, how: [&str; 3], title: &str, impact: &str, evidence: &str, at: Value| {
        json!({"version": 1, "id": id, "sequence": 1, "severity": how[0], "category": how[1], "confidence": how[2], "title": title, "impact": impact, "evidence": evidence, "locations": [at],
            "suggestion": "Keep a flag while the request is out, as before.", "reproduce": ["Fill the cart", "Click Place order twice"], "expected": "One order", "actual": "Two orders"})
    };
    let at = |path: &str, start: u32, end: u32| json!({"kind": "diff", "path": path, "side": "new", "start": start, "end": end});
    let file = |path: &str, start: u32, end: u32| json!({"kind": "file", "path": path, "start": start, "end": end});
    let page = "src/pages/checkout.tsx";
    w.found(&review, Some(&safety), &finding("submit", ["high", "correctness", "reproduced"], "Two clicks on Place order create two orders", "Whoever clicks twice pays for two orders.", "Nothing stops the second click while the first request is out:\n\n```\nPOST /orders 201\nPOST /orders 201\n```", at(page, 7, 11)));
    w.found(&review, Some(&perf), &finding("order", ["low", "correctness", "possible"], "A second click on Place order sends a request for nothing", "The server drops the second order of a cart, so only the request is lost.", "`orders.create` has a unique index on the cart. I did not run it.", at(page, 10, 10)));
    w.found(&review, None, &finding("total", ["medium", "correctness", "likely"], "The total leaves out the discount", "The page asks for more than the server charges.", "`cart.total` had it.", at("src/pages/order.ts", 2, 2)));
    w.found(&review, Some(&perf), &finding("reduce", ["low", "performance", "likely"], "The total is added up on every key press", "Typing in a large cart lags.", "The page renders for each change of a field.", at("src/pages/order.ts", 2, 2)));
    w.found(&review, Some(&safety), &finding("message", ["medium", "reliability", "reproduced"], "The person sees the text of a network error", "\"Failed to fetch\" says nothing to them.", "Shown as it comes.", file(page, 13, 13)));
    w.found(&review, None, &finding("form", ["low", "improvement", "likely"], "Return in a field reloads the page", "The form has no handler of its own.", "The button is no submit button.", file(page, 18, 22)));
    let id = |by, id: &str| FindingId::new(by, id);
    let press = |p: &mut Panel, key: &str| {
        let key = match key {
            "↩" => Key::Enter,
            "Esc" => Key::Escape,
            c => Key::Char(c.into()),
        };
        p.key(&key, Mods::default());
        p.run_jobs();
    };
    for (size, tag) in [((1440.0, 900.0), "wide"), ((1100.0, 700.0), "narrow")] {
        let panel = |w: &World| {
            let mut p = w.panel(size.0);
            p.set_window(size.0, size.1);
            p.set_ui_advances(advances.to_vec());
            p
        };
        let shot = |gpu: &mut Gpu, name: &str, p: &Panel| picture(gpu, &format!("{name}-{tag}"), p, size, Hit::None);
        let mut p = panel(&w);
        if tag == "wide" {
            shot(gpu, "review-group", &p);
            press(&mut p, "↩");
            shot(gpu, "review-competing-diff", &p);
            w.service.say(&review, &[id(2, "reduce")], Status::Dismissed, None).unwrap();
            w.service.say(&review, &[id(1, "message")], Status::Assigned, Some("Kim".into())).unwrap();
            w.service.say(&review, &[id(0, "total")], Status::Resolved, None).unwrap();
            w.service.checked(&review, &[id(0, "total")], Some(true)).unwrap();
            w.service.say(&review, &[id(0, "form")], Status::Resolved, None).unwrap();
            w.service.checked(&review, &[id(0, "form")], Some(false)).unwrap();
            p = panel(&w);
        }
        shot(gpu, "review-statuses", &p);
        press(&mut p, "j");
        press(&mut p, "s");
        press(&mut p, "j");
        shot(gpu, "review-status-menu", &p);
        press(&mut p, "Esc");
        for key in [" ", "j", "j", " "] {
            press(&mut p, key);
        }
        shot(gpu, "review-marked", &p);
        press(&mut p, "c");
        shot(gpu, "review-copied", &p);
        press(&mut p, "Esc");
        press(&mut p, "g");
        press(&mut p, "g");
        press(&mut p, "↩");
        shot(gpu, "review-two", &p);
        press(&mut p, "s");
        shot(gpu, "review-two-menu", &p);
        press(&mut p, "Esc");
        press(&mut p, "e");
        shot(gpu, "review-competing", &p);
        press(&mut p, "t");
        shot(gpu, "review-assign", &p);
        press(&mut p, "Esc");
        press(&mut p, "n");
        shot(gpu, "review-resolved", &p);
    }
}
