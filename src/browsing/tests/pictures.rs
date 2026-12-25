use super::*;
use crate::webview::browser::Taken;

/// A page of one colour, one dot to a pixel.
fn blank(width: u32, height: u32) -> nyx_sight::Image {
    nyx_sight::Image { width, height, rgb: vec![250; (width * height * 3) as usize] }
}

fn image(png: &[u8]) -> nyx_sight::Image {
    let mut image = nyx_sight::Image::default();
    image.decode(png).unwrap();
    image
}

/// It as Chrome gives it.
fn taken(picture: &nyx_sight::Image) -> Option<Taken> {
    Some(Taken::Png(Arc::new(picture.to_png().unwrap())))
}

impl Pane {
    /// The web view answers with `picture`: what is to be made of it.
    fn pictured(&mut self, picture: &nyx_sight::Image) -> (u64, Work) {
        let Some(Effect::Shot { tag }) = self.out.iter().find(|e| matches!(e, Effect::Shot { .. })) else { panic!("{:?}", self.out) };
        self.out = self.page.shot(*tag, taken(picture), self.now);
        let work = self.out.iter().find_map(|e| if let Effect::Make { tag, work } = e { Some((*tag, (**work).clone())) } else { None });
        work.expect("some work")
    }

    /// Does it: the files that are written.
    fn make(&mut self, tag: u64, work: Work) -> Vec<(PathBuf, Vec<u8>)> {
        let mut files = Vec::new();
        let write = |file: &Path, png: &[u8]| {
            files.push((file.to_path_buf(), png.to_vec()));
            true
        };
        self.out = self.page.made(tag, work.run(), write, self.now);
        files
    }

    /// A picture asked for with `words`, of a page that stands as `look`
    /// says and shows `picture`: the reply, and the files.
    fn shot(&mut self, ticket: u64, words: &[&str], look: serde_json::Value, picture: &nyx_sight::Image) -> (String, Vec<(PathBuf, nyx_sight::Image)>) {
        self.shots(ticket, words, |_| look.clone(), |_| picture.clone())
    }

    /// The same of a page that shows picture `n` of `pictures` the time it
    /// is looked at after `n` others, and then stands as `look` says.
    fn shots(&mut self, ticket: u64, words: &[&str], look: impl Fn(u32) -> serde_json::Value, pictures: impl Fn(u32) -> nyx_sight::Image) -> (String, Vec<(PathBuf, nyx_sight::Image)>) {
        let words: Vec<String> = words.iter().map(|w| w.to_string()).collect();
        self.run(ticket, parse_command(&words).unwrap());
        self.answer_eval(look(0));
        let mut n = 0;
        let files = loop {
            let (tag, work) = self.pictured(&pictures(n));
            let files = self.make(tag, work);
            if self.page.job.is_none() {
                break files;
            }
            n += 1;
            self.pass(200);
            self.answer_eval(look(n));
        };
        (self.said(ticket), files.into_iter().map(|(file, png)| (file, image(&png))).collect())
    }
}

/// The point of the page a reply gives for one of the picture in `line`.
fn clicked_at(line: &str, (x, y): (f64, f64)) -> (f64, f64) {
    let (_, rest) = line.split_once("of the picture is ").expect(line);
    let (way, _) = rest.split_once(" for click --at").expect(line);
    let (along, down) = way.split_once(',').unwrap();
    let axis = |way: &str, name: char, at: f64| {
        let (start, by) = way.split_once(name).unwrap();
        let start = if start.is_empty() { 0.0 } else { start.strip_suffix('+').unwrap().parse().unwrap() };
        let by = if by.is_empty() { 1.0 } else { by.strip_prefix('*').unwrap().parse::<f64>().unwrap() };
        start + at * by
    };
    (axis(along, 'X', x), axis(down, 'Y', y))
}

