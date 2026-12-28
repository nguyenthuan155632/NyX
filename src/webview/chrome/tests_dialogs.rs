//! What a page asks in an alert, a confirm or a prompt while an agent drives.

use super::*;
use crate::webbatch;
use crate::webflow::Store;
use crate::webflowrun;

/// What `rails-ujs` does for a link with `data-confirm` and `data-method`: one
/// handler for the document asks, and stops the event or sends a form.
const UJS: &str = r#"
    const stops = (e) => { e.preventDefault(); e.stopPropagation(); e.stopImmediatePropagation(); };
    document.addEventListener('click', (e) => {
      const link = e.target.closest('a[data-confirm]');
      if (link && !confirm(link.dataset.confirm)) stops(e);
    });
    document.addEventListener('click', (e) => {
      const link = e.target.closest('a[data-method]');
      if (!link) return;
      const form = document.createElement('form');
      form.method = 'post';
      form.action = link.href;
      form.innerHTML = `<input name=_method value="${link.dataset.method}" type=hidden><input type=submit>`;
      form.style.display = 'none';
      document.body.appendChild(form);
      form.querySelector('[type=submit]').click();
      stops(e);
    });"#;

/// The script of the page: the one above, or the real one when this names it.
fn ujs() -> String {
    match std::env::var_os("NYX_RAILS_UJS") {
        Some(path) => std::fs::read_to_string(path).unwrap() + "\nif (!window._rails_loaded) Rails.start();",
        None => UJS.into(),
    }
}

