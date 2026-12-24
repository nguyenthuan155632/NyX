use super::*;
use crate::scene::{FakeMeasure as Fake, Label, Quad};

mod bands;
mod lists;

/// A band of this file, whichever, for what holds for all of them.
enum Band {
    Suggestions(Suggestions),
    Find(Find),
    Downloads(Downloads),
    Dialog(Dialog),
    Clear(Clear),
}

impl Band {
    fn height(&self, ui: &mut Ui, w: f32, max_h: f32) -> f32 {
        match self {
            Band::Suggestions(v) => suggestions_height(ui, w, max_h, v),
            Band::Find(_) => find_height(ui, w, max_h),
            Band::Downloads(v) => downloads_height(ui, w, max_h, v),
            Band::Dialog(v) => dialog_height(ui, w, max_h, v),
            Band::Clear(v) => clear_height(ui, w, max_h, v),
        }
    }

    fn draw(&self, ui: &mut Ui, out: &mut Vec<Prim>, r: Rect) -> Hits {
        match self {
            Band::Suggestions(v) => draw_suggestions(ui, out, r, v, Hit::Suggestion(0)),
            Band::Find(v) => draw_find(ui, out, r, v, Hit::FindNext, true),
            Band::Downloads(v) => draw_downloads(ui, out, r, v, Hit::DownloadCancel(0)),
            Band::Dialog(v) => draw_dialog(ui, out, r, v, Hit::DialogOk, true),
            Band::Clear(v) => draw_clear(ui, out, r, v, Hit::ClearGo, true),
        }
    }
}

struct Drawn {
    labels: Vec<Label>,
    quads: Vec<Quad>,
    hits: Hits,
    caret: Option<Rect>,
}

impl Drawn {
    /// Every label, in the order drawn, with nothing between them.
    fn text(&self) -> String {
        self.labels.iter().map(|l| l.text.as_str()).collect()
    }

    fn has(&self, hit: Hit) -> bool {
        self.hits.iter().any(|(_, h)| *h == hit)
    }

    fn nothing(&self) -> bool {
        self.labels.is_empty() && self.quads.is_empty() && self.hits.is_empty()
    }

    /// Nothing is outside `r`, no two hits overlap and no text is one
    /// that a page could deceive with.
    fn check(&self, r: Rect, what: &str) {
        let inside = |b: &Rect| b.x >= r.x - 0.6 && b.y >= r.y - 0.6 && b.x + b.w <= r.x + r.w + 0.6 && b.y + b.h <= r.y + r.h + 0.6;
        for q in &self.quads {
            assert!(q.rect.w >= 0.0 && q.rect.h >= 0.0 && inside(&q.rect), "{what}: {q:?} in {r:?}");
        }
        for l in &self.labels {
            let w = Fake.text_width(&l.text, l.font, l.size).min(l.max_width.unwrap_or(f32::MAX));
            assert!(inside(&Rect::new(l.x, l.y - l.size / 2.0, w, l.size)), "{what}: {l:?} in {r:?}");
            assert_eq!(clean(&l.text), l.text, "{what}");
        }
        for (i, (a, hit)) in self.hits.iter().enumerate() {
            assert!(a.w > 0.0 && a.h > 0.0 && inside(a), "{what}: {hit:?} {a:?}");
            for (b, other) in &self.hits[i + 1..] {
                let over = a.x + 0.01 < b.x + b.w && b.x + 0.01 < a.x + a.w && a.y + 0.01 < b.y + b.h && b.y + 0.01 < a.y + a.h;
                assert!(!over, "{what}: {hit:?} and {other:?}");
            }
        }
    }
}

fn ui(m: &mut Fake, s: f32) -> Ui<'_> {
    Ui { s, hair: s.round().max(1.0), hover: UiHit::None, m, under: Vec::new(), over: Vec::new(), hits: Vec::new(), caret: None }
}

fn drawn(scale: f32, draw: impl FnOnce(&mut Ui, &mut Vec<Prim>) -> Hits) -> Drawn {
    let mut m = Fake;
    let mut ui = ui(&mut m, scale);
    let mut out = Vec::new();
    let hits = draw(&mut ui, &mut out);
    ui.under.append(&mut out);
    assert!(ui.over.is_empty(), "nothing over the palettes");
    assert!(ui.hits.is_empty() && ui.hover == UiHit::None, "the window's hits are left alone");
    let (mut labels, mut quads) = (Vec::new(), Vec::new());
    for p in ui.under {
        match p {
            Prim::Label(l) => labels.push(l),
            Prim::Quad(q) => quads.push(q),
        }
    }
    Drawn { labels, quads, hits, caret: ui.caret }
}

fn height(band: &Band, w: f32, max_h: f32, scale: f32) -> f32 {
    band.height(&mut ui(&mut Fake, scale), w, max_h)
}

/// The band at its own height, `w` points wide.
fn shown(band: &Band, w: f32, scale: f32) -> Drawn {
    let h = height(band, w * scale, 9000.0, scale);
    drawn(scale, |ui, out| band.draw(ui, out, Rect::new(10.0, 20.0, w * scale, h)))
}

fn typed(t: &str) -> TabEdit {
    TabEdit { text: t.into(), caret: t.len(), ..TabEdit::default() }
}

fn suggestion(bookmark: bool, title: &str, url: &str) -> Suggestion {
    Suggestion { bookmark, title: title.into(), url: url.into() }
}

fn download(name: &str, state: DownloadState) -> Download {
    Download { name: name.into(), state }
}

