use super::*;

#[test]
fn bands_keep_to_the_height_they_ask_for_at_any_width() {
    for (n, band) in every_band().iter().enumerate() {
        for scale in [1.0, 1.5, 2.0] {
            for w in WIDTHS {
                let what = format!("band {n}, {w} at {scale}");
                let h = height(band, w * scale, 9000.0, scale);
                assert!(h > 0.0 && h == h.round(), "{what}: {h}");
                assert_eq!(height(band, w * scale, h, scale), h, "{what}: that height is enough");
                let d = shown(band, w, scale);
                let r = Rect::new(10.0, 20.0, w * scale, h);
                assert_eq!(d.quads[0].rect, r, "{what}");
                d.check(r, &what);
                assert!(!d.hits.is_empty(), "{what}");
            }
        }
    }
}

#[test]
fn bands_take_no_more_than_there_is() {
    for (n, band) in every_band().iter().enumerate() {
        for w in [0.0, 60.0, 220.0, 744.0] {
            for max_h in (0..420).step_by(7).map(|h| h as f32) {
                let h = height(band, w, max_h, 1.0);
                assert!((0.0..=max_h + 0.5).contains(&h), "band {n}, {w}x{max_h}: {h}");
                let r = Rect::new(10.0, 20.0, w, h);
                let d = drawn(1.0, |ui, out| band.draw(ui, out, r));
                d.check(r, &format!("band {n}, {w}x{max_h}"));
                assert_eq!(d.nothing(), h == 0.0, "band {n}, {w}x{max_h}");
            }
        }
    }
}

#[test]
fn no_room_draws_nothing() {
    let lists = every_list();
    for (w, h) in [(0.0, 0.0), (-20.0, 40.0), (300.0, -5.0), (300.0, 0.0), (0.0, 300.0)] {
        let r = Rect::new(10.0, 20.0, w, h);
        for (n, band) in every_band().iter().enumerate() {
            assert!(drawn(2.0, |ui, out| band.draw(ui, out, r)).nothing(), "band {n}, {w}x{h}");
        }
        for list in &lists {
            assert!(drawn(2.0, |ui, out| draw_list(ui, out, r, list, Hit::None, true)).nothing(), "{w}x{h}");
        }
    }
}

#[test]
fn suggestions_are_cut_to_six_and_keep_the_chosen_one() {
    let d = shown(&Band::Suggestions(some_suggestions(9)), 744.0, 1.0);
    let rows: Vec<Hit> = d.hits.iter().map(|h| h.1).collect();
    assert_eq!(rows, (0..6).map(Hit::Suggestion).collect::<Vec<_>>());
    let d = shown(&Band::Suggestions(Suggestions { chosen: Some(7), ..some_suggestions(9) }), 744.0, 1.0);
    assert!(d.has(Hit::Suggestion(7)) && d.has(Hit::Suggestion(2)) && !d.has(Hit::Suggestion(1)));
    assert_eq!(d.quads.iter().filter(|q| q.fill == SELECTED).count(), 1);
    assert_eq!(height(&Band::Suggestions(Suggestions::default()), 744.0, 900.0, 1.0), 0.0);
}

#[test]
fn a_suggestions_host_is_bold_and_keeps_its_end() {
    let band = Band::Suggestions(some_suggestions(3));
    for w in WIDTHS {
        let d = shown(&band, w, 1.0);
        let hosts: Vec<&Label> = d.labels.iter().filter(|l| l.font == Font::MonoBold).collect();
        assert_eq!(hosts.len(), 3, "{w}: every row says where it leads");
        for (host, end) in hosts.iter().zip(["t", "t", "3"]) {
            assert!(host.text == "…" || host.text.ends_with(end), "{w}: {}", host.text);
            assert!(Fake.text_width(&host.text, host.font, host.size) <= host.max_width.unwrap() + 0.6, "{w}: the renderer does not cut it");
        }
    }
    let t = shown(&band, 744.0, 1.0).text();
    assert!(t.contains("Present modesdocs.nyx.test/surface/modes"), "{t}");
    assert!(!shown(&band, 220.0, 1.0).text().contains("/surface"), "the path goes first");
}

