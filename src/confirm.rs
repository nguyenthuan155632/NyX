//! Asking before closing panes that still run something: quitting, closing
//! a window or a tab, closing a pane. Also before moving a file of the
//! sidebar to the Trash.

/// What is about to be closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    App,
    Window,
    Tab,
    Pane,
}

/// The question to ask, in a native alert.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prompt {
    pub title: &'static str,
    pub text: String,
    /// The button that goes ahead; the other one is Cancel.
    pub button: &'static str,
}

/// Names listed in full; more are counted.
const MAX_NAMES: usize = 4;

/// The question for closing `scope`, given what runs in the panes it would
/// close: one entry per busy pane, the name of its program when known.
/// `None` when nothing runs, so it closes without asking.
pub fn prompt(scope: Scope, running: &[Option<String>]) -> Option<Prompt> {
    let (title, button, place) = match scope {
        Scope::App => ("Quit NyX?", "Quit", "a pane"),
        Scope::Window => ("Close this window?", "Close", "this window"),
        Scope::Tab => ("Close this tab?", "Close", "this tab"),
        Scope::Pane => ("Close this pane?", "Close", "this pane"),
    };
    let text = match running {
        [] => return None,
        [one] => match one.as_deref().filter(|n| !n.is_empty()) {
            Some(name) => format!("{name} is running in {place}."),
            None => format!("A program is running in {place}."),
        },
        all => {
            let names: Vec<&str> = all
                .iter()
                .take(MAX_NAMES)
                .map(|n| n.as_deref().filter(|n| !n.is_empty()).unwrap_or("a program"))
                .collect();
            let list = match all.len().saturating_sub(MAX_NAMES) {
                0 => names.join(", "),
                more => format!("{} and {more} more", names.join(", ")),
            };
            format!("{} panes are running programs: {list}.", all.len())
        }
    };
    Some(Prompt { title, text, button })
}

/// The question for closing `scope` anyway, asked for again while an
/// editor in it still asks about its unsaved changes.
pub fn still_asking(scope: Scope) -> Prompt {
    let button = if scope == Scope::App { "Quit" } else { "Close" };
    Prompt {
        title: "An editor is still asking.",
        text: format!("{button} anyway? What it has not saved is lost."),
        button,
    }
}

/// The question before the run `name` is stopped, in which `going` tasks have not
/// ended. `None` when there is nothing to lose.
pub fn stop_run(name: &str, going: usize) -> Option<Prompt> {
    let tasks = match going {
        0 => return None,
        1 => "1 task of “{}” has not ended. It is cancelled, and its page closes unless you took it over.",
        _ => "{n} tasks of “{}” have not ended. They are cancelled, and their pages close but for one you took over.",
    };
    Some(Prompt { title: "Stop this run?", text: tasks.replace("{n}", &going.to_string()).replace("{}", name), button: "Stop" })
}

/// The question before moving `name` to the Trash.
pub fn trash(name: &str) -> Prompt {
    Prompt {
        title: "Move to the Trash?",
        text: format!("Move “{name}” to the Trash? It can be put back from there."),
        button: "Move to Trash",
    }
}

/// Shows `prompt` as a sheet on `window` (or, without one, on its own) and
/// waits for the answer: true to go ahead. Return goes ahead, Escape
/// cancels.
///
/// It runs a modal loop inside the event handler. winit delivers no events
/// meanwhile (they wait until it returns), so nothing re-enters the app.
/// Call `App::end_voice` first: the microphone would stay on.
pub fn ask(prompt: &Prompt, window: Option<&winit::window::Window>) -> bool {
    ask_with(prompt, window, false)
}

/// `ask`, with no default button: Return does nothing, Esc cancels, and
/// only a click on the other button goes ahead.
pub fn ask_safe(prompt: &Prompt, window: Option<&winit::window::Window>) -> bool {
    ask_with(prompt, window, true)
}

/// The key equivalents of the go and Cancel buttons. Cancel is always Esc;
/// the go button is Return, but for a safe question, where it has none.
fn keys(safe: bool) -> (&'static str, &'static str) {
    (if safe { "" } else { "\r" }, "\u{1b}")
}