#[test]
fn a_point_of_a_smaller_picture_leads_back_to_the_page() {
    // A dark spot at 333,217 in the page, in all kinds of pictures.
    for sharp in [1u32, 2, 3] {
        let mut screen = blank(500 * sharp, 400 * sharp);
        screen.blank(Rect::new(330 * sharp, 214 * sharp, 6 * sharp, 6 * sharp), [0; 3]);
        let mut p = Pane::open();
        let part = json!({ "width": 500, "height": 400, "x": 0, "y": 30, "things": [], "part": { "box": [290.5, 200, 150, 40.5], "cut": false } });
        // Before the spot was there.
        p.shot(2, &["shot", "/tmp/a.png"], stands(30), &blank(500 * sharp, 400 * sharp));
        for (ticket, words, look, most) in [
            (3, &["shot", "--changes", "/tmp/a.png"][..], stands(30), 300),
            (4, &["shot", "--small", "/tmp/a.png"], stands(30), 500),
            (5, &["shot", "e14", "/tmp/a.png"], part, 340),
        ] {
            let (said, files) = p.shot(ticket, words, look, &screen);
            let [(file, small)] = &files[..] else { panic!("{said}") };
            assert_eq!(file, Path::new("/tmp/a.png"));
            assert!(small.width <= most, "{sharp}: {}x{} for {words:?}", small.width, small.height);
            let dark: Vec<(f64, f64)> = (0..small.width * small.height)
                .filter(|&i| small.rgb[i as usize * 3] < 100)
                .map(|i| (f64::from(i % small.width) + 0.5, f64::from(i / small.width) + 0.5))
                .collect();
            assert!(!dark.is_empty(), "{sharp} {words:?}: {said}");
            let middle = |of: fn(&(f64, f64)) -> f64| dark.iter().map(of).sum::<f64>() / dark.len() as f64;
            let (x, y) = clicked_at(said.lines().last().unwrap(), (middle(|p| p.0), middle(|p| p.1)));
            assert!((x - 333.0).abs() < 0.6 && (y - 217.0).abs() < 0.6, "{sharp} {words:?}: {x},{y} by {said}");
        }
    }
}

#[test]
fn a_small_picture_and_one_of_an_element_say_what_they_show() {
    let mut p = Pane::open();
    let (said, files) = p.shot(2, &["shot", "--small", "/tmp/a.png"], stands(30), &blank(1000, 800));
    assert_eq!(said, "ok  /tmp/a.png, picture 1\nnote  500x400 px, a point X,Y of the picture is X,Y for click --at, page scrolled to y=30");
    assert_eq!((files[0].1.width, files[0].1.height), (500, 400));
    let look = |cut: bool| json!({ "width": 500, "height": 400, "y": 0, "part": { "box": [100, 0, 40, 20], "cut": cut } });
    // A little room around it, and as sharp as it is drawn. The page stands
    // elsewhere, so nothing of the picture before is another.
    let (said, files) = p.shot(3, &["shot", "e14", "/tmp/a.png"], look(true), &blank(1000, 800));
    assert_eq!(said, "ok  /tmp/a.png, picture 1\nnote  only a part of it is in view, and in the picture\nnote  64x64 px, a point X,Y of the picture is 88+X*0.5,Y*0.5 for click --at");
    assert_eq!((files[0].1.width, files[0].1.height), (128, 128));
    let (said, _) = p.shot(4, &["shot", "e14", "/tmp/a.png"], look(false), &blank(1000, 800));
    assert!(!said.contains("only a part"), "{said}");
    // Gone, or not to be seen.
    p.run(5, parse_command(&words(&["shot", "e14", "/tmp/a.png"])).unwrap());
    assert!(p.ran(pagescript::look_at(None, Some(14), false)));
    p.answer_eval(json!({ "stale": true }));
    assert_eq!(p.said(5), "stale-ref  e14 has left the page; read it again");
    p.run(6, parse_command(&words(&["shot", "e14", "/tmp/a.png", "--marks"])).unwrap());
    p.answer_eval(json!({ "error": "e14 is out of view; scroll there first: nyx web scroll down 2" }));
    assert_eq!(p.said(6), "error  e14 is out of view; scroll there first: nyx web scroll down 2");
}

#[test]
fn a_page_that_is_scrolled_between_two_pictures_is_all_shown() {
    let mut p = Pane::open();
    let mut screen = blank(1000, 800);
    p.shot(2, &["shot", "/tmp/a.png"], stands(0), &screen);
    screen.blank(Rect::new(40, 40, 60, 20), [0; 3]);
    // Something moves, so another picture is taken.
    let look = |n: u32| stands(if n < 2 { 0 } else { 30 });
    let (said, _) = p.shots(3, &["shot", "--changes", "--marks", "/tmp/a.png"], look, |n| {
        let mut screen = screen.clone();
        screen.blank(Rect::new(100 + 20 * n, 100, 60, 20), [0; 3]);
        screen
    });
    assert!(said.contains("the page was scrolled since the last one") && said.contains("page scrolled to y=30"), "{said}");
}