#[test]
fn find_says_which_match_and_has_its_buttons() {
    let find = |count| Band::Find(Find { field: typed("surface"), count });
    let d = shown(&find(Some((3, 17))), 744.0, 1.0);
    assert!(d.text().contains("3 of 17"));
    for hit in [Hit::FindField, Hit::FindPrevious, Hit::FindNext, Hit::FindClose] {
        assert!(d.has(hit), "{hit:?}");
    }
    assert!(d.caret.is_some(), "the input method needs it");
    // Not all are counted: no number is told as if it were all.
    let says = |count| shown(&find(Some(count)), 744.0, 1.0).text();
    assert!(says((3, 10_000)).contains("3 of 10000") && !says((3, 10_000)).contains('+'));
    assert!(says((3, 10_001)).contains("3 of 10000+") && says((0, 10_001)).contains("10000+ found"));
    let d = shown(&find(Some((0, 0))), 744.0, 1.0);
    assert!(d.text().contains("No matches"));
    assert!(!d.has(Hit::FindNext) && !d.has(Hit::FindPrevious) && d.has(Hit::FindClose));
    assert!(shown(&find(None), 744.0, 1.0).has(Hit::FindNext), "not counted yet");
    let d = shown(&Band::Find(Find::default()), 744.0, 1.0);
    assert!(d.text().contains("Find in page") && !d.has(Hit::FindNext));
    // The narrowest keeps the field and the way out.
    let d = shown(&find(Some((3, 17))), 90.0, 1.0);
    assert!(d.has(Hit::FindField) && d.has(Hit::FindClose) && !d.has(Hit::FindPrevious));
    assert!(shown(&find(Some((3, 17))), 220.0, 1.0).has(Hit::FindPrevious));
}

#[test]
fn a_field_without_the_keys_has_no_caret() {
    let r = Rect::new(10.0, 20.0, 744.0, 400.0);
    let find = Find { field: typed("surface"), count: Some((3, 17)) };
    let band = Rect { h: height(&Band::Find(find.clone()), r.w, 900.0, 1.0), ..r };
    for keys in [true, false] {
        let d = drawn(1.0, |ui, out| draw_find(ui, out, band, &find, Hit::None, keys));
        assert_eq!((d.caret.is_some(), d.has(Hit::FindField), d.text().contains("surface")), (keys, true, true));
        let d = drawn(1.0, |ui, out| draw_list(ui, out, r, &history(3), Hit::None, keys));
        assert_eq!((d.caret.is_some(), d.has(Hit::ListFilter), d.text().contains("Filter")), (keys, true, true));
        let ask = dialog(DialogKind::Prompt(typed("a name")), None);
        let d = drawn(1.0, |ui, out| draw_dialog(ui, out, r, &ask, Hit::None, keys));
        assert_eq!((d.caret.is_some(), d.has(Hit::DialogField)), (keys, true));
    }
}

#[test]
fn sizes_are_said_in_the_totals_unit() {
    assert_eq!(progress_words(1_200_000, Some(8_400_000)), "1.2 of 8.4 MB");
    assert_eq!(progress_words(1_200, None), "1 KB");
    assert_eq!((size_words(0), size_words(1)), ("0 bytes".to_string(), "1 byte".to_string()));
    assert_eq!(size_words(999), "999 bytes");
    assert_eq!(size_words(999_499), "999 KB");
    assert_eq!(size_words(999_500), "1.0 MB");
    assert_eq!(size_words(2_500_000_000), "2.5 GB");
    assert_eq!(size_words(u64::MAX), "18446744.1 TB");
}

#[test]
fn downloads_show_three_and_count_the_rest() {
    let d = shown(&Band::Downloads(some_downloads()), 744.0, 1.0);
    let t = d.text();
    for says in ["report.pdf", "1.2 of 8.4 MB", "Cancel", "archive.zip", "Show in Finder", "+2 more"] {
        assert!(t.contains(says), "{says}: {t}");
    }
    assert!(!t.contains("four.txt"));
    assert!(d.has(Hit::DownloadCancel(0)) && d.has(Hit::DownloadShow(1)) && d.has(Hit::DownloadsClear));
    assert_eq!(d.hits.len(), 3, "a failed one has nothing to press");
    assert!(d.labels.iter().any(|l| l.color == DANGER && l.text.contains("load")), "it says why");
    // The bar is as far along as the download.
    let full = d.quads.iter().find(|q| q.rect.h == 3.0 && q.fill == BORDER).expect("the bar's room").rect.w;
    let part = d.quads.iter().find(|q| q.rect.h == 3.0 && q.fill == BLUE).expect("the bar").rect.w;
    assert!((part / full - 1.2 / 8.4).abs() < 0.01, "{part} of {full}");
}