fn answer(r: &Request, _: u16) -> (String, String) {
    match r.path.split('?').next().unwrap_or_default() {
        "/link" => html(r#"<a onclick="return confirm('Sure?')" href="/done">Go</a>"#),
        "/rails" => html(&format!(r#"<a href="/cancel" data-confirm="Cancel this order?" data-method="post">Cancel</a><script>{}</script>"#, ujs())),
        // The same on a long page, whose text all changes with the click.
        "/long" => html(&format!(
            r#"<a href="/cancel" data-confirm="Cancel this order?" data-method="post" onmousedown="document.querySelectorAll('p').forEach((p, n) => p.textContent = 'Row ' + n)">Cancel</a>{}<script>{}</script>"#,
            "<p>Line</p>".repeat(60),
            ujs()
        )),
        "/asks" => html(
            r#"<button onclick="out.textContent = 'got ' + JSON.stringify(prompt('Your name?', 'nobody'))">name</button>
            <button onclick="out.textContent = [confirm('Sure?'), confirm('Really?')]">twice</button>
            <button onclick="alert('Hello')">greet</button>
            <button onclick="setTimeout(() => out.textContent = 'later ' + confirm('Later?'), 100)">later</button>
            <button onclick="setTimeout(() => out.textContent = 'late ' + confirm('Too late?'), 1500)">too late</button>
            <input aria-label=Note oninput="out.textContent = 'typed ' + confirm('Keep it?')">
            <p id=out>nothing</p>"#,
        ),
        "/done" => html("All done"),
        "/cancel" if r.method == "POST" => html("It was cancelled"),
        _ => html("Something else"),
    }
}

/// The page at `path`, and what `name` is in it.
fn at(rig: &mut Rig, server: &Server, path: &str, name: &str) -> String {
    rig.web(&["open", &server.url(path)]);
    rig.reference(name)
}

#[test]
#[ignore = "needs a browser"]
fn a_link_that_asks_first_is_followed_only_when_the_step_says_ok() {
    let server = Server::start(answer);
    let mut rig = Rig::new();
    let go = at(&mut rig, &server, "/link", "Go");
    has(&rig.web(&["click", &go]), "\nnote  the page asked “Sure?”; cancelled");
    let said = rig.web(&["click", &go, "--accept-dialog", "Other", "--changes"]);
    assert_eq!(said.lines().next(), Some("error  the page asked “Sure?”, which does not have “Other” in it; cancelled"));
    assert_eq!((rig.eval("location.pathname").as_str(), server.times("GET", "/done")), ("/link", 0));
    let said = rig.web(&["click", &go, "--accept-dialog", "--read"]);
    assert_eq!(said.lines().nth(1), Some("note  the page asked “Sure?”; answered OK"), "{said}");
    has(&said, "All done");
    // The one after it does not have it any more.
    let go = at(&mut rig, &server, "/link", "Go");
    has(&rig.web(&["click", &go]), "cancelled");
    let said = rig.web(&["click", &go, "--accept-dialog", "Sure?", "--until-text", "All done"]);
    starts(&said, "ok  ");
    has(&said, "\nnote  the page asked “Sure?”; answered OK");
    assert_eq!(server.times("GET", "/done"), 2);
}

#[test]
#[ignore = "needs a browser"]
fn a_link_of_rails_sends_its_form_once_the_step_says_ok() {
    let server = Server::start(answer);
    let mut rig = Rig::new();
    for more in [&[][..], &["--changes"], &["--read"]] {
        for path in ["/rails", "/long"] {
            let link = at(&mut rig, &server, path, "Cancel");
            let said = rig.web(&[&["click", link.as_str()], more].concat());
            // Whoever reads only the start of the reply sees it.
            assert_eq!(said.lines().nth(1), Some("note  the page asked “Cancel this order?”; cancelled"), "{said}");
            assert!(path != "/long" || more.is_empty() || said.lines().count() > 60, "{said}");
        }
    }
    assert_eq!(server.times("POST", "/cancel"), 0);
    let link = at(&mut rig, &server, "/rails", "Cancel");
    starts(&rig.web(&["click", &link, "--accept-dialog", "another order"]), "error  the page asked “Cancel this order?”");
    assert_eq!(server.times("POST", "/cancel"), 0);
    let said = rig.web(&["click", &link, "--accept-dialog", "this order", "--changes"]);
    assert_eq!(said.lines().nth(1), Some("note  the page asked “Cancel this order?”; answered OK"), "{said}");
    has(&said, "It was cancelled");
    assert_eq!(server.times("POST", "/cancel"), 1);
}

#[test]
#[ignore = "needs a browser"]
fn a_prompt_gets_what_the_step_says() {
    let server = Server::start(answer);
    let mut rig = Rig::new();
    let name = at(&mut rig, &server, "/asks", "name");
    for (more, got, became) in [
        (&["--dialog-answer", "abc"][..], r#"got "abc""#, "answered OK"),
        (&["--accept-dialog"], r#"got "nobody""#, "answered OK"),
        (&["--accept-dialog", "name", "--dialog-answer", ""], r#"got """#, "answered OK"),
        (&[], "got null", "cancelled"),
    ] {
        has(&rig.web(&[&["click", name.as_str()], more].concat()), &format!("\nnote  the page asked “Your name?”; {became}"));
        assert_eq!(rig.eval("out.textContent"), got, "{more:?}");
    }
    // An answer for prompts is none for a confirm.
    let twice = rig.reference("twice");
    has(&rig.web(&["click", &twice, "--dialog-answer", "abc"]), "“Sure?”; cancelled");
    assert_eq!(rig.eval("out.textContent"), "false,false");
}

#[test]
#[ignore = "needs a browser"]
fn all_that_one_step_opens_is_answered_and_nothing_after_it() {
    let server = Server::start(answer);
    let mut rig = Rig::new();
    let twice = at(&mut rig, &server, "/asks", "twice");
    has(&rig.web(&["click", &twice, "--accept-dialog"]), "\nnote  the page asked “Sure?”; answered OK\nnote  the page asked “Really?”; answered OK");
    assert_eq!(rig.eval("out.textContent"), "true,true");
    let said = rig.web(&["click", &twice, "--accept-dialog", "Really"]);
    assert_eq!(said.lines().take(2).collect::<Vec<_>>(), ["error  the page asked “Sure?”, which does not have “Really” in it; cancelled", "note  the page asked “Really?”; answered OK"]);
    assert_eq!(rig.eval("out.textContent"), "false,true");
    let greet = rig.reference("greet");
    has(&rig.web(&["click", &greet, "--accept-dialog", "Really"]), "\nnote  the page said “Hello”");
    // By a script a moment later, while the step still waits for the page.
    let later = rig.reference("later");
    has(&rig.web(&["click", &later, "--accept-dialog"]), "\nnote  the page asked “Later?”; answered OK");
    assert_eq!(rig.eval("out.textContent"), "later true");
    // Once it was answered it says OK to nothing.
    let late = rig.reference("too late");
    let said = rig.web(&["click", &late, "--accept-dialog"]);
    assert!(!said.contains("Too late?"), "{said}");
    rig.pass(2000);
    has(&rig.web(&["status"]), "\nnote  the page asked “Too late?”; cancelled");
    assert_eq!(rig.eval("out.textContent"), "late false");
}

#[test]
#[ignore = "needs a browser"]
fn keys_and_typing_say_ok_too() {
    let server = Server::start(answer);
    let mut rig = Rig::new();
    let twice = at(&mut rig, &server, "/asks", "twice");
    has(&rig.web(&["press", "Return", &twice, "--accept-dialog"]), "“Sure?”; answered OK");
    assert_eq!(rig.eval("out.textContent"), "true,true");
    // It has the focus now.
    has(&rig.web(&["press", "Return"]), "“Sure?”; cancelled");
    assert_eq!(rig.eval("out.textContent"), "false,false");
    let note = rig.reference("Note");
    has(&rig.web(&["type", &note, "a"]), "\nnote  the page asked “Keep it?”; cancelled");
    assert_eq!(rig.eval("out.textContent"), "typed false");
    has(&rig.web(&["type", &note, "b", "--accept-dialog", "Keep"]), "\nnote  the page asked “Keep it?”; answered OK");
    assert_eq!(rig.eval("out.textContent"), "typed true");
}

#[test]
#[ignore = "needs a browser"]
fn a_batch_and_a_flow_say_ok_where_their_steps_do() {
    let server = Server::start(answer);
    let mut rig = Rig::new();
    let link = at(&mut rig, &server, "/rails", "Cancel");
    let steps: Vec<webbatch::Step> = [format!("click {link}"), format!("click {link} --accept-dialog 'this order'")]
        .iter()
        .map(|line| webbatch::split(line).and_then(|words| webbatch::Step::new(&words.clone(), words, None)).unwrap())
        .collect();
    let said = webbatch::run(&steps, None, |step, _| Ok(rig.web(&step.words.iter().map(String::as_str).collect::<Vec<_>>()))).unwrap();
    println!("{said}");
    has(&said, "\nnote  the page asked “Cancel this order?”; cancelled");
    has(&said, "\nnote  the page asked “Cancel this order?”; answered OK");
    assert_eq!(server.times("POST", "/cancel"), 1);

    let folder = rig.folder.0.clone();
    let mut flow = |args: &[&str]| {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        let with = webflowrun::With { store: Store::new(&folder), most: None, input: &mut || Ok(String::new()), cwd: folder.clone() };
        let said = webflowrun::flow(&args, with, &mut |words, _| Ok(rig.web(&words.iter().map(String::as_str).collect::<Vec<_>>()))).unwrap();
        println!("flow {args:?}\n{said}");
        said
    };
    has(&flow(&["save", "cancel", "--done-text", "It was cancelled"]), "ok  saved cancel, 3 steps, no parameters, with --accept-dialog");
    has(&flow(&["list"]), "\ncancel  3 steps, no parameters, with --accept-dialog");
    has(&flow(&["show", "cancel"]), ", --accept-dialog “this order”");
    let said = flow(&["run", "cancel"]);
    starts(&said, "ok  ");
    has(&said, "\nnote  the page asked “Cancel this order?”; cancelled");
    has(&said, "\nnote  the page asked “Cancel this order?”; answered OK");
    assert_eq!(server.times("POST", "/cancel"), 2);
}
