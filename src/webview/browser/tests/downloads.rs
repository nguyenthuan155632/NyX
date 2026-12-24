use super::*;

#[test]
fn a_download_goes_only_where_nothing_is() {
    let view = stand_in();
    let said: Said<Option<String>> = Said::default();
    let start = |id: u64| {
        let into = said.clone();
        let decide = RcBlock::new(move |url: *mut AnyObject| {
            // SAFETY: an NSURL or nil.
            into.borrow_mut().push(unsafe { url_parts(url) }.map(|(text, _)| text));
        });
        // SAFETY: a plain NSObject in place of the WKDownload, which is
        // sent nothing before it has a place.
        let object: Retained<AnyObject> = unsafe { msg_send_id![class!(NSObject), new] };
        let download = Download { view: Retained::as_ptr(&view) as usize, pane: 7, object, from: String::new(), foreign: false, began: Instant::now(), decide: Some(decide), to: None };
        DOWNLOADS.with(|d| d.borrow_mut().insert(id, download));
    };
    let dir = std::env::temp_dir().join(format!("nyx-download-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let taken = dir.join("taken");
    std::fs::write(&taken, "theirs").unwrap();
    start(1);
    assert!(!download_to(1, &taken) && !download_to(2, &dir.join("x")));
    assert!(said.borrow().is_empty());
    let free = dir.join("free");
    assert!(download_to(1, &free) && !download_to(1, &free));
    assert!(said.take()[0].as_ref().is_some_and(|url| url.starts_with("file:///") && url.ends_with("/free")));
    // One not told where: cancelled, or its view gone.
    start(3);
    assert!(download_cancel(3) && !download_cancel(3));
    start(4);
    drop_unanswered(Retained::as_ptr(&view));
    assert_eq!(said.take(), [None, None]);
    assert!(DOWNLOADS.with(|d| d.borrow().keys().eq([&1])));
    // Only a piece the download made itself is removed.
    let (before, after) = (SystemTime::UNIX_EPOCH, SystemTime::now() + std::time::Duration::from_secs(60));
    remove_partial(&taken, after);
    assert!(taken.exists());
    remove_partial(&taken, before);
    assert!(!taken.exists());
    std::fs::remove_dir(&dir).unwrap();
}

#[test]
fn a_download_that_names_no_site_is_its_pages() {
    let view = stand_in();
    let key = Retained::as_ptr(&view) as usize;
    VIEWS.with(|v| v.borrow_mut().get_mut(&key).unwrap().host = Some("docs.test".into()));
    let nil = std::ptr::null_mut::<AnyObject>();
    // SAFETY: plain NSObjects in place of WebKit's; the delegate's own
    // methods, with their types.
    unsafe {
        let object: Retained<AnyObject> = msg_send_id![class!(NSObject), new];
        assert_eq!(started_by(&object, nil, "docs.test".into()), ("docs.test".into(), false));
        let object: Retained<AnyObject> = msg_send_id![class!(NSObject), new];
        let download = Download {
            view: key,
            pane: 7,
            object: object.clone(),
            from: "docs.test".into(),
            foreign: false,
            began: Instant::now(),
            decide: None,
            to: None,
        };
        DOWNLOADS.with(|d| d.borrow_mut().insert(1, download));
        let url: Retained<AnyObject> = msg_send_id![class!(NSURL), URLWithString: &*nsstring("data:text/plain,x")];
        let alloc: Allocated<AnyObject> = msg_send_id![class!(NSURLResponse), alloc];
        let response: Retained<AnyObject> = msg_send_id![
            alloc,
            initWithURL: &*url,
            MIMEType: std::ptr::null::<AnyObject>(),
            expectedContentLength: 1isize,
            textEncodingName: std::ptr::null::<AnyObject>()
        ];
        let done = RcBlock::new(|_: *mut AnyObject| {});
        let _: () = msg_send![
            &delegate().unwrap(),
            download: &*object,
            decideDestinationUsingResponse: &*response,
            suggestedFilename: &*nsstring("x.txt"),
            completionHandler: &*done
        ];
    }
    let events = take_events();
    let [Event::DownloadAsked { pane: 7, id: 1, host, name, foreign: false, .. }] = &events[..] else { panic!("{events:?}") };
    assert_eq!((host.as_str(), name.as_str()), ("docs.test", "x.txt"));
}