#[test]
fn a_narrow_pane_keeps_a_downloads_name_and_its_buttons() {
    let d = shown(&Band::Downloads(some_downloads()), 220.0, 1.0);
    assert!(d.has(Hit::DownloadCancel(0)) && d.has(Hit::DownloadShow(1)) && d.has(Hit::DownloadsClear));
    assert!(d.text().contains("+2 more") && d.text().contains("Cancel"), "{}", d.text());
    assert!(d.labels.iter().any(|l| l.color == DANGER), "why it failed");
    // A long name keeps its end, which says what kind of file it is.
    let name = format!("{}.pdf.app", "invoice".repeat(30));
    let band = Band::Downloads(Downloads { rows: vec![download(&name, DownloadState::Done { size: 1 })] });
    for w in [220.0, 430.0, 744.0] {
        assert!(shown(&band, w, 1.0).text().contains(".app"), "{w}");
    }
}

#[test]
fn a_strange_share_of_a_download_stays_in_its_bar() {
    for (done, total) in [(9, Some(3)), (0, Some(0)), (5, Some(0)), (0, Some(9)), (u64::MAX, Some(1))] {
        let band = Band::Downloads(Downloads { rows: vec![download("a", DownloadState::Going { done, total })] });
        let h = height(&band, 430.0, 900.0, 1.0);
        shown(&band, 430.0, 1.0).check(Rect::new(10.0, 20.0, 430.0, h), &format!("{done} of {total:?}"));
    }
}

#[test]
fn dialogs_have_their_buttons_field_and_box() {
    let hits = |kind, stop| shown(&Band::Dialog(dialog(kind, stop)), 744.0, 1.0).hits.into_iter().map(|h| h.1).collect::<Vec<_>>();
    assert_eq!(hits(DialogKind::Alert, None), [Hit::DialogOk]);
    assert_eq!(hits(DialogKind::Confirm, None), [Hit::DialogCancel, Hit::DialogOk]);
    assert_eq!(
        hits(DialogKind::Prompt(typed("x")), Some(false)),
        [Hit::DialogField, Hit::DialogStop, Hit::DialogCancel, Hit::DialogOk]
    );
    let d = shown(&Band::Dialog(dialog(DialogKind::Confirm, Some(false))), 744.0, 1.0);
    let t = d.text();
    assert!(t.contains("example.com saysLeave this page?What you typed is lost."), "{t}");
    assert!(t.contains("Stop this page asking") && t.contains("Esc") && t.contains("↩"), "{t}");
    assert!(d.caret.is_none());
    let d = shown(&Band::Dialog(dialog(DialogKind::Leave, None)), 744.0, 1.0);
    let (t, hits) = (d.text(), d.hits.iter().map(|h| h.1).collect::<Vec<_>>());
    assert!(t.starts_with("Leave this page?") && t.contains("Stay") && t.contains("Leave") && !t.contains("example.com"), "{t}");
    assert_eq!(hits, [Hit::DialogCancel, Hit::DialogOk]);
    let d = shown(&Band::Dialog(dialog(DialogKind::Prompt(typed("x")), None)), 744.0, 1.0);
    assert!(d.caret.is_some(), "the input method needs it");
}

/// The lines of a dialog's message.
fn lines(d: &Drawn) -> Vec<&str> {
    d.labels.iter().filter(|l| l.font == Font::Ui && l.size == 13.0).map(|l| l.text.as_str()).collect()
}

#[test]
fn a_long_message_stops_after_eight_lines() {
    for message in ["word ".repeat(1000), "line\n".repeat(50), "x".repeat(9000)] {
        for w in [220.0, 744.0] {
            let d = shown(&Band::Dialog(Dialog { message: message.clone(), ..dialog(DialogKind::Alert, None) }), w, 1.0);
            let lines = lines(&d);
            assert_eq!(lines.len(), 8, "{w}: {lines:?}");
            assert!(lines[7].ends_with('…') && !lines[6].ends_with('…'), "{w}: {lines:?}");
        }
    }
    let d = shown(&Band::Dialog(Dialog { message: "a\n\n\n\n\nb".into(), ..dialog(DialogKind::Alert, None) }), 744.0, 1.0);
    assert_eq!(lines(&d), ["a", "b"]);
    let h = |message: &str| height(&Band::Dialog(Dialog { message: message.into(), ..dialog(DialogKind::Alert, None) }), 744.0, 900.0, 1.0);
    assert_eq!(h("a\n\n\n\n\nb"), h("a\n\nb"), "empty lines push nothing out");
}

#[test]
fn a_short_pane_cuts_the_message_and_keeps_the_buttons() {
    let band = Band::Dialog(Dialog { message: "word ".repeat(1000), ..dialog(DialogKind::Confirm, None) });
    let whole = height(&band, 430.0, 900.0, 1.0);
    let h = height(&band, 430.0, whole - 1.0, 1.0);
    assert_eq!(h, whole - 20.0, "one line less");
    let d = drawn(1.0, |ui, out| band.draw(ui, out, Rect::new(0.0, 0.0, 430.0, h)));
    assert_eq!(lines(&d).len(), 7);
    assert!(lines(&d)[6].ends_with('…') && d.has(Hit::DialogCancel) && d.has(Hit::DialogOk));
}