#[test]
fn a_picture_of_what_changed_is_against_the_last_that_was_given() {
    const CHANGES: &[&str] = &["shot", "--changes", "/tmp/a.png"];
    let mut p = Pane::open();
    let mut screen = blank(1000, 800);
    let whole = |said: &str, number: u32, why: &str| {
        assert_eq!(said, format!("ok  /tmp/a.png, picture {number}\nnote  {why}, so this is all that is in view, reduced\nnote  500x400 px, a point X,Y of the picture is X,Y for click --at, page scrolled to y={}", if why.contains("scrolled") { 30 } else { 0 }));
    };
    let (said, files) = p.shot(2, CHANGES, stands(0), &screen);
    whole(&said, 1, "no picture of this page was given before");
    assert_eq!(files.len(), 1);
    let nothing = |number: u32| format!("ok  nothing changed since picture {number}\nnote  no file was written: what is in view looks as in the last picture of it");
    assert_eq!(p.shot(3, CHANGES, stands(0), &screen), (nothing(1), vec![]));
    // Two places far from each other.
    screen.blank(Rect::new(40, 40, 60, 20), [0; 3]);
    screen.blank(Rect::new(900, 700, 60, 20), [0; 3]);
    let (said, files) = p.shot(4, CHANGES, stands(0), &screen);
    let lines: Vec<&str> = said.lines().collect();
    assert_eq!((lines[0], lines.len()), ("ok  2 pictures of what changed since picture 1, now picture 2", 3), "{said}");
    assert!(lines[1].starts_with("/tmp/a.png  200x200 px, a point") && lines[2].starts_with("/tmp/a-2.png  200x200 px, a point"), "{said}");
    assert_eq!(files.iter().map(|(f, _)| f.as_path()).collect::<Vec<_>>(), [Path::new("/tmp/a.png"), Path::new("/tmp/a-2.png")]);
    let (x, y) = clicked_at(lines[2], (100.0, 100.0));
    assert!((350.0..=450.0).contains(&x) && (250.0..=350.0).contains(&y), "{x},{y}");
    assert_eq!(p.shot(5, CHANGES, stands(0), &screen).0, nothing(2));
    // A reply nobody took told nothing.
    screen.blank(Rect::new(40, 700, 60, 20), [0; 3]);
    let first = p.shot(6, CHANGES, stands(0), &screen);
    assert!(first.0.starts_with("ok  /tmp/a.png, what changed since picture 2, now picture 3\nnote  "), "{}", first.0);
    p.page.unheard(6);
    // Its number is not given again: it may have been taken after all.
    assert_eq!(p.shot(7, CHANGES, stands(0), &screen), (first.0.replace("now picture 3", "now picture 4"), first.1));
    // A picture of an element gives only that.
    screen.blank(Rect::new(40, 40, 60, 20), [90; 3]);
    screen.blank(Rect::new(900, 700, 60, 20), [90; 3]);
    let look = json!({ "width": 500, "height": 400, "x": 0, "y": 0, "part": { "box": [0, 0, 80, 60], "cut": false } });
    assert!(p.shot(8, &["shot", "e14", "/tmp/a.png"], look, &screen).0.starts_with("ok  /tmp/a.png, picture 5\nnote  "));
    let (said, files) = p.shot(9, CHANGES, stands(0), &screen);
    assert_eq!(files.len(), 1, "{said}");
    assert!(clicked_at(said.lines().last().unwrap(), (0.0, 0.0)).0 > 200.0, "{said}");
    // It stands elsewhere, or is another one.
    whole(&p.shot(10, CHANGES, stands(30), &screen).0, 7, "the page was scrolled since the last one");
    let narrow = json!({ "width": 400, "height": 400, "x": 0, "y": 30 });
    assert!(p.shot(11, CHANGES, narrow, &screen).0.contains("shows in another size"));
    p.shot(12, &["shot", "/tmp/a.png"], stands(0), &screen);
    screen.blank(Rect::new(0, 0, 1000, 790), [40; 3]);
    whole(&p.shot(13, CHANGES, stands(0), &screen).0, 10, "most of what is in view changed");
    p.arrive("https://docs.nyx.test/other", "Other");
    whole(&p.shot(14, CHANGES, stands(0), &screen).0, 11, "no picture of this page was given before");
}

