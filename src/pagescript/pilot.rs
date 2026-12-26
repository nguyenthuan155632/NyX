//! What Pilot asks of a page, and what the script tells of it by itself (see
//! `assets/pilot.js`). All of it only looks: the page is not changed, and
//! gets no event.

use super::*;

/// A part of the view the page shows in, from 0 to 1 from its top left: left,
/// top, width and height.
pub type Part = [f32; 4];

/// Most rows of one element or selection that are taken.
const ROWS: usize = 60;

/// Where the pointer is now, of the view; `None` when it is not over the page.
/// The answer is a `Seen`, and so is what the script tells when that changes.
pub fn over(at: Option<(f32, f32)>) -> String {
    match at {
        Some((x, y)) => call("pilotOver", &[quote(&x), quote(&y)]),
        None => call("pilotOver", &[]),
    }
}

/// Pins what is there. `bare`: only where it is may be told, and not what.
pub fn pick((x, y): (f32, f32), bare: bool) -> String {
    call("pilotPick", &[quote(&x), quote(&y), quote(&bare)])
}

/// Lets go of what is pinned but for `kept`. Those after `upto` stay too: they
/// were pinned since.
pub fn keep(kept: &[u64], upto: u64) -> String {
    call("pilotKeep", &[quote(kept), quote(&upto)])
}

/// Nobody sees the page: nothing in it is followed until `over` asks again.
/// What is pinned stays.
pub fn rest() -> String {
    call("pilotRest", &[])
}

/// What is under the pointer, and where what is pinned is.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Seen {
    /// The document, which gets another name each time it is loaded or come
    /// back to.
    pub doc: String,
    /// The later one of two is the one with more.
    pub seq: u64,
    pub over: Option<Over>,
    /// The number of each and its rows: none while it is out of sight. One
    /// that has left the page is in here no more.
    pub pins: Vec<(u64, Vec<Part>)>,
}

/// What a click would pick.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Over {
    pub rows: Vec<Part>,
    /// It is pinned already.
    pub pin: Option<u64>,
}

/// Why nothing can be said of what is somewhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Barrier {
    /// It is a page of another site.
    Frame,
    Canvas,
    Pdf,
    /// The page is a picture, a film or a sound.
    Picture,
    Plugin,
    /// Its parts are closed to scripts.
    Closed,
}

/// Why its text is not told.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kept {
    Password,
    Hidden,
}

/// What was pinned. Of a private page only `pin` is told.
#[derive(Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Took {
    pub pin: u64,
    /// It is a selection and no element: it has no role and no styles.
    pub chosen: bool,
    pub role: String,
    pub name: String,
    pub text: String,
    pub cut: bool,
    pub kept: Option<Kept>,
    /// As the browser writes it: `null` for a page without one.
    pub origin: String,
    pub scheme: String,
    pub styles: Vec<(String, String)>,
}

/// How much it is and no more: what was picked is in no log.
impl std::fmt::Debug for Took {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Took(pin {}, {} bytes)", self.pin, self.text.len())
    }
}

/// The answer to `pick`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Pick {
    pub now: Seen,
    pub took: Option<Took>,
    pub cannot: Option<Barrier>,
    /// There is text on the page that is selected.
    #[serde(default)]
    pub chosen: bool,
}

impl Seen {
    /// Without what no view has room for.
    fn bounded(mut self) -> Seen {
        let within = |rows: &mut Vec<Part>| {
            rows.retain(|row| row.iter().all(|n| n.is_finite() && n.abs() <= 1.5));
            rows.truncate(ROWS);
        };
        self.pins.iter_mut().for_each(|(_, rows)| within(rows));
        if let Some(over) = &mut self.over {
            within(&mut over.rows);
        }
        self
    }
}

pub fn parse_seen(json: &str) -> Result<Seen, String> {
    present(parse::<Seen>(json)?).map(Seen::bounded)
}

pub fn parse_pick(json: &str) -> Result<Pick, String> {
    let pick = present(parse::<Pick>(json)?)?;
    Ok(Pick { now: pick.now.bounded(), ..pick })
}

/// The message that tells of a change.
pub fn parse_message(message: &str) -> Option<Seen> {
    parse_seen(message.strip_prefix("pilot ")?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pilot_has_its_calls_in_the_script() {
        for name in ["pilotOver", "pilotPick", "pilotKeep", "pilotRest"] {
            assert!(SOURCE.contains(&format!("{name}: answer(")), "{name}");
        }
        assert!(over(Some((0.5, 0.25))).contains("__nyx.pilotOver(0.5, 0.25)"));
        assert!(over(None).contains("__nyx.pilotOver()"));
        assert!(pick((0.5, 0.25), true).contains("__nyx.pilotPick(0.5, 0.25, true)"));
        assert!(keep(&[1, 3], 4).contains("__nyx.pilotKeep([1,3], 4)"));
        assert!(rest().contains("__nyx.pilotRest()"));
    }

    #[test]
    fn pilot_reads_what_the_script_tells() {
        let seen = parse_message(r#"pilot {"doc":"d","seq":4,"over":{"rows":[[0.1,0.2,0.3,0.4]],"pin":null},"pins":[[1,[]],[2,[[0,0,1,1]]]]}"#).unwrap();
        assert_eq!(seen.over, Some(Over { rows: vec![[0.1, 0.2, 0.3, 0.4]], pin: None }));
        assert_eq!(seen.pins, [(1, vec![]), (2, vec![[0.0, 0.0, 1.0, 1.0]])]);
        let pick = parse_pick(r#"{"now":{"doc":"d","seq":5,"over":null,"pins":[]},"cannot":"frame","chosen":true}"#).unwrap();
        assert_eq!((pick.cannot, pick.chosen, pick.took), (Some(Barrier::Frame), true, None));
        // The page is not one it runs in, or it is another message.
        assert!(parse_pick(r#"{"error":"the page is not ready"}"#).is_err());
        for other in ["7", "point 7 gone", "pilot", "pilot {}", r#"pilot {"doc":"d"}"#] {
            assert_eq!(parse_message(other), None, "{other:?}");
        }
        let message = r#"pilot {"doc":"d","seq":4,"over":null,"pins":[]}"#;
        assert!(parse_message(message).is_some() && parse_told(message).is_none() && parse_points(message).is_none());
    }

    #[test]
    fn a_log_of_what_a_page_told_has_no_word_of_it() {
        let took = r#""took":{"pin":3,"role":"button","name":"Pay Anna","text":"Pay Anna 40","origin":"https://bank.example","scheme":"https:","styles":[["color","red"]]}"#;
        let pick = parse_pick(&format!(r#"{{"now":{{"doc":"d","seq":5,"over":null,"pins":[]}},{took}}}"#)).unwrap();
        assert_eq!(pick.took.as_ref().unwrap().text, "Pay Anna 40");
        let log = format!("{pick:?}");
        assert!(log.contains("Took(pin 3, 11 bytes)"), "{log}");
        for word in ["Pay", "Anna", "button", "bank", "red"] {
            assert!(!log.contains(word), "{word}: {log}");
        }
    }

    #[test]
    fn pilot_takes_no_place_outside_of_the_view() {
        let rows = vec!["[0,0,0.5,0.5]"; 80].join(",");
        let seen = parse_seen(&format!(r#"{{"doc":"d","seq":1,"over":{{"rows":[[0,0,99,1]],"pin":2}},"pins":[[2,[{rows}]]]}}"#)).unwrap();
        assert_eq!((seen.over.unwrap().rows.len(), seen.pins[0].1.len()), (0, ROWS));
    }
}