fn ask_with(prompt: &Prompt, window: Option<&winit::window::Window>, safe: bool) -> bool {
    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send, msg_send_id};
    use objc2_app_kit::NSView;
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    fn ns_string(text: &str) -> Retained<AnyObject> {
        let text = std::ffi::CString::new(text.replace('\0', "")).unwrap_or_default();
        // SAFETY: a NUL-terminated UTF-8 string; NSString copies it.
        unsafe { msg_send_id![class!(NSString), stringWithUTF8String: text.as_ptr()] }
    }

    /// NSAlertFirstButtonReturn.
    const FIRST_BUTTON: isize = 1000;

    // SAFETY: called on the main thread from the event handler; plain
    // NSAlert / NSApplication / NSWindow messages with the documented
    // argument types. The view pointer comes from winit and is valid while
    // `window` is.
    unsafe {
        let app: Retained<AnyObject> = msg_send_id![class!(NSApplication), sharedApplication];
        // A quit from the Dock comes while another app is in front.
        let _: () = msg_send![&app, activateIgnoringOtherApps: true];

        let alert: Retained<AnyObject> = msg_send_id![class!(NSAlert), new];
        let _: () = msg_send![&alert, setMessageText: &*ns_string(prompt.title)];
        let _: () = msg_send![&alert, setInformativeText: &*ns_string(&prompt.text)];
        // The first button is the default (Return); Escape is Cancel.
        let go: Retained<AnyObject> =
            msg_send_id![&alert, addButtonWithTitle: &*ns_string(prompt.button)];
        let cancel: Retained<AnyObject> =
            msg_send_id![&alert, addButtonWithTitle: &*ns_string("Cancel")];
        let (go_key, cancel_key) = keys(safe);
        let _: () = msg_send![&go, setKeyEquivalent: &*ns_string(go_key)];
        let _: () = msg_send![&cancel, setKeyEquivalent: &*ns_string(cancel_key)];

        let parent = window.and_then(|w| {
            let RawWindowHandle::AppKit(handle) = w.window_handle().ok()?.as_raw() else {
                return None;
            };
            let view = Retained::<NSView>::retain(handle.ns_view.as_ptr().cast())?;
            let ns_window = view.window()?;
            (ns_window.isVisible() && !ns_window.isMiniaturized()).then_some(ns_window)
        });

        let response: isize = match parent {
            Some(parent) => {
                // A sheet on the window, run as an application-modal one so
                // the answer comes back here: the completion handler ends
                // the modal loop with the button pressed.
                let sheet: Retained<AnyObject> = msg_send_id![&alert, window];
                let done = RcBlock::new(move |code: isize| {
                    let app: Retained<AnyObject> =
                        msg_send_id![class!(NSApplication), sharedApplication];
                    let _: () = msg_send![&app, stopModalWithCode: code];
                });
                let _: () = msg_send![
                    &alert,
                    beginSheetModalForWindow: &*parent,
                    completionHandler: &*done
                ];
                let code: isize = msg_send![&app, runModalForWindow: &*sheet];
                let _: () = msg_send![&sheet, orderOut: Option::<&AnyObject>::None];
                code
            }
            None => msg_send![&alert, runModal],
        };
        response == FIRST_BUTTON
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<Option<String>> {
        list.iter().map(|n| Some(n.to_string())).collect()
    }

    #[test]
    fn closing_anyway_over_an_editor_still_asking() {
        let p = still_asking(Scope::App);
        assert_eq!((p.title, p.text.as_str(), p.button), ("An editor is still asking.", "Quit anyway? What it has not saved is lost.", "Quit"));
        let p = still_asking(Scope::Tab);
        assert_eq!((p.text.as_str(), p.button), ("Close anyway? What it has not saved is lost.", "Close"));
    }

    #[test]
    fn a_run_with_nothing_going_on_is_stopped_without_asking() {
        assert_eq!(stop_run("shop", 0), None);
        let one = stop_run("shop", 1).unwrap();
        assert!(one.text.starts_with("1 task of “shop” has not ended."), "{}", one.text);
        let more = stop_run("shop", 3).unwrap();
        assert!(more.text.starts_with("3 tasks of “shop” have not ended."), "{}", more.text);
        assert_eq!((more.title, more.button), ("Stop this run?", "Stop"));
    }

    #[test]
    fn the_trash_question_names_the_file() {
        let p = trash("main.rs");
        assert_eq!(p.text, "Move “main.rs” to the Trash? It can be put back from there.");
        assert_eq!(p.button, "Move to Trash");
    }

    #[test]
    fn escape_cancels_and_return_does_not_trash() {
        // A safe question: the go button has no key, Cancel is Esc.
        assert_eq!(keys(true), ("", "\u{1b}"));
        assert_eq!(keys(false), ("\r", "\u{1b}"));
    }

    #[test]
    fn nothing_running_does_not_ask() {
        for scope in [Scope::App, Scope::Window, Scope::Tab, Scope::Pane] {
            assert_eq!(prompt(scope, &[]), None);
        }
    }

    #[test]
    fn one_program_is_named_with_where_it_runs() {
        let p = prompt(Scope::Pane, &names(&["claude"])).unwrap();
        assert_eq!(p.title, "Close this pane?");
        assert_eq!(p.text, "claude is running in this pane.");
        assert_eq!(p.button, "Close");

        let p = prompt(Scope::App, &names(&["claude"])).unwrap();
        assert_eq!(p.title, "Quit NyX?");
        assert_eq!(p.text, "claude is running in a pane.");
        assert_eq!(p.button, "Quit");

        let p = prompt(Scope::Window, &names(&["vim"])).unwrap();
        assert_eq!(p.title, "Close this window?");
        assert_eq!(p.text, "vim is running in this window.");

        let p = prompt(Scope::Tab, &names(&["htop"])).unwrap();
        assert_eq!(p.title, "Close this tab?");
        assert_eq!(p.text, "htop is running in this tab.");
    }

    #[test]
    fn an_unknown_program_is_still_asked_about() {
        let p = prompt(Scope::Pane, &[None]).unwrap();
        assert_eq!(p.text, "A program is running in this pane.");
        let p = prompt(Scope::Pane, &[Some(String::new())]).unwrap();
        assert_eq!(p.text, "A program is running in this pane.");
    }

    #[test]
    fn several_programs_are_counted_and_listed() {
        let p = prompt(Scope::App, &names(&["claude", "vim", "cargo"])).unwrap();
        assert_eq!(p.text, "3 panes are running programs: claude, vim, cargo.");

        let mut running = names(&["claude", "claude"]);
        running.push(None);
        let p = prompt(Scope::Window, &running).unwrap();
        assert_eq!(p.text, "3 panes are running programs: claude, claude, a program.");
    }

    #[test]
    fn a_long_list_is_cut_short() {
        let p = prompt(Scope::App, &names(&["a", "b", "c", "d", "e", "f"])).unwrap();
        assert_eq!(p.text, "6 panes are running programs: a, b, c, d and 2 more.");
        let p = prompt(Scope::App, &names(&["a", "b", "c", "d"])).unwrap();
        assert_eq!(p.text, "4 panes are running programs: a, b, c, d.");
    }
}
