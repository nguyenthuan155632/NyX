//! What an agent points at in the page: the calls that show it and take it
//! away, and what the script tells of it.

use nyx_sight::coords::Rect;

use super::*;

/// Shows `text` as the agent's beside the first of these elements, with an
/// outline around each, or beside `area`: left, top, width and height of a part
/// of the page as it shows. It takes the place of what was pointed at before,
/// and what the script tells of it comes with `n` (see `parse_points`).
pub fn point(n: u64, ids: &[u32], area: Option<[f64; 4]>, text: &str) -> String {
    call("point", &[quote(&n), quote(ids), quote(&area), quote(text)])
}

/// Takes it away.
pub fn unpoint() -> String {
    call("unpoint", &[])
}

/// Has it out of sight for the picture that comes after `script`, whose answer
/// is the only one. It shows again after `unveil`, or by itself some seconds
/// later.
pub fn veiled(script: &str) -> String {
    format!("{}; {script}", call("veil", &["true".into()]))
}

pub fn unveil() -> String {
    call("veil", &["false".into()])
}

/// It is there: the names of its elements, and what it takes of the view.
#[derive(Clone, Debug, PartialEq)]
pub struct Pointed {
    pub names: Vec<String>,
    pub areas: Vec<Rect<f64>>,
}

pub fn parse_pointed(json: &str) -> Result<Found<Pointed>, String> {
    #[derive(Deserialize)]
    struct Answer {
        names: Vec<String>,
        areas: Vec<[f64; 4]>,
    }
    Ok(match parse::<Answer>(json)? {
        Found::Yes(Answer { names, areas }) => Found::Yes(Pointed { names, areas: areas.into_iter().map(|[x, y, w, h]| Rect::new(x, y, w, h)).collect() }),
        Found::Stale => Found::Stale,
    })
}

/// What became of it by itself.
#[derive(Clone, Debug, PartialEq)]
pub enum Points {
    /// It moved, and takes this of the view now.
    At(Vec<Rect<f64>>),
    /// The person clicked in it, which ended it.
    Clicked,
    /// The element left the page, or became another thing.
    Gone,
}

/// The message that tells that, with the `n` of what it is about.
pub fn parse_points(message: &str) -> Option<(u64, Points)> {
    let mut words = message.strip_prefix("point ")?.split(' ');
    let n = words.next()?.parse().ok()?;
    let what = match words.next()? {
        "clicked" => Points::Clicked,
        "gone" => Points::Gone,
        "at" => {
            let area = |word: &str| {
                let sides: Vec<f64> = word.split(',').map(|n| n.parse::<i32>().ok().map(f64::from)).collect::<Option<_>>()?;
                let [x, y, w, h] = sides[..] else { return None };
                Some(Rect::new(x, y, w, h))
            };
            Points::At(words.by_ref().filter(|w| !w.is_empty()).map(area).collect::<Option<_>>()?)
        }
        _ => return None,
    };
    words.next().is_none().then_some((n, what))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_pointed_at_has_its_calls() {
        for name in ["point", "unpoint", "veil"] {
            assert!(SOURCE.contains(&format!("{name}: answer(")), "{name}");
        }
        assert!(point(7, &[4, 5], None, "a \"b\" </script>").contains("__nyx.point(7, [4,5], null, \"a \\\"b\\\" \\u003c/script>\")"));
        assert!(point(7, &[], Some([10.0, 20.5, 30.0, 40.0]), "").contains("__nyx.point(7, [], [10.0,20.5,30.0,40.0], \"\")"));
        assert!(veiled(&look(None)).ends_with(&look(None)));
        let answer = parse_pointed(r#"{"names":["Email"],"areas":[[1,2,3,4]]}"#);
        assert_eq!(answer, Ok(Found::Yes(Pointed { names: vec!["Email".into()], areas: vec![Rect::new(1.0, 2.0, 3.0, 4.0)] })));
        assert_eq!(parse_pointed(r#"{"stale":true}"#), Ok(Found::Stale));
        assert!(parse_pointed(r#"{"error":"e5 is hidden now"}"#).is_err());
    }

    #[test]
    fn word_of_it_is_told_from_the_end_of_a_wait() {
        let at = |areas: &[[f64; 4]]| Some((7, Points::At(areas.iter().map(|&[x, y, w, h]| Rect::new(x, y, w, h)).collect())));
        assert_eq!(parse_points("point 7 at 1,2,3,4 -5,6,7,8"), at(&[[1.0, 2.0, 3.0, 4.0], [-5.0, 6.0, 7.0, 8.0]]));
        // Out of sight, as in a list that is closed.
        assert_eq!(parse_points("point 7 at "), at(&[]));
        assert_eq!(parse_points("point 7 clicked"), Some((7, Points::Clicked)));
        assert_eq!(parse_points("point 7 gone"), Some((7, Points::Gone)));
        for bad in ["", "7", "7 idle", "point", "point 7", "point x gone", "point 7 at 1,2,3", "point 7 at 1,2,3,x", "point 7 gone 8", "point 7 clicked "] {
            assert_eq!(parse_points(bad), None, "{bad:?}");
        }
        for message in ["point 7 at 1,2,3,4", "point 7 clicked", "point 7 gone"] {
            assert_eq!(parse_told(message), None);
        }
    }
}
