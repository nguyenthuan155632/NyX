//! The keys of this Mac's keyboard, by the number that macOS has for each.

use nyx_remote::{LookKey, LookMods};

/// A key, and what macOS says of it beside what is held down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stroke {
    pub code: u16,
    pub flags: u64,
}

/// That a key is an arrow, or one of those that a small keyboard has under Fn. macOS
/// takes ⌃← for its own only with it.
const FN: u64 = 0x80_0000;
const PAD: u64 = 0x20_0000;

const fn key(code: u16, flags: u64) -> Stroke {
    Stroke { code, flags }
}

/// A modifier, and what holds it in a [`LookMods`].
type Modifier = (Stroke, fn(&mut LookMods, bool));

/// Those of `mods`, in the order in which a hand puts them down.
pub fn modifiers(mods: LookMods) -> Vec<Modifier> {
    let all: [(bool, Modifier); 4] = [
        (mods.ctrl, (key(59, 0), |held, down| held.ctrl = down)),
        (mods.opt, (key(58, 0), |held, down| held.opt = down)),
        (mods.shift, (key(56, 0), |held, down| held.shift = down)),
        (mods.cmd, (key(55, 0), |held, down| held.cmd = down)),
    ];
    all.into_iter().filter_map(|(down, key)| down.then_some(key)).collect()
}

/// F1 to F12.
const FUNCTIONS: [u16; 12] = [122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111];

/// The key with a name; `None` for a character.
fn named(which: LookKey) -> Option<Result<Stroke, String>> {
    Some(Ok(match which {
        LookKey::Enter => key(36, 0),
        LookKey::Tab => key(48, 0),
        LookKey::Esc => key(53, 0),
        LookKey::Backspace => key(51, 0),
        LookKey::Delete => key(117, FN),
        LookKey::Up => key(126, FN | PAD),
        LookKey::Down => key(125, FN | PAD),
        LookKey::Left => key(123, FN | PAD),
        LookKey::Right => key(124, FN | PAD),
        LookKey::Home => key(115, FN),
        LookKey::End => key(119, FN),
        LookKey::PageUp => key(116, FN),
        LookKey::PageDown => key(121, FN),
        LookKey::Function(number) => match FUNCTIONS.get(usize::from(number).wrapping_sub(1)) {
            Some(code) => key(*code, FN),
            None => return Some(Err(missing(which))),
        },
        LookKey::Insert => return Some(Err(missing(which))),
        LookKey::Character(' ') => key(49, 0),
        LookKey::Character(_) => return None,
    }))
}

fn missing(which: LookKey) -> String {
    format!("The keyboard of this Mac has no key for “{which}”")
}

/// Which key gives which character on the keyboard of now: the code, and whether it
/// takes ⇧. On a French one ⌘A is another key than on an American one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Keyboard(pub Vec<(char, u16, bool)>);

impl Keyboard {
    /// The key to press for `which` with `mods`, and what is held down with it: a
    /// character may take ⇧ itself. `None` for a character that is typed as text.
    pub fn stroke(&self, which: LookKey, mods: LookMods) -> Result<Option<(Stroke, LookMods)>, String> {
        let LookKey::Character(c) = which else {
            return named(which).transpose().map(|key| key.map(|key| (key, mods)));
        };
        if let Some(space) = named(which) {
            return space.map(|key| Some((key, mods)));
        }
        if !(mods.cmd || mods.ctrl || mods.opt) {
            return Ok(None);
        }
        let find = |c: char| self.0.iter().filter(|(gives, ..)| *gives == c).min_by_key(|(.., shift)| *shift);
        // ⇧ with a small letter is the large one, which has the same key.
        let (_, code, shift) = find(c).ok_or_else(|| missing(which))?;
        Ok(Some((key(*code, 0), LookMods { shift: mods.shift || *shift, ..mods })))
    }

    /// The one that macOS uses for shortcuts now, also while an input method for
    /// another script is on. On the main thread: macOS ends a program that asks
    /// elsewhere.
    pub fn now() -> Self {
        system::read().unwrap_or_default()
    }
}

mod system {
    use std::ffi::c_void;

    use super::Keyboard;

    #[link(name = "Carbon", kind = "framework")]
    unsafe extern "C" {
        static kTISPropertyUnicodeKeyLayoutData: *const c_void;
        fn TISCopyCurrentASCIICapableKeyboardLayoutInputSource() -> *const c_void;
        fn TISGetInputSourceProperty(source: *const c_void, key: *const c_void) -> *const c_void;
        fn LMGetKbdType() -> u8;
        fn UCKeyTranslate(layout: *const u8, code: u16, action: u16, modifiers: u32, keyboard: u32, options: u32, dead: *mut u32, room: usize, len: *mut usize, out: *mut u16) -> i32;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFDataGetBytePtr(data: *const c_void) -> *const u8;
        fn CFRelease(object: *const c_void);
    }

    /// As it is typed, and with ⇧, as `UCKeyTranslate` takes it.
    const HELD: [(bool, u32); 2] = [(false, 0), (true, 2)];
    /// Those that a letter, a digit or a sign can be on.
    const CODES: std::ops::RangeInclusive<u16> = 0..=50;

    pub(super) fn read() -> Option<Keyboard> {
        let mut keys = Vec::new();
        // SAFETY: documented calls. The source is ours to release, and its data lives
        // as long as it does; what is written of a key fits the room that is said.
        unsafe {
            let source = TISCopyCurrentASCIICapableKeyboardLayoutInputSource();
            if source.is_null() {
                return None;
            }
            let data = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData);
            if !data.is_null() {
                let (layout, keyboard) = (CFDataGetBytePtr(data), LMGetKbdType().into());
                for (shift, held) in HELD {
                    for code in CODES {
                        let (mut dead, mut len, mut out) = (0, 0, [0u16; 4]);
                        // Down, and no key that waits for the next one.
                        let failed = UCKeyTranslate(layout, code, 0, held, keyboard, 1, &mut dead, out.len(), &mut len, out.as_mut_ptr());
                        let text = String::from_utf16_lossy(&out[..len.min(out.len())]);
                        if let (0, Some(c)) = (failed, text.chars().next().filter(|c| !c.is_control())) {
                            keys.push((c, code, shift));
                        }
                    }
                }
            }
            CFRelease(source);
        }
        (!keys.is_empty()).then_some(Keyboard(keys))
    }
}