/// Text a page would like to be drawn as it is.
fn hostile() -> String {
    format!("pay\u{202E}load\n\u{200B}{}", "very long words ".repeat(400))
}

fn some_suggestions(n: usize) -> Suggestions {
    let rows = (0..n)
        .map(|i| match i {
            0 => suggestion(true, "Present modes", "https://docs.nyx.test/surface/modes"),
            1 => suggestion(false, &hostile(), &format!("https://docs.nyx.test/{}", hostile())),
            2 => suggestion(false, "", "https://accounts.bank.test.deep.shell.example.test:8443/a/long/path"),
            3 => suggestion(false, "Blank", "about:blank"),
            _ => suggestion(false, &format!("Page {i}"), &format!("http://localhost:3000/{i}")),
        })
        .collect();
    Suggestions { rows, chosen: Some(0) }
}

fn some_downloads() -> Downloads {
    Downloads {
        rows: vec![
            download("report.pdf", DownloadState::Going { done: 1_200_000, total: Some(8_400_000) }),
            download("archive.zip", DownloadState::Done { size: 8_400_000 }),
            download(&hostile(), DownloadState::Failed(hostile())),
            download("four.txt", DownloadState::Going { done: 10, total: None }),
            download("five.txt", DownloadState::Done { size: 0 }),
        ],
    }
}

fn dialog(kind: DialogKind, stop: Option<bool>) -> Dialog {
    Dialog { host: "example.com".into(), message: "Leave this page?\nWhat you typed is lost.".into(), kind, stop }
}

const ALL: Clear = Clear { history: true, cookies: true, cache: false, agents: Some(false), chrome: None };

fn every_band() -> Vec<Band> {
    let host = "accounts.bank.test.sign-in.secure.deep.shell.example.test".to_string();
    vec![
        Band::Suggestions(some_suggestions(1)),
        Band::Suggestions(some_suggestions(9)),
        Band::Suggestions(Suggestions { chosen: Some(7), ..some_suggestions(9) }),
        Band::Find(Find::default()),
        Band::Find(Find { field: typed("surface"), count: Some((3, 17)) }),
        Band::Find(Find { field: typed(&hostile()), count: Some((0, 0)) }),
        Band::Downloads(some_downloads()),
        Band::Downloads(Downloads { rows: some_downloads().rows.split_off(3) }),
        Band::Dialog(dialog(DialogKind::Alert, None)),
        Band::Dialog(dialog(DialogKind::Confirm, Some(true))),
        Band::Dialog(dialog(DialogKind::Leave, None)),
        Band::Dialog(dialog(DialogKind::Prompt(typed("a name")), Some(false))),
        Band::Dialog(Dialog { host, message: hostile(), kind: DialogKind::Prompt(typed(&hostile())), stop: Some(true) }),
        Band::Dialog(Dialog::default()),
        Band::Clear(ALL),
        Band::Clear(Clear::default()),
    ]
}

const WIDTHS: [f32; 14] = [90.0, 100.0, 125.0, 150.0, 180.0, 220.0, 236.0, 300.0, 339.0, 341.0, 430.0, 560.0, 744.0, 1600.0];

// The lists

fn page(time: &str, title: &str, url: &str, agent: bool) -> ListRow {
    ListRow { time: time.into(), title: title.into(), place: Place::Address(url.into()), agent, ..ListRow::default() }
}

fn file(name: &str, size: Option<u64>, state: RowState) -> ListRow {
    ListRow { time: "14:06".into(), title: name.into(), place: Place::Host("files.nyx.test".into()), agent: false, size, state }
}

fn history(n: usize) -> List {
    let mut today = vec![
        page("14:06", "Present modes", "https://docs.nyx.test/surface/modes", false),
        page("14:02", "Adapter list", "https://gpu-notes.example/adapters", true),
        page("13:00", &hostile(), &format!("https://docs.nyx.test/{}", hostile()), true),
    ];
    today.truncate(n);
    let earlier = (3..n).map(|i| page("09:00", &format!("Page {i}"), &format!("https://a.test/{i}"), false)).collect();
    List {
        days: vec![ListDay { name: "Today".into(), rows: today }, ListDay { name: "Yesterday".into(), rows: earlier }],
        chosen: Some(0),
        ..List::default()
    }
}

fn files() -> List {
    let rows = vec![
        file("report.pdf", Some(8_400_000), RowState::Fine),
        file("archive.zip", None, RowState::Failed("The disk is full".into())),
        file("old.txt", Some(12), RowState::Gone),
        file(&hostile(), Some(1), RowState::Failed(hostile())),
    ];
    List { kind: ListKind::Downloads, days: vec![ListDay { name: "Today".into(), rows }], chosen: Some(0), ..List::default() }
}

fn bookmarks() -> List {
    let rows = vec![page("", "Present modes", "https://docs.nyx.test/surface/modes", false), page("", "", "about:blank", false)];
    List { kind: ListKind::Bookmarks, days: vec![ListDay { name: String::new(), rows }], ..List::default() }
}

fn every_list() -> Vec<List> {
    vec![
        history(60),
        List { scroll: 411.0, chosen: Some(13), ..history(60) },
        List { scroll: 1e9, ..history(60) },
        List { clear: Some(ALL), ..history(60) },
        files(),
        List { chosen: Some(3), ..files() },
        bookmarks(),
        List::default(),
        List { kind: ListKind::Downloads, filter: typed(&hostile()), ..List::default() },
    ]
}