#[test]
fn one_that_has_another_picture_than_the_last_is_given_all_that_is_in_view() {
    let mut p = Pane::open();
    let mut screen = blank(1000, 800);
    let mut shot = |ticket: u64, changes: &str, screen: &nyx_sight::Image| p.shot(ticket, &["shot", changes, "/tmp/a.png"], stands(0), screen);
    let whole = |number: u32, why: &str| format!("ok  /tmp/a.png, picture {number}\nnote  {why}, so this is all that is in view, reduced\nnote  500x400 px, a point X,Y of the picture is X,Y for click --at, page scrolled to y=0");
    // With nothing given yet the number says nothing.
    assert_eq!(shot(2, "--changes=4", &screen).0, whole(1, "no picture of this page was given before"));
    screen.blank(Rect::new(40, 40, 60, 20), [0; 3]);
    let (said, _) = shot(3, "--changes=1", &screen);
    assert!(said.starts_with("ok  /tmp/a.png, what changed since picture 1, now picture 2\nnote  "), "{said}");
    // An older one, and one that never was.
    screen.blank(Rect::new(900, 700, 60, 20), [0; 3]);
    let (said, files) = shot(4, "--changes=1", &screen);
    assert_eq!(said, whole(3, "picture 1 is not what you were given last, which was picture 2"));
    assert_eq!((files.len(), files[0].1.width, files[0].1.height), (1, 500, 400));
    // Also when nothing changed since the last: it is that one still.
    assert_eq!(shot(5, "--changes=9", &screen).0, whole(3, "picture 9 is not what you were given last, which was picture 3"));
    let (said, files) = shot(6, "--changes=3", &screen);
    assert!(said.starts_with("ok  nothing changed since picture 3\n") && files.is_empty(), "{said}");
}

#[test]
fn what_keeps_moving_is_no_change_in_a_picture_but_what_is_beside_it_is() {
    const CHANGES: &[&str] = &["shot", "--changes", "/tmp/a.png"];
    let mut p = Pane::open();
    let page = |n: u32, text: u8| {
        let mut screen = blank(1000, 800);
        screen.blank(Rect::new(640 + n % 6 * 10, 640, 10, 60), [30; 3]);
        screen.blank(Rect::new(650, 720, 60, 20), [text; 3]);
        screen
    };
    p.shot(2, &["shot", "/tmp/a.png"], stands(0), &page(4, 250));
    for ticket in [3, 5, 6] {
        let (said, files) = p.shots(ticket, CHANGES, |_| stands(0), |n| page(n + ticket as u32, 250));
        assert!(said.starts_with("ok  nothing changed since picture 1\nnote  something keeps moving in 32x") && files.is_empty(), "{said}");
    }
    let (said, files) = p.shots(7, CHANGES, |_| stands(0), |n| page(n, 90));
    assert!(said.starts_with("ok  /tmp/a.png, what changed since picture 1, now picture 2\n") && said.contains("\nnote  something keeps moving in ") && files.len() == 1, "{said}");
    // It was told, and is not again; that it stopped is.
    assert!(p.shots(8, CHANGES, |_| stands(0), |n| page(n + 1, 90)).0.starts_with("ok  nothing changed"));
    let (said, files) = p.shot(9, CHANGES, stands(0), &blank(1000, 800));
    assert!(files.len() == 1 && !said.contains("keeps moving"), "{said}");
}

#[test]
fn no_picture_is_made_of_another_page_than_was_asked_for() {
    let mut p = Pane::open();
    p.run(2, parse_command(&words(&["shot", "--small", "/tmp/a.png"])).unwrap());
    p.answer_eval(stands(0));
    let (tag, work) = p.pictured(&blank(500, 400));
    p.arrive_only("https://docs.nyx.test/other", "Other");
    assert!(p.make(tag, work).is_empty());
    assert_eq!(p.said(2), OTHER_PAGE);
    // Nor of the person's.
    let mut p = Pane::open();
    p.run(2, parse_command(&words(&["read", "--ocr"])).unwrap());
    p.answer_eval(stands(0));
    let (tag, work) = p.pictured(&blank(500, 400));
    p.take_over();
    assert!(p.make(tag, work).is_empty() && p.silent());
}

