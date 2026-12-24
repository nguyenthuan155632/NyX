use super::*;

#[test]
fn the_end_of_a_search_leaves_a_caret_where_it_is() {
    let clears = DESELECT.find("removeAllRanges").unwrap();
    assert!(DESELECT[..clears].contains("if (s && !s.isCollapsed)"));
}

#[test]
fn only_a_servers_certificate_is_left_to_the_system() {
    assert_eq!(disposition("NSURLAuthenticationMethodServerTrust"), DEFAULT_HANDLING);
    for method in ["NSURLAuthenticationMethodClientCertificate", "NSURLAuthenticationMethodHTTPBasic", "NSURLAuthenticationMethodNTLM", "NSURLAuthenticationMethodNegotiate", ""] {
        assert_eq!(disposition(method), REJECT_SPACE, "{method}");
    }
}

#[test]
fn keys_of_pages_are_wrapped_without_the_keychain() {
    let ask = |delegate: Retained<AnyObject>, page: bool| {
        let got = std::rc::Rc::new(RefCell::new(Vec::new()));
        let into = got.clone();
        let done = RcBlock::new(move |data: *mut AnyObject| {
            // SAFETY: an NSData or nil, alive during the call.
            let len = unsafe { data.as_ref().map(|d| -> usize { msg_send![d, length] }) };
            into.borrow_mut().push(len);
        });
        // SAFETY: the delegates' own methods, with their types.
        unsafe {
            if page {
                let nil = std::ptr::null::<AnyObject>();
                let _: () = msg_send![&delegate, _webCryptoMasterKeyForWebView: nil, completionHandler: &*done];
            } else {
                let _: () = msg_send![&delegate, webCryptoMasterKey: &*done];
            }
        }
        got.take()
    };
    assert_eq!(ask(delegate().unwrap(), true), [None]);
    assert_eq!(ask(store_delegate().unwrap(), false), [Some(16)]);
}

#[test]
fn clearing_the_cache_leaves_what_sites_keep() {
    let kinds = |site, cache| {
        let all = ["Cookies", "DiskCache", "LocalStorage", "MemoryCache", "FetchCache", "ScreenTime", "NewKind"];
        let all = all.iter().map(|k| format!("WKWebsiteDataType{k}")).collect();
        data_types(all, site, cache).iter().map(|k| k["WKWebsiteDataType".len()..].to_string()).collect::<Vec<_>>()
    };
    assert_eq!(kinds(false, true), ["DiskCache", "MemoryCache"]);
    assert_eq!(kinds(true, false), ["Cookies", "LocalStorage", "FetchCache", "NewKind"]);
    assert_eq!(kinds(true, true).len(), 6);
    assert!(kinds(false, false).is_empty());
}

fn menu(ids: &[&str], under: Option<Option<&str>>) -> Vec<String> {
    let ids: Vec<String> = ids.iter().map(|id| if id.is_empty() { String::new() } else { format!("{MENU_PREFIX}{id}") }).collect();
    let rows: Vec<Row> = ids.iter().map(|id| if id.is_empty() { Row::Line } else { Row::Item(id) }).collect();
    let name = |slot: &Slot| match slot {
        Slot::Kept(i) => ids[*i][MENU_PREFIX.len()..].to_string(),
        Slot::AsTab(i) => format!("{} as tab", &ids[*i][MENU_PREFIX.len()..]),
        Slot::Save(i) => format!("{} to save", &ids[*i][MENU_PREFIX.len()..]),
        Slot::Own(own) => own.title().to_string(),
        Slot::Line => "-".to_string(),
    };
    page_menu(&rows, under).iter().map(name).collect()
}

#[test]
fn a_pages_menu_opens_no_windows_and_saves_images_and_links() {
    let own = ["Copy Address", "Print\u{2026}", "View Source", "Inspect Element"];
    let link = ["OpenLink", "OpenLinkInNewWindow", "DownloadLinkedFile", "CopyLink", "", "ShareMenu"];
    let with = |first: &[&str]| first.iter().chain(&own).map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(menu(&link, Some(Some("https://a.test/"))), with(&["OpenLink", "Open Link in New Tab", "DownloadLinkedFile", "CopyLink", "-", "ShareMenu", "-"]));
    // Not known what is under the mouse: WebKit's own does it.
    assert_eq!(menu(&link, None), with(&["OpenLink", "OpenLinkInNewWindow as tab", "DownloadLinkedFile", "CopyLink", "-", "ShareMenu", "-"]));
    // A link no tab opens, and nothing to keep.
    assert_eq!(menu(&link, Some(Some("mailto:a@b.test"))), with(&["OpenLink", "CopyLink", "-", "ShareMenu", "-"]));
    assert_eq!(menu(&["OpenImageInNewWindow", "DownloadImage", "", "ShareMenu"], Some(None)), with(&["DownloadImage to save", "-", "ShareMenu", "-"]));
    // A video, whose entries all go, and with them the line.
    assert_eq!(menu(&["OpenMediaInNewWindow", "DownloadMedia", "", "ShareMenu"], Some(None)), with(&["ShareMenu", "-"]));
    assert_eq!(menu(&["Reload", ""], Some(None)), with(&["Reload", "-"]));
    // WebKit's inspector entry goes to the element: there is one of them.
    let last = menu(&["Reload", "", "InspectElement"], Some(None));
    assert_eq!(last, ["Reload", "-", "Copy Address", "Print\u{2026}", "View Source", "InspectElement"]);
}

