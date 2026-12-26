//! What names a run or a session to the outside. A handle is a name that can
//! be told and a secret after it: `run_7-…`, `s_login-…`. Whoever has it may
//! use what it names, so it is given once, to who made it, and printed nowhere
//! else.

use std::fmt;

/// Bytes of the secret: 96 random bits.
const BYTES: usize = 12;
/// Longest name of a run or a task.
pub const MAX_NAME: usize = 32;

/// The secret part of a handle.
#[derive(Clone)]
pub struct Token([u8; BYTES]);

impl Token {
    /// A new one, from the system's own random numbers.
    pub fn fresh() -> Result<Token, String> {
        let mut bytes = [0u8; BYTES];
        // SAFETY: writes `BYTES` bytes to `bytes`, which has as many.
        if unsafe { libc::getentropy(bytes.as_mut_ptr().cast(), BYTES) } != 0 {
            return Err(format!("no random numbers for a handle: {}", std::io::Error::last_os_error()));
        }
        Ok(Token(bytes))
    }

    /// As `hex` writes it; nothing else is one.
    fn parse(text: &str) -> Option<Token> {
        let digit = |b: u8| match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            _ => None,
        };
        let (pairs, []) = text.as_bytes().as_chunks::<2>() else { return None };
        if pairs.len() != BYTES {
            return None;
        }
        let mut bytes = [0u8; BYTES];
        for (byte, [high, low]) in bytes.iter_mut().zip(pairs) {
            *byte = digit(*high)? << 4 | digit(*low)?;
        }
        Some(Token(bytes))
    }

    fn hex(&self) -> String {
        self.0.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Whether `other` is the same. It takes as long for one that differs in
    /// the first bit as for one that differs in the last, so the time tells
    /// nobody how near they were.
    pub fn is(&self, other: &Token) -> bool {
        let differs = self.0.iter().zip(&other.0).fold(0u8, |all, (a, b)| std::hint::black_box(all | (a ^ b)));
        std::hint::black_box(differs) == 0
    }
}

/// Never the secret itself: a log may have it.
impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("Token(…)")
    }
}

/// `run_7-…`, taken apart.
#[derive(Clone, Debug)]
pub struct RunHandle {
    pub number: u64,
    pub token: Token,
}

/// `s_login-…`, taken apart.
#[derive(Clone, Debug)]
pub struct SessionHandle {
    pub name: String,
    pub token: Token,
}

impl RunHandle {
    pub fn parse(text: &str) -> Option<RunHandle> {
        let (number, token) = text.strip_prefix("run_")?.rsplit_once('-')?;
        // One way to write each: no sign and no zero in front.
        let number = Some(number).filter(|n| !n.starts_with('0') && n.bytes().all(|b| b.is_ascii_digit()))?.parse().ok()?;
        Some(RunHandle { number, token: Token::parse(token)? })
    }

    /// The handle itself, for who made the run.
    pub fn told(&self) -> String {
        format!("{}-{}", run_name(self.number), self.token.hex())
    }
}

impl SessionHandle {
    pub fn parse(text: &str) -> Option<SessionHandle> {
        // A name can have a `-` of its own.
        let (name, token) = text.strip_prefix("s_")?.rsplit_once('-')?;
        valid_name(name).then_some(())?;
        Some(SessionHandle { name: name.to_string(), token: Token::parse(token)? })
    }

    /// The handle itself, for who made the session.
    pub fn told(&self) -> String {
        format!("{}-{}", session_name(&self.name), self.token.hex())
    }
}

/// What a run is known by for good, also in a file and in another NyX, where
/// there is a `run_1` too. It has nothing of the handle, and gives no right.
pub fn known_as(number: u64) -> Result<String, String> {
    Ok(format!("{}.{}", run_name(number), &Token::fresh()?.hex()[..12]))
}

/// How a run is called where its handle is not to be seen.
pub fn run_name(number: u64) -> String {
    format!("run_{number}")
}

/// The same of the session of task `name`.
pub fn session_name(name: &str) -> String {
    format!("s_{name}")
}