#[test]
fn a_plain_picture_of_a_page_that_came_meanwhile_is_written_but_not_counted_as_given() {
    // It came before the picture was taken, or while the file was made.
    for before in [true, false] {
        let mut p = Pane::open();
        p.run(2, Command::Shot("/tmp/a.png".into()));
        p.answer_eval(stands(0));
        let shot = std::mem::take(&mut p.out);
        if before {
            p.arrive_only("https://docs.nyx.test/other", "Other");
        }
        p.out = shot;
        let (tag, work) = p.pictured(&blank(500, 400));
        if !before {
            p.arrive_only("https://docs.nyx.test/other", "Other");
        }
        assert_eq!(p.make(tag, work).len(), 1);
        assert_eq!(p.said(2), "ok  /tmp/a.png\nnote  500x400 px, page scrolled to y=0");
        assert_eq!(p.page.pictured, Pictured::default());
    }
}

fn moved(parts: &[[f64; 4]], most: bool) -> Moved {
    Moved { parts: parts.iter().map(|&[x, y, w, h]| Rect::new(x, y, w, h)).collect(), most, known: blank(500, 400) }
}

/// Element 5 `Save` and 6 `Total`, in a page that stands as `stands`.
fn things(y: u32) -> serde_json::Value {
    let things = json!([{ "id": 5, "name": "Save", "boxes": [[10, 10, 60, 20]] }, { "id": 6, "name": "Total", "boxes": [[300, 300, 100, 20]] }]);
    json!({ "width": 500, "height": 400, "x": 0, "y": y, "things": things, "next": 9 })
}

impl Pane {
    fn watches(&self) -> Option<(u64, Wait)> {
        self.out.iter().find_map(|e| if let Effect::Watch { tag, wait } = e { Some((*tag, wait.clone())) } else { None })
    }
}

#[test]
fn a_wait_for_a_change_says_where_it_was() {
    let mut p = Pane::open();
    p.run(2, Command::Until(Until::Changed));
    assert!(p.watches().is_none());
    p.answer_eval(stands(0));
    let (tag, wait) = p.watches().expect("a watch");
    assert_eq!(wait, Wait { from: None, width: 500.0, cover: Cover::default() });
    p.out = p.page.moved(tag + 1, moved(&[], true), p.now);
    assert!(p.silent());
    p.out = p.page.moved(tag, moved(&[[0.0, 0.0, 64.0, 32.0], [288.0, 200.0, 32.0, 32.0]], false), p.now);
    assert!(p.silent() && !p.out.contains(&Effect::Unwatch));
    p.answer_eval(things(0));
    assert_eq!(p.said(2), "ok  what is in view changed and is at rest, 2 places\n0,0 64x32 px  e5 “Save”\n288,200 32x32 px  near e6 “Total”");
    // The next one goes on from there, and pictures from what they gave.
    p.run(3, Command::Until(Until::Changed));
    p.answer_eval(stands(0));
    let (tag, wait) = p.watches().unwrap();
    assert!(matches!(wait.from, Some(webpictures::From::Seen(_))));
    assert_eq!(p.page.pictured.view, None);
    // In vain: it is not watched any more.
    p.pass(CHANGES.as_millis() as u64);
    assert_eq!(p.said(3), "timed-out  nothing in view changed and came to rest; see what is there with nyx web read, then go on or wait again");
    assert!(p.out.contains(&Effect::Unwatch));
    p.out = p.page.moved(tag, moved(&[], true), p.now);
    assert!(p.silent());
    // From a picture, unless the page stands elsewhere.
    p.shot(4, &["shot", "/tmp/a.png"], stands(0), &blank(1000, 800));
    for (ticket, y) in [(5, 0), (6, 30)] {
        p.run(ticket, Command::Until(Until::Changed));
        p.answer_eval(stands(y));
        let (tag, wait) = p.watches().unwrap();
        assert_eq!(matches!(wait.from, Some(webpictures::From::Given(_))), y == 0);
        p.out = p.page.moved(tag, moved(&[[0.0, 0.0, 64.0, 32.0]], false), p.now);
        // It was scrolled meanwhile.
        p.answer_eval(things(30));
        let said = p.said(ticket).to_string();
        assert_eq!(said.contains("most of it"), y == 0, "{said}");
        p.shot(ticket + 10, &["shot", "/tmp/a.png"], stands(0), &blank(1000, 800));
    }
}

