use super::*;
use crate::scene::{FakeMeasure as Fake, Label};
use crate::tabs::Rename;

mod chrome;
mod prompts;

/// What a `View` borrows, with a page the person opened to start from.
struct Page {
    url: String,
    secure: bool,
    loading: bool,
    back: bool,
    forward: bool,
    editing: Option<Rename>,
    driver: Driver,
    profile: Profile,
    engine: Engine,
    last: String,
    now: String,
    prompt: Option<Prompt>,
    log: Vec<LogLine>,
    shown: Shown,
}

impl Page {
    fn person() -> Page {
        Page {
            url: "https://docs.nyx.test/surface/modes".into(),
            secure: true,
            loading: false,
            back: true,
            forward: false,
            editing: None,
            driver: Driver::Person,
            profile: Profile::Person,
            engine: Engine::WebKit,
            last: String::new(),
            now: String::new(),
            prompt: None,
            log: Vec::new(),
            shown: Shown::Page,
        }
    }

    fn driven() -> Page {
        let step = |verb, text: &str, note: &str| LogLine { at: (14, 6), verb, text: text.into(), note: note.into() };
        Page {
            driver: Driver::Agent("claude".into()),
            profile: Profile::Agent,
            last: "read the page".into(),
            now: "click e14".into(),
            log: vec![
                step(Verb::Open, "docs.nyx.test/surface", "ok"),
                step(Verb::Click, "e3 “Present modes”", "ok"),
                step(Verb::Read, "the page, 1 reference", "ok"),
                step(Verb::Click, "e14 “Fallback order”", "now"),
            ],
            ..Page::person()
        }
    }

    fn asking(ask: Ask) -> Page {
        Page { prompt: Some(Prompt { id: 2, ask }), ..Page::driven() }
    }

    fn failed(url: &str, failure: Failure) -> Page {
        Page { secure: false, shown: Shown::Failed { url: url.into(), failure }, ..Page::person() }
    }

    fn view(&self) -> View<'_> {
        View {
            url: &self.url,
            title: "Present modes",
            secure: self.secure,
            loading: self.loading,
            progress: 0.4,
            can_back: self.back,
            can_forward: self.forward,
            editing: self.editing.as_ref(),
            driver: &self.driver,
            profile: self.profile,
            engine: self.engine,
            last: &self.last,
            now: &self.now,
            prompt: self.prompt.as_ref(),
            log: &self.log,
            shown: &self.shown,
            status: "Loaded",
            dialog: false,
        }
    }
}

struct Drawn {
    labels: Vec<Label>,
    quads: Vec<crate::scene::Quad>,
    hits: Vec<(Rect, Hit)>,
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
}

fn drawn(page: &Page, pane: Rect, scale: f32, focused: bool) -> Drawn {
    drawn_with(page, &Extras::default(), pane, scale, focused)
}

fn drawn_with(page: &Page, extras: &Extras, pane: Rect, scale: f32, focused: bool) -> Drawn {
    drawn_as(page, extras, pane, scale, (focused, focused))
}

/// `focus`: whether the pane has it, and whether it has the keys.
fn drawn_as(page: &Page, extras: &Extras, pane: Rect, scale: f32, focus: (bool, bool)) -> Drawn {
    let mut m = Fake;
    let mut ui = Ui {
        s: scale,
        hair: scale.round().max(1.0),
        hover: Hit::None,
        m: &mut m,
        under: Vec::new(),
        over: Vec::new(),
        hits: Vec::new(),
        caret: None,
    };
    draw(&mut ui, pane, focus, 3, &page.view(), extras);
    let (mut labels, mut quads) = (Vec::new(), Vec::new());
    assert!(ui.over.is_empty(), "nothing over the palettes");
    for p in ui.under {
        match p {
            Prim::Label(l) => labels.push(l),
            Prim::Quad(q) => quads.push(q),
        }
    }
    Drawn { labels, quads, hits: ui.hits, caret: ui.caret }
}

