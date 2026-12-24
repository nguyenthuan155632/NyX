use super::*;

#[test]
fn an_answer_the_page_does_not_read_is_over_after_a_while() {
    let now = Instant::now();
    let ms = |n| now + Duration::from_millis(n);
    let mut loads = Loads::default();
    loads.began(1, Fetched::Data, "POST /save", false, ms(0));
    loads.answered(1, Some(Duration::from_millis(300)), ms(100));
    loads.answered(1, None, ms(200)); // More of it.
    assert_eq!(loads.next(), Some(ms(500)));
    assert_eq!(loads.now(ms(499)).loads[0].ended, None);
    assert_eq!(loads.now(ms(500)).loads[0].ended, Some(ms(200)));
    assert_eq!(loads.next(), None);
    // One that ends by itself is no longer waited for.
    loads.began(2, Fetched::Data, "GET /a", false, ms(600));
    loads.answered(2, Some(Duration::from_millis(300)), ms(610));
    loads.ended(2, ms(620));
    assert_eq!(loads.next(), None);
}

#[test]
fn a_load_is_known_from_its_start_to_a_while_after_its_end() {
    let view = stand_in();
    let at = Retained::as_ptr(&view);
    let now = Instant::now();
    let ms = |n| now + Duration::from_millis(n);
    let mut loads = Loads::default();
    assert_eq!(loads.now(now), Fetching::default());
    let known = |loads: &mut Loads, at| loads.now(at).loads.iter().map(|l| (l.id, l.ended)).collect::<Vec<_>>();
    loads.began(1, Fetched::Data, "GET /a", false, ms(0));
    loads.began(2, Fetched::Data, "GET /b", false, ms(50));
    loads.began(3, Fetched::Picture, "GET /c", false, ms(70));
    // Sent on to another address, it is the same load.
    loads.began(1, Fetched::Data, "GET /d", false, ms(75));
    loads.ended(2, ms(80));
    loads.ended(9, ms(95));
    assert_eq!(known(&mut loads, ms(95)), [(1, None), (2, Some(ms(80))), (3, None)]);
    assert_eq!((loads.all[0].began, &*loads.all[0].name), (ms(0), "GET /a"));
    // A stream has no end to wait for.
    loads.began(4, Fetched::Data, "GET /news", false, ms(100));
    loads.streams(4);
    assert_eq!(known(&mut loads, ms(100)).len(), 3);
    // They are forgotten in the end, and those that never end do not
    // pile up.
    loads.ended(3, ms(100 + REMEMBERED.as_millis() as u64));
    assert_eq!(known(&mut loads, now).len(), 2);
    for id in 0..5_000 {
        loads.began(100 + id, Fetched::Data, "GET /", true, ms(id));
    }
    assert_eq!((loads.all.len(), loads.counted.len()), (MOST_LOADS, MOST_LOADS));
    // Another page, or none, has none of them.
    let begins = || entry(at, |e| e.loads.began(1, Fetched::Data, "GET /", false, now));
    let none = || entry(at, |e| e.loads.now(now)) == Some(Fetching::default());
    begins();
    assert!(!none());
    entry(at, arrives);
    assert!(none());
    begins();
    // Ended by NyX, as a load here would raise.
    entry(at, |e| e.ended = true);
    content_died(&view, sel!(webViewWebContentProcessDidTerminate:), at.cast_mut());
    assert!(none());
}

#[test]
fn what_a_script_gave_up_ends_when_webkit_counts_nothing_more() {
    let now = Instant::now();
    let ms = |n| now + Duration::from_millis(n);
    let open = |loads: &mut Loads, at| loads.now(at).loads.iter().filter(|l| l.ended.is_none()).map(|l| l.id).collect::<Vec<_>>();
    let mut loads = Loads::default();
    // One it does not count, as a page's own; one while the page loads;
    // one told of before and one after the count began.
    loads.began(1, Fetched::Data, "GET /", false, ms(0));
    loads.began(2, Fetched::Data, "GET /", true, ms(10));
    loads.began(3, Fetched::Data, "GET /", false, ms(480));
    loads.counts(true, ms(500));
    loads.began(4, Fetched::Data, "GET /", false, ms(520));
    loads.counts(false, ms(600));
    assert_eq!(open(&mut loads, ms(699)), [1, 2, 3, 4]);
    assert_eq!(open(&mut loads, ms(700)), [1]);
    assert_eq!(loads.all[1].ended, Some(ms(600)));
    // The next one began as the one before it ended.
    loads.counts(true, ms(800));
    loads.began(5, Fetched::Data, "GET /", false, ms(810));
    loads.counts(false, ms(820));
    loads.counts(true, ms(821));
    assert_eq!(open(&mut loads, ms(5000)), [1, 5]);
    loads.counts(false, ms(5000));
    assert_eq!(open(&mut loads, ms(5100)), [1]);
}

#[test]
fn streams_and_reports_are_not_waited_for() {
    assert_eq!([-1, 0, 1, 2, 3, 7, 8, 9, 13].map(fetched), [None; 9]);
    assert_eq!([4, 6].map(fetched), [Some(Fetched::Picture); 2]);
    assert_eq!([5, 10, 11, 12].map(fetched), [Some(Fetched::Data); 4]);
    assert!(is_stream("Text/Event-Stream; charset=utf-8") && !is_stream("text/html") && !is_stream(""));
}

#[test]
fn a_load_is_named_without_what_it_says_to_the_server() {
    let page = "https://docs.test/surface?x=1";
    assert_eq!(load_name("GET", "https://docs.test/api/search?q=secret", page), "GET /api/search…");
    assert_eq!(load_name("POST", "https://api.test/graphql/", page), "POST api.test/graphql/");
    assert_eq!(load_name("GET", "https://docs.test", page), "GET /");
    let long = load_name("GET", &format!("https://docs.test/{}", "é".repeat(200)), page);
    assert_eq!((long.chars().count(), long.ends_with("é…")), (4 + MOST_NAMED + 1, true));
}