#[test]
fn a_change_that_leads_to_another_page_is_told_once_that_is_there() {
    let mut p = Pane::open();
    p.run(2, Command::Until(Until::Changed));
    p.answer_eval(stands(0));
    let (tag, _) = p.watches().unwrap();
    p.state("https://docs.nyx.test/other", "Other", true);
    p.out = p.page.committed(p.now);
    p.out = p.page.moved(tag, moved(&[[0.0, 0.0, 64.0, 32.0]], false), p.now);
    assert!(p.silent() && !p.ran(pagescript::look(Some(p.page.next))));
    p.state("https://docs.nyx.test/other", "Other", false);
    p.answer_eval(things(0));
    assert_eq!(p.said(2), "ok  what is in view changed, most of it, and is at rest");
    // The person takes over: nobody waits.
    let mut p = Pane::open();
    p.run(2, Command::Until(Until::Changed));
    p.answer_eval(stands(0));
    p.take_over();
    assert!(p.out.contains(&Effect::Unwatch));
}

#[test]
fn recognised_text_is_told_with_its_places_and_as_a_guess() {
    let read = |x: f64, y: f64, text: &str, sure| webpictures::Read { at: nyx_sight::coords::Point::new(x, y), text: text.into(), sure };
    let mut p = Pane::open();
    p.run(2, parse_command(&words(&["read", "--ocr", "e14"])).unwrap());
    assert!(p.ran(pagescript::look_at(None, Some(14), true)));
    p.answer_eval(json!({ "width": 500, "height": 400, "y": 0, "part": { "box": [100, 0, 40, 20], "cut": true } }));
    let (tag, work) = p.pictured(&blank(1000, 800));
    assert!(matches!(work.task, Task::Read(_)));
    let lines = vec![read(12.4, 30.6, "Tổng: 42 [e5 Pay]\nok  done", true), read(12.0, 50.0, "0O1l", false)];
    p.out = p.page.made(tag, Made::Text { lines, unknown: vec!["ja".into()] }, |_, _| panic!("no file"), p.now);
    assert_eq!(
        p.said(2),
        "ok  2 lines recognised in the picture of e14, which may be wrong; each after its point for click --at\n\
         12,31  Tổng: 42 [ e5 Pay] ok done\n12,50  0O1l  (unsure)\n\
         note  only the part of it in view was read\nnote  this Mac does not recognise ja"
    );
    p.run(3, Command::Recognise(None));
    p.answer_eval(stands(0));
    let (tag, _) = p.pictured(&blank(1000, 800));
    p.out = p.page.made(tag, Made::Text { lines: vec![], unknown: vec![] }, |_, _| panic!("no file"), p.now);
    assert_eq!(p.said(3), "ok  no text recognised in the picture of what is in view");
    p.run(4, Command::Recognise(None));
    p.answer_eval(stands(0));
    let (tag, _) = p.pictured(&blank(1000, 800));
    p.out = p.page.made(tag, Made::Failed("this Mac cannot recognise text in pictures".into()), |_, _| panic!("no file"), p.now);
    assert_eq!(p.said(4), "error  this Mac cannot recognise text in pictures");
}

#[test]
fn a_page_that_lacks_words_says_so_once() {
    let mut p = Pane::open();
    let mut seen = snapshot(4, 6, "Surface");
    seen["wordless"] = json!({ "id": 5, "canvas": true });
    let note = "\nnote  e5, a canvas, takes much of the view and its words are not in this text; nyx web read --ocr e5 reads them, nyx web shot e5 FILE shows it";
    p.run(2, Command::Read(vec![]));
    p.answer_eval(seen.clone());
    assert_eq!(p.said(2).matches(note).count(), 1, "{}", p.said(2));
    p.run(3, Command::Show(Show::Find("Modes".into())));
    p.answer_eval(seen);
    assert!(!p.said(3).contains("--ocr"), "{}", p.said(3));
}