/// Whether a run or a task may be called `name`: short, and nothing in it that
/// a shell, a line of text or a tab's title would take for something else.
pub fn valid_name(name: &str) -> bool {
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    name.len() <= MAX_NAME && name.bytes().next().is_some_and(plain) && name.bytes().all(|b| plain(b) || b == b'-' || b == b'_')
}

/// `text` with the secret of each handle in it replaced by `mark`: what it names
/// can still be read, and used by nobody. A handle is one also with other letters
/// right before or after it.
pub fn hide(text: &str, mark: &str) -> String {
    hide_those(text, mark, |_| true)
}

/// Whether `name`, such as the one of a build, has a handle in it. One does not
/// begin in the middle of a word there: `docs_site-` and a commit is none. A sign as
/// an address has it, such as `%3D`, is no letter of a word.
pub fn is_in(name: &str) -> bool {
    let sign = |before: &str| matches!(before.as_bytes(), [.., b'%', a, b] if a.is_ascii_hexdigit() && b.is_ascii_hexdigit());
    hide_those(name, "", |before| sign(before) || !before.ends_with(|c: char| c.is_ascii_alphanumeric())) != name
}

/// See `hide`. `begins`: whether a handle can begin after that.
fn hide_those(text: &str, mark: &str, begins: impl Fn(&str) -> bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut told = 0;
    for (at, _) in text.match_indices('-') {
        let end = at + 1 + 2 * BYTES;
        if text.get(at + 1..end).is_some_and(|secret| Token::parse(secret).is_some()) && ends_with_a_name(&text[..at], &begins) {
            out.extend([&text[told..=at], mark]);
            told = end;
        }
    }
    out + &text[told..]
}

