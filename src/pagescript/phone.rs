//! What the person does in a page from a phone: the calls to the script for it
//! (see `assets/phone.js`).

use nyx_remote::{LookAct, LookKey, LookNav};

use super::*;

/// The call that does `act`; `None` for what the browser does and not the page, and
/// for what no page does.
pub fn act(act: &LookAct) -> Option<String> {
    Some(match act {
        // It would be another click than the person asked for.
        LookAct::Tap { mods, .. } | LookAct::Key(_, mods) if !mods.is_none() => return None,
        LookAct::Tap { x, y, .. } => call("phoneTap", &[quote(x), quote(y)]),
        LookAct::Scroll { dx, dy } => call("phoneScroll", &[quote(dx), quote(dy)]),
        LookAct::Text(text) => call("phoneType", &[quote(text)]),
        LookAct::Key(key, _) => call("phonePress", &[quote(key_of(*key)?.name())]),
        LookAct::Nav(LookNav::Back | LookNav::Forward | LookNav::Reload) => return None,
        LookAct::Press { .. } | LookAct::Drag { .. } | LookAct::Move { .. } => return None,
    })
}

fn key_of(key: LookKey) -> Option<Key> {
    Some(match key {
        LookKey::Enter => Key::Return,
        LookKey::Backspace => Key::Backspace,
        LookKey::Tab => Key::Tab,
        LookKey::Esc => Key::Escape,
        LookKey::Up => Key::Up,
        LookKey::Down => Key::Down,
        LookKey::Left => Key::Left,
        LookKey::Right => Key::Right,
        _ => return None,
    })
}

/// How an error begins that is Chrome's own, and not of a script in the page.
const ASKED_CHROME: &str = "Runtime.evaluate: ";

/// Whether it was done, or why it was not, in words for a person: no element has
/// a number for them.
pub fn done(answer: Result<String, String>) -> Result<(), String> {
    match answer.and_then(|json| parse_done(&json)) {
        Ok(Found::Yes(())) => Ok(()),
        // Chrome presses, and then asks the page what became of it. A link has led
        // to another page by then, and the picture shows which.
        Err(why) if why.starts_with(ASKED_CHROME) => Ok(()),
        Ok(Found::Stale) => Err("the page changed just then, so nothing was done: look again".into()),
        Err(why) => Err(why.replace("e-1", "it")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nyx_remote::LookMods;

    #[test]
    fn what_a_phone_does_is_a_call_with_its_words_quoted() {
        let tap = act(&LookAct::Tap { x: 0.5, y: 1.0, mods: LookMods::NONE }).unwrap();
        assert!(tap.contains("__nyx.phoneTap(0.5, 1.0)"), "{tap}");
        let text = act(&LookAct::Text("a\"</script>".into())).unwrap();
        assert!(text.contains(r#"phoneType("a\"\u003c/script>")"#), "{text}");
        assert!(act(&LookAct::Key(LookKey::Enter, LookMods::NONE)).unwrap().contains(r#"phonePress("Return")"#));
        assert!(act(&LookAct::Key(LookKey::Esc, LookMods::NONE)).unwrap().contains(r#"phonePress("Escape")"#));
        assert_eq!(act(&LookAct::Nav(LookNav::Back)), None);
        let cmd = LookMods { cmd: true, ..LookMods::NONE };
        for other in [LookAct::Key(LookKey::Function(1), LookMods::NONE), LookAct::Key(LookKey::Enter, cmd), LookAct::Tap { x: 0.5, y: 0.5, mods: cmd }, LookAct::Move { x: 0.5, y: 0.5 }] {
            assert_eq!(act(&other), None, "{other:?}");
        }
    }

    #[test]
    fn why_nothing_was_done_names_no_number() {
        assert_eq!(done(Ok(r#"{"done":true,"note":null}"#.into())), Ok(()));
        assert_eq!(done(Ok(r#"{"error":"e-1 is disabled"}"#.into())), Err("it is disabled".into()));
        assert_eq!(done(Err("Runtime.evaluate: Cannot find context with specified id".into())), Ok(()), "a link led away");
        assert!(done(Ok(r#"{"stale":true}"#.into())).is_err() && done(Err("gone".into())) == Err("gone".into()));
    }
}