fn pane(w: f32, h: f32) -> Rect {
    Rect::new(10.0, 20.0, w, h)
}

fn bands_of(page: &Page, pane: Rect, scale: f32) -> Bands {
    bands(pane, &page.view(), &Extras::default(), scale, &mut Fake)
}

fn site(url: &str) -> Ask {
    Ask::Site { link: Some((21, "Adapter list".into())), from: "docs.nyx.test".into(), url: url.into() }
}

fn field(id: Option<u32>, name: &str, value: &str, hidden: bool, password: bool) -> FormField {
    FormField { id, name: name.into(), value: value.into(), hidden, password }
}

fn form(fields: Vec<FormField>) -> Ask {
    let submit = Submit { action: "https://docs.nyx.test/report".into(), method: "post".into(), fields };
    Ask::Submit { id: 5, name: "Send report".into(), key: None, submit }
}

fn download(name: &str) -> Ask {
    Ask::Download { name: name.into(), host: "files.nyx.test".into(), by_page: false }
}

fn sent(name: &str) -> Ask {
    Ask::Download { name: name.into(), host: "files.nyx.test".into(), by_page: true }
}

fn give(files: &[&str]) -> Ask {
    let files = files.iter().map(|f| f.into()).collect();
    Ask::Files { id: 5, name: "Upload".into(), at: None, files, host: "docs.nyx.test".into() }
}

fn camera(host: &str) -> Ask {
    Ask::Permission { host: host.into(), what: "use your camera" }
}

fn every_state() -> Vec<Page> {
    let long = format!("https://gpu-notes.example/adapters?note={}", "x%3D".repeat(300));
    let fields = (0..40).map(|i| field(Some(i), &format!("Field {i}"), "some words to send along", i % 3 == 0, i == 4)).collect();
    vec![
        Page::person(),
        Page { url: String::new(), shown: Shown::Blank, ..Page::person() },
        Page { profile: Profile::Agent, loading: true, ..Page::person() },
        Page { editing: Some(Rename::new("https://docs.nyx.test/surface/modes", true)), ..Page::person() },
        Page::driven(),
        Page { driver: Driver::Paused("claude".into()), now: "you edited e4".into(), ..Page::driven() },
        Page::asking(site("https://gpu-notes.example/adapters?from=docs.nyx.test/surface/modes&show=metal")),
        Page::asking(site(&long)),
        Page::asking(form(fields)),
        Page::asking(Ask::Password { id: 7, name: "Password".into(), key: None, chars: 14, host: "docs.nyx.test".into() }),
        Page::asking(download("report.pdf")),
        Page::asking(give(&["/Users/me/a.png"])),
        Page::asking(give(&["/Users/me/a folder/a.png"; 60])),
        Page::asking(download(&"very-long-name-".repeat(200))),
        Page { prompt: Some(Prompt { id: 2, ask: camera("maps.nyx.test") }), ..Page::person() },
        Page { prompt: Some(Prompt { id: 2, ask: sent("report.pdf") }), ..Page::person() },
        Page::failed("http://localhost:3000/", Failure::Refused),
        Page::failed("https://old.nyx.test/", Failure::Certificate("The certificate for old.nyx.test expired on 2 November.".into())),
        Page::failed("https://docs.nyx.tset/", Failure::HostNotFound),
        Page::failed("https://docs.nyx.test/", Failure::Offline),
        Page::failed("https://docs.nyx.test/", Failure::Other("The answer made no sense.".into())),
    ]
}

/// The hits of a wide pane, without its address row.
fn answers(page: &Page) -> Vec<Hit> {
    let row = |h: &Hit| matches!(h, Hit::WebBack(_) | Hit::WebForward(_) | Hit::WebReload(_) | Hit::WebAddress(_) | Hit::WebSystem(_) | Hit::WebClose(_) | Hit::WebEngine(_));
    drawn(page, pane(744.0, 800.0), 1.0, true).hits.into_iter().map(|h| h.1).filter(|h| !row(h)).collect()
}