/// Whether the end of `text` is what a handle has before its secret.
fn ends_with_a_name(text: &str, begins: impl Fn(&str) -> bool) -> bool {
    let number = text.trim_end_matches(|c: char| c.is_ascii_digit());
    let run = number.len() < text.len() && number.strip_suffix("run_").is_some_and(&begins);
    let mut starts = text.rmatch_indices("s_").map(|(at, start)| (at, at + start.len())).take_while(|(_, name)| text.len() - name <= MAX_NAME);
    run || starts.any(|(at, name)| begins(&text[..at]) && valid_name(&text[name..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_can_name_a_handle_and_not_give_it_away() {
        let session = SessionHandle { name: "log-in".into(), token: token(7) }.told();
        let run = RunHandle { number: 3, token: token(8) }.told();
        assert_eq!(hide(&format!("ran nyx web --session {session} read, in ({run})."), "•••"), "ran nyx web --session s_log-in-••• read, in (run_3-•••).");
        for plain in ["", "é", "nothing-here", "s_login", "run_7", "a5a5a5a5a5a5a5a5a5a5a507", "日本 s_ -", "run_-a5a5a5a5a5a5a5a5a5a5a507", "x-a5a5a5a5a5a5a5a5a5a5a507", "s_a-a5a5a5a5a5a5a5a5a5a5a5é"] {
            assert_eq!(hide(plain, "•••"), plain);
        }
    }

    /// As a stripped colour or a missing space leaves them.
    #[test]
    fn a_handle_is_found_with_other_letters_at_its_ends() {
        let session = SessionHandle { name: "log-in".into(), token: token(7) }.told();
        let run = RunHandle { number: 12, token: token(8) }.told();
        for (before, after) in [("[0m", ""), ("as_", ""), ("", "done"), ("", "00ff"), ("日本", "é"), ("x-", "-x"), ("s_", "_1"), ("nyx", "[0m")] {
            assert_eq!(hide(&format!("{before}{session}{after}"), "•••"), format!("{before}s_log-in-•••{after}"));
            assert_eq!(hide(&format!("{before}{run}{after}"), "•••"), format!("{before}run_12-•••{after}"));
        }
        assert_eq!(hide(&format!("{session}{run}{session}"), "•••"), "s_log-in-•••run_12-•••s_log-in-•••");
        // The name of a task can look like a secret itself.
        let odd = SessionHandle { name: "a-a5a5a5a5a5a5a5a5a5a5a507".into(), token: token(9) }.told();
        assert!(!hide(&odd, "•••").contains("a509"), "{}", hide(&odd, "•••"));
    }

    #[test]
    fn a_name_has_a_handle_only_where_a_word_begins() {
        let commit = "a5a5a5a5a5a5a5a5a5a5a507a5a5a5a5a5a5a5a5";
        for name in [format!("docs_site-{commit}"), format!("prerun_7-{commit}"), format!("3ds_site-{commit}"), format!("50%docs_site-{commit}"), format!("shop-{commit}"), "s_login".into()] {
            assert!(!is_in(&name), "{name}");
        }
        for name in [format!("s_site-{commit}"), format!("run_7-{commit}"), format!("of s_site-{commit}"), format!("docs-s_site-{commit}"), format!("docs_s_site-{commit}"), format!("日本run_7-{commit}")] {
            assert!(is_in(&name), "{name}");
        }
        // As an address has the sign before it.
        for name in [format!("shop%3Ds_login-{commit}"), format!("shop%3ds_login-{commit}"), format!("x%20run_7-{commit}")] {
            assert!(is_in(&name), "{name}");
        }
    }

    fn token(last: u8) -> Token {
        let mut bytes = [0xa5; BYTES];
        bytes[BYTES - 1] = last;
        Token(bytes)
    }

    #[test]
    fn a_handle_is_read_back_as_it_was_told() {
        let run = RunHandle { number: 7, token: token(0x0f) };
        assert_eq!(run.told(), "run_7-a5a5a5a5a5a5a5a5a5a5a50f");
        let back = RunHandle::parse(&run.told()).unwrap();
        assert!(back.number == 7 && back.token.is(&run.token));
        for name in ["login", "a", "log-in", "a-1_b", &"x".repeat(MAX_NAME)] {
            let session = SessionHandle { name: name.into(), token: token(1) };
            let back = SessionHandle::parse(&session.told()).unwrap();
            assert!(back.name == name && back.token.is(&session.token), "{name}");
            assert!(session.told().len() <= crate::instance::MAX_SESSION, "it fits in a request");
        }
    }

    #[test]
    fn only_a_whole_handle_is_one() {
        let hex = token(1).hex();
        for bad in ["", "run_7", "run_7-", "7", "run_-", &format!("run_-{hex}"), &format!("run_07-{hex}"), &format!("run_+7-{hex}"), &format!("s_7-{hex}")] {
            assert!(RunHandle::parse(bad).is_none(), "{bad}");
        }
        let short = &hex[1..];
        let upper = hex.to_uppercase();
        for bad in [
            "",
            "s_login",
            "login",
            &format!("s_login-{short}"),
            &format!("s_login-{hex}0"),
            &format!("s_login-{upper}"),
            &format!("s_login {hex}"),
            &format!("s_-{hex}"),
            &format!("s_Login-{hex}"),
            &format!("run_7-{hex}"),
            &format!("s_login-{hex}\n"),
            &format!("s_login-{}é", &hex[2..]),
        ] {
            assert!(SessionHandle::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn a_secret_differs_from_every_other_and_is_in_no_log() {
        assert!(token(1).is(&token(1)));
        assert!(!token(1).is(&token(0)) && !token(1).is(&token(0x81)));
        let (a, b) = (Token::fresh().unwrap(), Token::fresh().unwrap());
        assert!(!a.is(&b));
        let logged = format!("{:?}", SessionHandle { name: "login".into(), token: a.clone() });
        assert!(logged.contains("login") && !logged.contains(&a.hex()), "{logged}");
    }

    #[test]
    fn a_name_is_short_and_plain() {
        for good in ["login", "checkout-suite", "a", "7", "a_b-c9", &"x".repeat(MAX_NAME)] {
            assert!(valid_name(good), "{good}");
        }
        for bad in ["", "-a", "_a", "Login", "a b", "a.b", "a/b", "é", "a\n", &"x".repeat(MAX_NAME + 1)] {
            assert!(!valid_name(bad), "{bad}");
        }
    }
}