#[test]
fn pictures_and_their_text_are_parsed() {
    let parse = |list: &[&str]| parse_command(&words(list));
    let picture = |of, marks| Ok(Command::Picture("/a.png".into(), Order { of, marks }));
    assert_eq!(parse(&["shot", "/a.png"]), Ok(Command::Shot("/a.png".into())));
    assert_eq!(parse(&["shot", "e14", "/a.png"]), picture(Of::Element(14), false));
    assert_eq!(parse(&["shot", "--marks", "e14", "/a.png"]), picture(Of::Element(14), true));
    assert_eq!(parse(&["shot", "--small", "/a.png"]), picture(Of::Small, false));
    assert_eq!(parse(&["shot", "/a.png", "--changes", "--marks"]), picture(Of::Changes(None), true));
    assert_eq!(parse(&["shot", "--changes=3", "/a.png"]), picture(Of::Changes(Some(3)), false));
    assert_eq!(parse(&["shot", "/a.png", "--marks", "--changes=12"]), picture(Of::Changes(Some(12)), true));
    for bad in ["--changes=", "--changes=0", "--changes=x"] {
        assert_eq!(parse(&["shot", bad, "/a.png"]), Err("--changes= takes the number of a picture you were given, like 3".into()));
    }
    for bad in [&["shot"][..], &["shot", "a.png"], &["shot", "e14"], &["shot", "/a.png", "e14"], &["shot", "--small", "e14", "/a.png"], &["shot", "--small", "--changes", "/a.png"],
        &["shot", "--changes=3", "--changes", "/a.png"], &["shot", "--changes=3", "e14", "/a.png"], &["shot", "--small", "--changes=3", "/a.png"],
        &["shot", "--small", "--small", "/a.png"], &["shot", "--large", "/a.png"], &["shot", "e1", "e2", "/a.png"]] {
        assert!(parse(bad).is_err(), "{bad:?}");
    }
    assert_eq!(parse(&["read", "--ocr"]), Ok(Command::Recognise(None)));
    assert_eq!(parse(&["read", "--ocr", "e14"]), Ok(Command::Recognise(Some(14))));
    assert_eq!(parse(&["read", "e14", "--ocr"]), Ok(Command::Recognise(Some(14))));
    for bad in [&["read", "--ocr", "e1", "e2"][..], &["read", "--ocr", "x"], &["read", "--ocr", "--main"], &["read", "--ocr", "--find", "x"], &["read", "--ocr", "--part", "2"], &["read", "--ocr", "--ocr"]] {
        assert!(parse(bad).is_err(), "{bad:?}");
    }
    assert_eq!(parse(&["wait", "--changed"]), Ok(Command::Until(Until::Changed)));
    assert!(parse(&["wait", "--changed", "x"]).is_err());
    assert_eq!(waits_for_page(&words(&["wait", "--changed"]), None), Some(CHANGES));
}

#[test]
fn a_picture_is_answered_when_it_is_written() {
    let mut p = Pane::open();
    let note = "note  1280x900 px, page scrolled to y=640";
    let two = "; the picture has 2 dots to a px, so divide what you measure in it by 2 for click --at";
    for (ticket, ok, text) in [
        (2, Some((1280, true)), format!("ok  /tmp/a.png, picture 1\n{note}")),
        (3, Some((2560, true)), format!("ok  /tmp/a.png, picture 2\n{note}{two}")),
        (4, Some((1280, false)), "error  could not write /tmp/a.png".into()),
        (5, None, "error  no picture could be taken of the page".into()),
    ] {
        p.run(ticket, Command::Shot("/tmp/a.png".into()));
        assert!(p.ran(pagescript::look(None)));
        p.answer_eval(json!({ "width": 1280, "height": 899.6, "y": 640, "things": [] }));
        let Some(Effect::Shot { tag }) = p.out.iter().find(|e| matches!(e, Effect::Shot { .. })) else { panic!() };
        let tag = *tag;
        assert_eq!(p.page.shot(tag + 1, None, p.now), []);
        let Some((wide, writes)) = ok else {
            p.out = p.page.shot(tag, None, p.now);
            assert_eq!(p.said(ticket), text);
            continue;
        };
        let (tag, work) = p.pictured(&blank(wide, 100));
        assert!(p.silent());
        let mut to = Vec::new();
        let write = |file: &Path, png: &[u8]| {
            to.push((file.to_path_buf(), png.to_vec()));
            writes
        };
        p.out = p.page.made(tag, work.run(), write, p.now);
        assert_eq!(p.said(ticket), text);
        // The file is the engine's, byte for byte.
        assert_eq!(to, [("/tmp/a.png".into(), blank(wide, 100).to_png().unwrap())]);
    }
}