#[test]
fn a_menu_entry_is_known_by_its_place() {
    for (i, item) in MenuItem::ALL.into_iter().enumerate() {
        assert_eq!(item as usize, i);
    }
}

#[test]
fn what_was_counted_must_agree_with_what_was_found() {
    let counted = |json: &str, matched| matches_of(Ok(json.into()), matched);
    assert_eq!(counted("[3,17]", true), (Some(3), Some(17)));
    assert_eq!(counted("[null,17]", true), (None, Some(17)));
    assert_eq!(counted("[null,0]", false), (None, Some(0)));
    for (json, matched) in [("[null,0]", true), ("[1,2]", false), ("[null,null]", true), ("", true), ("{}", false)] {
        assert_eq!(counted(json, matched), (None, None), "{json}");
    }
    assert_eq!(matches_of(Err("gone".into()), true), (None, None));
    // What is looked for is a string of the script, whatever is in it.
    assert!(count_script("a\"); alert(\"\\").ends_with(r#"("a\"); alert(\"\\", 10000)"#));
}

#[test]
fn a_kept_state_comes_back_and_nothing_else_does() {
    // SAFETY: Foundation's messages, with the types they declare.
    unsafe {
        let bytes = b"history";
        let data: Retained<AnyObject> = msg_send_id![class!(NSData), dataWithBytes: bytes.as_ptr().cast::<c_void>(), length: bytes.len()];
        let kept = archive(&data).unwrap();
        assert_eq!(data_bytes(&unarchive(&kept).unwrap()).unwrap(), bytes);
        // Bytes that are damaged, and an archive of something else.
        for bad in [&b""[..], b"garbage", b"bplist00", &kept[..kept.len() / 2]] {
            assert!(unarchive(bad).is_none(), "{bad:?}");
        }
        for i in 0..kept.len() {
            let mut bad = kept.clone();
            bad[i] ^= 0xff;
            let _ = unarchive(&bad);
        }
        assert!(archive(&nsstring("text")).is_none());
        let text: Retained<AnyObject> = msg_send_id![
            class!(NSKeyedArchiver),
            archivedDataWithRootObject: &*nsstring("text"),
            requiringSecureCoding: Bool::YES,
            error: std::ptr::null_mut::<*mut AnyObject>()
        ];
        assert!(unarchive(&data_bytes(&text).unwrap()).is_none());
    }
}

#[test]
fn sites_are_told_a_safari_version() {
    assert_eq!(agent_suffix(Some("26.6.2")), "Version/26.6.2 Safari/605.1.15");
    for bad in [None, Some(""), Some("beta"), Some("26 (x)")] {
        assert_eq!(agent_suffix(bad), "Version/18.6 Safari/605.1.15");
    }
}

/// The Objective-C side that needs no window: registering a class checks
/// each method against its selector.
#[test]
fn the_classes_are_made_and_answer_their_selectors() {
    assert!(webkit());
    let (view, delegate) = (view_class().unwrap(), delegate_class().unwrap());
    assert!(view.responds_to(sel!(performKeyEquivalent:)));
    assert!(delegate.responds_to(sel!(webView:didFailProvisionalNavigation:withError:)));
    assert!(view.responds_to(sel!(willOpenMenu:withEvent:)));
    // A click on NyX takes the keys from the page with no word to NyX.
    let resigns = |class: &AnyClass| class.instance_method(sel!(resignFirstResponder)).unwrap().implementation() as usize;
    assert_ne!(resigns(view), resigns(view.superclass().unwrap()));
    assert!(delegate.responds_to(sel!(_webViewWebProcessDidBecomeUnresponsive:)));
    assert!(delegate.responds_to(sel!(_webViewWebProcessDidBecomeResponsive:)));
    assert!(delegate.responds_to(sel!(_webView:navigationDidFinishDocumentLoad:)));
    assert!(delegate.responds_to(sel!(_webView:printFrame:pdfFirstPageSize:completionHandler:)));
    assert!(delegate.responds_to(sel!(_webView:contextMenuDidCreateDownload:)));
    // The page's own Print and fullscreen buttons.
    let its = view.superclass().unwrap();
    for sel in [sel!(_printOperationWithPrintInfo:forFrame:), sel!(fullscreenState), sel!(closeAllMediaPresentationsWithCompletionHandler:), sel!(_setResourceLoadDelegate:)] {
        assert!(its.responds_to(sel), "{sel:?}");
    }
    assert!(its.responds_to(sel!(_networkRequestsInProgress)));
    assert!(delegate.responds_to(sel!(webView:resourceLoad:didReceiveResponse:)));
    assert!(delegate.responds_to(sel!(webView:resourceLoad:didSendRequest:)));
    assert!(delegate.responds_to(sel!(webView:resourceLoad:didCompleteWithError:response:)));
    let load = AnyClass::get("_WKResourceLoadInfo").unwrap();
    for sel in [sel!(resourceLoadID), sel!(resourceType), sel!(parentFrame)] {
        assert!(load.responds_to(sel), "{sel:?}");
    }
    assert!(delegate.responds_to(sel!(webView:navigationResponse:didBecomeDownload:)));
    assert!(delegate.responds_to(sel!(download:decideDestinationUsingResponse:suggestedFilename:completionHandler:)));
    assert!(delegate.responds_to(sel!(download:didReceiveAuthenticationChallenge:completionHandler:)));
    // Nothing is left to WebKit's own way, which is the Keychain.
    assert!(delegate.responds_to(sel!(webView:didReceiveAuthenticationChallenge:completionHandler:)));
    assert!(delegate.responds_to(sel!(_webCryptoMasterKeyForWebView:)));
    assert!(delegate.responds_to(sel!(_webCryptoMasterKeyForWebView:completionHandler:)));
    // WebKit has what an input method calls too, and takes the same.
    for sel in [sel!(setMarkedText:selectedRange:replacementRange:), sel!(unmarkText), sel!(insertText:replacementRange:)] {
        let (ours, its) = (view.instance_method(sel).unwrap(), view.superclass().unwrap().instance_method(sel).unwrap());
        assert_ne!(ours.implementation() as usize, its.implementation() as usize);
        assert_eq!(ours.arguments_count(), its.arguments_count());
        for i in 0..its.arguments_count() {
            assert_eq!(ours.argument_type(i).as_deref(), its.argument_type(i).as_deref(), "{sel:?} {i}");
        }
    }
    let store = store_delegate_class().unwrap();
    assert!(store.responds_to(sel!(webCryptoMasterKey:)));
    assert!(store.responds_to(sel!(didReceiveAuthenticationChallenge:completionHandler:)));
}

#[test]
fn an_error_says_what_was_thrown_and_where() {
    // SAFETY: Foundation's messages, with the types they declare.
    unsafe {
        let error = |key: &str, value: &AnyObject| -> Retained<AnyObject> {
            let info: Retained<AnyObject> = msg_send_id![class!(NSDictionary), dictionaryWithObject: value, forKey: &*nsstring(key)];
            msg_send_id![class!(NSError), errorWithDomain: &*nsstring("NSURLErrorDomain"), code: -1003isize, userInfo: &*info]
        };
        let thrown = error("WKJavaScriptExceptionMessage", &nsstring("ReferenceError: x"));
        assert_eq!(error_text(&thrown), "ReferenceError: x");
        assert_eq!(error_url(&thrown), None);
        let plain = error("NSLocalizedDescription", &nsstring("No such host"));
        assert_eq!(error_text(&plain), "No such host");
        let url: Retained<AnyObject> = msg_send_id![class!(NSURL), URLWithString: &*nsstring("https://gone.test/a")];
        assert_eq!(error_url(&error("NSErrorFailingURLKey", &url)).as_deref(), Some("https://gone.test/a"));
    }
}

#[test]
fn an_image_becomes_a_png() {
    // SAFETY: AppKit's messages, with the types they declare; drawing
    // nothing, the bitmap needs no window.
    unsafe {
        let alloc: Allocated<AnyObject> = msg_send_id![class!(NSImage), alloc];
        let gif = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff!\xf9\x04\x01\x00\x00\x00\x00,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x01D\x00;";
        let data: Retained<AnyObject> = msg_send_id![class!(NSData), dataWithBytes: gif.as_ptr().cast::<c_void>(), length: gif.len()];
        let image: Retained<AnyObject> = msg_send_id![alloc, initWithData: &*data];
        assert!(png_data(&image).unwrap().starts_with(b"\x89PNG\r\n"));
    }
}
