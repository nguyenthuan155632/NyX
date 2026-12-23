//! What a page does when an agent uses it, beside what `nyx web` said it did:
//! small pages made as real sites make theirs, in both engines. By name:
//! `cargo test -p nyx --test webkit -- --ignored agent-` and
//! `cargo test -p nyx --bin nyx webview::chrome::tab::tests::agent_ -- --ignored`.

use std::time::Duration;

use crate::webview::testsite::{Drives, Request, Server, html};

type Scenario = fn(&mut dyn Drives);

pub const SCENARIOS: [(&str, Scenario); 12] = [
    ("agent-keys", keys),
    ("agent-suggestion", suggestion),
    ("agent-pointed-at", pointed_at),
    ("agent-keyup", keyup),
    ("agent-editor", editor),
    ("agent-unread-answer", unread_answer),
    ("agent-words", words),
    ("agent-incomplete-form", incomplete_form),
    ("agent-leaves", leaves),
    ("agent-lines", lines),
    ("agent-unnamed", unnamed),
    ("agent-taken-over", taken_over),
];

const OUT: &str = "<p id=out>nothing</p>";

fn page(r: &Request, _: u16) -> (String, String) {
    let body = match r.path.split('?').next().unwrap_or_default() {
        "/keys" => {
            r##"<form onsubmit="event.preventDefault();out.textContent='sent '+this.q.value"><input name=q aria-label=Query></form>
            <a href="#there" onclick="out.textContent='followed'">Link</a><button onclick="out.textContent='pressed'">Button</button>
            <input type=checkbox aria-label=Check onchange="out.textContent='checked '+this.checked">
            <button onclick="box.showModal()">Open</button><dialog id=box onclose="out.textContent='closed'">In front</dialog>"##
        }
        // A list that goes when its field loses the focus, and keeps it from
        // doing so while the mouse is down in the list.
        "/suggestion" => {
            r#"<div id=root><label>City <input id=q></label><div id=list></div></div><script>
            q.oninput = () => { list.innerHTML = ['Hanoi', 'Haiphong'].map((x) => `<button data-x="${x}">${x}</button>`).join(''); };
            q.onblur = () => list.replaceChildren();
            root.addEventListener('mousedown', (e) => { if (e.target.dataset.x) e.preventDefault(); });
            root.addEventListener('click', (e) => { if (e.target.dataset.x) out.textContent = 'chose ' + e.target.dataset.x; });</script>"#
        }
        // Chooses only what the mouse was over, as known after a render.
        "/pointed-at" => {
            r#"<div role=listbox aria-label=Fruit><div role=option>Apple</div><div role=option>Pear</div></div><script>let over = null;
            for (const o of document.querySelectorAll('[role=option]')) { o.onmousemove = () => setTimeout(() => { over = o; }); o.onclick = () => { if (over === o) out.textContent = 'chose ' + o.textContent; }; }</script>"#
        }
        // Takes the text at a keyup, and clears what it did not take.
        "/keyup" => {
            r#"<input aria-label=Day onkeyup="this.taken = this.value" onblur="this.value = this.taken ?? ''; out.textContent = 'has ' + this.value"><button>Next</button>"#
        }
        // Draws its text from a model of its own.
        "/editor" => {
            r#"<div id=e contenteditable aria-label=Message></div><script>let model = '';
            e.addEventListener('beforeinput', (i) => { i.preventDefault(); if (i.inputType === 'insertText') model += i.data; e.textContent = model; out.textContent = 'model ' + model; });</script>"#
        }
        "/unread" => r#"<button onclick="fetch('/saved', { method: 'POST' }).then((r) => { out.textContent = r.ok ? 'saved' : 'failed'; })">Save</button>"#,
        "/words" => {
            r#"<div role=combobox aria-label=Rows tabindex=0>25 rows</div><button aria-label=Cart>3 items</button><p>Price $19<sup>99</sup></p>
            <svg width=300 height=60><text y=30>Revenue 480</text></svg>"#
        }
        // Saves when the field is left, also for nothing.
        "/leaves" => r#"<input aria-label=Price onblur="out.textContent='saved '+this.value"><p id=text>Some words</p>"#,
        // Return sends what is there; the text comes from a model of its own.
        "/chat" => {
            r#"<div id=e contenteditable aria-label=Message></div><script>let model = [''];
            e.addEventListener('keydown', (k) => { if (k.key === 'Enter') { k.preventDefault(); out.textContent = 'sent'; } });
            e.addEventListener('beforeinput', (i) => { i.preventDefault(); if (i.inputType === 'insertText') model = (model.join('/') + i.data).split(/[\n/]/); else if (i.inputType === 'insertParagraph') model.push('');
              e.textContent = model.join(' '); out.textContent = 'model ' + model.join('/'); });</script>"#
        }
        // Drawn as something to press, with nothing that says so.
        "/unnamed" => {
            r#"<style>.p{cursor:pointer}</style><div class=p onclick="out.textContent='card'"><b>Clickable</b> card</div><div tabindex=0>Reached by keys</div>
            <div role=slider tabindex=0 aria-label=Volume aria-valuenow=5></div><ul role=tree><li role=treeitem>Branch</ul>
            <div class=p onclick="out.textContent='row'"><input type=checkbox aria-label=Pick onclick="event.stopPropagation()"><span>From Anna</span> <span>Hello there</span></div>
            <label class=p><input type=checkbox> Agree</label><button class=p><span>Real</span></button><h2 class=p>Heading</h2><pre tabindex=0>some code</pre>"#
        }
        "/wrapped" => r#"<body style="cursor:pointer" onclick="1"><p>Only words</p><p>And more</p>"#,
        // Busy with the mouse that comes, for as long as its server takes.
        "/busy" => {
            r#"<button onmousemove="const x = new XMLHttpRequest(); x.open('GET', '/moved', false); x.send()" onclick="fetch('/clicked')">Pay</button>"#
        }
        "/moved" => {
            std::thread::sleep(Duration::from_millis(400));
            ""
        }
        "/form" => r#"<form action=/sent><label>Name <input name=n required></label><button>Send</button></form>"#,
        // None of these is held back as the one above, but for the custom message.
        "/forms" => {
            r#"<form action=/unchecked novalidate><input name=n required><button>Unchecked</button></form>
            <form action=/draft><input name=n required><button formnovalidate>Draft</button></form>
            <form action=/custom><input name=n aria-label=Code value=x><button>Custom</button></form>
            <form action=/script id=s><input name=n required><button onclick="s.submit()">Script</button></form>
            <script>document.querySelector('[aria-label=Code]').setCustomValidity('Taken already')</script>"#
        }
        "/saved" => return ("200 OK\r\nContent-Type: application/json\r\nCache-Control: no-store".into(), r#"{"saved":true}"#.into()),
        _ => "<h1>Sent</h1>",
    };
    html(&format!("{body}{OUT}"))
}

fn open(rig: &mut dyn Drives, path: &str) -> (Server, String) {
    let server = Server::start(page);
    let said = rig.web(&["open", &server.url(path)], None);
    (server, said)
}

/// The reference of what is called `name` in what `open` said.
fn mark(said: &str, name: &str) -> String {
    let line = said.lines().find(|l| l.ends_with(&format!("  {name}"))).unwrap_or_else(|| panic!("no {name:?} in {said}"));
    line.split_whitespace().next().unwrap().into()
}

/// A command whose prompts the person allows.
fn does(rig: &mut dyn Drives, words: &[&str]) -> String {
    let mut said = rig.web(words, None);
    while said.starts_with("needs-permission") {
        assert!(rig.allows());
        let prompt = said.split_whitespace().nth(1).unwrap().to_string();
        said = rig.web(&["wait", &prompt], None);
    }
    said
}

#[track_caller]
fn shows(rig: &mut dyn Drives, text: &str) {
    let page = rig.web(&["read"], None);
    assert!(page.contains(text), "{text:?} in {page}");
}

/// Keys do what they do for a person.
fn keys(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/keys");
    let query = mark(&said, "Query");
    rig.web(&["type", &query, "lamp"], None);
    does(rig, &["press", "Return", &query]);
    shows(rig, "sent lamp");
    does(rig, &["press", "Return", &mark(&said, "Link")]);
    shows(rig, "followed");
    does(rig, &["press", "Return", &mark(&said, "Button")]);
    shows(rig, "pressed");
    does(rig, &["press", "Space", &mark(&said, "Check")]);
    shows(rig, "checked true");
    rig.web(&["click", &mark(&said, "Open")], None);
    rig.web(&["press", "Escape"], None);
    shows(rig, "closed");
}

/// A click whose mousedown the page prevents takes the focus from no field.
fn suggestion(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/suggestion");
    let list = rig.web(&["type", &mark(&said, "City"), "Ha", "--read"], None);
    let (before, _) = list.split_once(" Haiphong]").expect("a suggestion");
    let id = before.rsplit('[').next().unwrap().to_string();
    rig.web(&["click", &id], None);
    shows(rig, "chose Haiphong");
}

/// The mouse is over what it presses, and was a moment before.
fn pointed_at(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/pointed-at");
    rig.web(&["click", &mark(&said, "Pear")], None);
    shows(rig, "chose Pear");
}

/// Typing is heard by a page that listens to keys.
fn keyup(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/keyup");
    rig.web(&["type", &mark(&said, "Day"), "2026-03-04"], None);
    rig.web(&["click", &mark(&said, "Next")], None);
    shows(rig, "has 2026-03-04");
}

/// An editor that keeps its own copy gets what is typed.
fn editor(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/editor");
    rig.web(&["type", &mark(&said, "Message"), "Hello"], None);
    shows(rig, "model Hello");
}

/// An answer that is there is not waited for because the page does not read it.
fn unread_answer(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/unread");
    let said = rig.web(&["click", &mark(&said, "Save"), "--read"], None);
    assert!(said.contains("saved") && !said.contains("not settled"), "{said}");
}

/// What a person sees is in the text, also beside a name.
fn words(rig: &mut dyn Drives) {
    open(rig, "/words");
    let page = rig.web(&["read"], None);
    let missing: Vec<&str> = ["25 rows", "3 items", "Revenue 480"].into_iter().filter(|w| !page.contains(w)).collect();
    assert!(missing.is_empty() && !page.contains("$1999"), "{missing:?} not in {page}");
}

/// A form that the browser will not send is not said to be sent.
fn incomplete_form(rig: &mut dyn Drives) {
    let (server, said) = open(rig, "/form");
    let said = does(rig, &["click", &mark(&said, "Send")]);
    assert_eq!(server.times("GET", "/sent"), 0);
    assert!(said.contains("Name"), "names the field that is missing: {said}");

    for (button, path) in [("Unchecked", "/unchecked"), ("Draft", "/draft")] {
        let (server, said) = open(rig, "/forms");
        does(rig, &["click", &mark(&said, button)]);
        shows(rig, "Sent");
        assert_eq!(server.times("GET", path), 1, "{button}");
    }
    let (server, said) = open(rig, "/forms");
    let said = does(rig, &["click", &mark(&said, "Custom")]);
    assert!(said.contains("Taken already") && server.times("GET", "/custom") == 0, "{said}");
    // The browser would hold it back, but the page sends it itself: where the
    // person is asked about forms, they were not about this one.
    let (server, said) = open(rig, "/forms");
    let asks = said.contains("this page is in WebKit");
    let said = rig.web(&["click", &mark(&said, "Script")], None);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(server.times("GET", "/script"), usize::from(!asks), "{said}");
}

/// A click on what takes no focus takes it from the field that has it.
fn leaves(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/leaves");
    rig.web(&["type", &mark(&said, "Price"), "25"], None);
    assert!(!rig.web(&["read"], None).contains("saved"));
    rig.web(&["click", "--at", "20,40"], None);
    shows(rig, "saved 25");
}

/// Lines are typed into a chat without the key that sends it.
fn lines(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/chat");
    rig.web(&["type", &mark(&said, "Message"), "one\ntwo"], None);
    shows(rig, "model one/two");
}

/// What a person sees they can press has a reference, once and by its words.
fn unnamed(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/unnamed");
    let page = rig.web(&["read"], None);
    for want in [" Clickable card]", " Reached by keys]", " Volume: 5]", " Branch]", " From Anna] Hello there", "## [e"] {
        assert!(page.contains(want), "{want:?} in {page}");
    }
    assert!(said.contains(", 9 references") && !page.contains(" some code]"), "{said}\n{page}");
    // Reading again finds the same ones, and no more.
    assert_eq!(rig.web(&["read"], None), page);
    rig.web(&["click", &mark(&said, "Clickable card")], None);
    shows(rig, "card");
    rig.web(&["click", &mark(&said, "From Anna")], None);
    shows(rig, "row");
    let (_server, said) = open(rig, "/wrapped");
    assert!(said.contains(", 0 references"), "{said}");
}

/// Nothing is done to a page any more once the person took it over, though the
/// mouse was on its way.
fn taken_over(rig: &mut dyn Drives) {
    let (server, said) = open(rig, "/busy");
    let said = rig.taken_over(&["click", &mark(&said, "Pay")], &|| server.times("GET", "/moved") > 0);
    assert!(said.starts_with("paused  "), "{said}");
    assert_eq!(server.times("GET", "/clicked"), 0);
}