#[test]
fn a_question_never_shows_without_its_words() {
    for kind in [DialogKind::Alert, DialogKind::Confirm, DialogKind::Prompt(typed("x"))] {
        let says = |message: &str| Band::Dialog(Dialog { message: message.into(), ..dialog(kind.clone(), None) });
        let bare = height(&says(" \n "), 430.0, 900.0, 1.0);
        assert!(bare > 0.0, "a message without words has only its buttons");
        assert_eq!(height(&says(""), 430.0, bare, 1.0), bare);
        let long = says(&"word ".repeat(1000));
        let one = height(&says("word"), 430.0, 900.0, 1.0);
        assert_eq!(height(&long, 430.0, one, 1.0), one);
        let d = drawn(1.0, |ui, out| long.draw(ui, out, Rect::new(0.0, 0.0, 430.0, one)));
        assert!(d.labels.iter().any(|l| l.text.starts_with("word") && l.text.ends_with('…')));
        for h in [one - 1.0, bare] {
            assert_eq!(height(&long, 430.0, h, 1.0), 0.0, "no room for a line of it");
        }
    }
}

#[test]
fn a_dialogs_host_keeps_its_end() {
    let v = Dialog { host: "accounts.bank.test.deep.shell.example.test".into(), ..dialog(DialogKind::Alert, None) };
    for w in [120.0, 220.0, 744.0] {
        let d = shown(&Band::Dialog(v.clone()), w, 1.0);
        let host = d.labels.iter().find(|l| l.font == Font::MonoBold).expect("the host is drawn");
        assert!(host.text.ends_with('t') || host.text == "…", "{w}: {}", host.text);
        assert!(w < 200.0 || d.text().contains(" says"), "{w}");
    }
}

#[test]
fn a_fields_caret_stays_with_its_text_when_that_is_cleaned() {
    let t = "a\u{AD}b\u{202E}c";
    let e = cleaned(&TabEdit { text: t.into(), caret: 4, selected: false, preedit: Some((1, 4)) });
    assert_eq!(e.text, "a\u{FFFD}b\u{FFFD}c");
    assert_eq!((&e.text[..e.caret], e.preedit), ("a\u{FFFD}b", Some((1, 5))));
    // A place that is not between two characters is no place.
    assert_eq!(cleaned(&TabEdit { text: t.into(), caret: 2, ..TabEdit::default() }).caret, e.text.len());
}

// The toolbar

#[test]
fn tools_stay_in_their_square_and_look_different_on_and_off() {
    let r = Rect::new(10.0, 20.0, 26.0, 26.0);
    let look = |tool: Tool, scale: f32| {
        let r = Rect::new(r.x, r.y, r.w * scale, r.h * scale);
        let d = drawn(scale, |ui, out| draw_tool(ui, out, r, tool, Hit::None).into_iter().collect());
        d.check(r, &format!("{tool:?}"));
        assert_eq!(d.hits.len(), 1);
        d.quads
    };
    for scale in [1.0, 2.0] {
        assert_ne!(look(Tool::Star(true), scale), look(Tool::Star(false), scale));
        assert_ne!(look(Tool::Shield(true), scale), look(Tool::Shield(false), scale));
        assert_ne!(look(Tool::Bigger(true), scale), look(Tool::Bigger(false), scale));
    }
    for (w, h) in [(0.0, 0.0), (-4.0, 26.0), (4.0, 26.0)] {
        let none = drawn(1.0, |ui, out| draw_tool(ui, out, Rect::new(0.0, 0.0, w, h), Tool::Star(true), Hit::Star).into_iter().collect());
        assert!(none.nothing());
    }
}

#[test]
fn the_private_label_is_as_wide_as_said_or_not_there() {
    for scale in [1.0, 2.0] {
        let w = label_width(&mut ui(&mut Fake, scale), PRIVATE);
        let label = |max: f32| {
            drawn(scale, |ui, out| {
                let used = draw_private(ui, out, 10.0, 30.0, max);
                assert_eq!(used, if max >= w { w } else { 0.0 });
                Hits::new()
            })
        };
        let d = label(w);
        d.check(Rect::new(10.0, 30.0 - 10.0 * scale, w, 20.0 * scale), "private");
        assert_eq!(d.text(), "Private");
        assert!(label(w - 5.0).nothing());
    }
}