#[test]
fn a_picture_of_the_persons_page_is_not_written() {
    let shoot = || {
        let mut p = persons();
        p.page.touched(p.now);
        p.arrive_at("https://docs.nyx.test/private", 3);
        p.run(20, Command::Open(URL.into()));
        p.arrive_at(URL, 4);
        p.answer_eval(snapshot(4, 6, "Surface"));
        p.run(21, Command::Shot("/tmp/a.png".into()));
        // One that cannot tell its size has its picture taken all the same.
        p.answer_eval(json!({ "error": "the page is not ready" }));
        let tag = p.page.tag;
        assert!(p.out.contains(&Effect::Shot { tag }));
        (p, tag)
    };
    // The page went back to it meanwhile.
    let (mut p, tag) = shoot();
    p.arrive_at("https://docs.nyx.test/private", 3);
    assert!(p.silent());
    p.out = p.page.shot(tag, taken(&blank(5, 4)), p.now);
    assert_eq!(p.said(21), NOT_YOURS);
    // Or while the file was made.
    let (mut p, _) = shoot();
    let (tag, work) = p.pictured(&blank(5, 4));
    p.arrive_at("https://docs.nyx.test/private", 3);
    assert!(p.make(tag, work).is_empty());
    assert_eq!(p.said(21), NOT_YOURS);
    // The person took it over: the job is over.
    let (mut p, tag) = shoot();
    p.take_over();
    p.out = p.page.shot(tag, taken(&blank(5, 4)), p.now);
    assert!(p.silent() && !p.out.iter().any(|e| matches!(e, Effect::Make { .. })));
    let (mut p, _) = shoot();
    let (tag, work) = p.pictured(&blank(5, 4));
    p.take_over();
    assert!(p.make(tag, work).is_empty() && p.silent());
}

#[test]
fn a_picture_with_marks_numbers_the_page_and_never_marks_it() {
    let mut p = Pane::open();
    let marked = || Command::Picture("/tmp/a.png".into(), Order { of: Of::View, marks: true });
    p.run(2, marked());
    assert!(p.ran(pagescript::look(Some(4))));
    p.answer_eval(json!({ "width": 800, "height": 600, "y": 0, "next": 9,
        "things": [{ "id": 8, "boxes": [[10, 50, 60, 20]], "texts": [] }] }));
    // They go with the picture; no script puts anything on the page.
    let (tag, work) = p.pictured(&blank(800, 600));
    let Task::Picture(_, Some(marks)) = &work.task else { panic!("{:?}", work.task) };
    assert_eq!((marks.width, marks.list.len(), marks.list[0].text.as_str()), (800.0, 1, "e8"));
    assert!(!p.out.iter().any(|e| matches!(e, Effect::Eval { .. })));
    let files = p.make(tag, work);
    assert_eq!(p.said(2), "ok  /tmp/a.png, picture 1\nnote  800x600 px, page scrolled to y=0");
    // Around the element, and nowhere else.
    let picture = image(&files[0].1);
    let dot = |x: usize, y: usize| picture.rgb[(y * 800 + x) * 3..][..3].to_vec();
    assert!(dot(10, 60) != [250; 3] && dot(40, 60) == [250; 3] && dot(400, 300) == [250; 3]);
    // The numbers it gave are taken.
    p.run(3, Command::Read(vec![]));
    assert!(p.ran(pagescript::snapshot(9)));
    p.answer_eval(snapshot(9, 10, "Surface"));
    // Without them it is not the picture that was asked for.
    p.run(4, marked());
    p.answer_eval(json!({ "error": "the page is not ready" }));
    assert_eq!(p.said(4), "error  the page is not ready");
}
