//! The stores of cookies and site data, and the content rules.

use super::*;

/// The kinds of data to remove, of `all` a store can have. What a page keeps
/// in a cache of its own goes with its data, not with the browser's cache.
/// What Screen Time counted is not NyX's to clear.
pub(super) fn data_types(all: Vec<String>, site: bool, cache: bool) -> Vec<String> {
    let wanted = |kind: &String| match kind.as_str() {
        "WKWebsiteDataTypeScreenTime" => false,
        "WKWebsiteDataTypeDiskCache" | "WKWebsiteDataTypeMemoryCache" | "WKWebsiteDataTypeOfflineWebApplicationCache" => cache,
        _ => site,
    };
    all.into_iter().filter(wanted).collect()
}

/// The part Safari adds to the user agent WKWebView has: without it some
/// sites take the view for an old browser.
pub(super) fn agent_suffix(version: Option<&str>) -> String {
    let good = |v: &&str| v.starts_with(|c: char| c.is_ascii_digit()) && v.chars().all(|c| c.is_ascii_digit() || c == '.');
    format!("Version/{} Safari/605.1.15", version.filter(good).unwrap_or(SAFARI))
}

/// The version of the Safari installed.
pub(super) fn safari_version() -> Option<String> {
    // SAFETY: Foundation's messages; both may answer nil.
    unsafe {
        let bundle: Option<Retained<AnyObject>> = msg_send_id![class!(NSBundle), bundleWithPath: &*nsstring("/Applications/Safari.app")];
        let version: Option<Retained<AnyObject>> =
            msg_send_id![&bundle?, objectForInfoDictionaryKey: &*nsstring("CFBundleShortVersionString")];
        ns_text(&*version?)
    }
}

/// WebKit's store for `store`, with NyX's answers for what it asks.
pub(super) fn data_store(store: &Store) -> Option<Retained<AnyObject>> {
    let store = match store {
        Store::Of(profile) => find_store(*profile)?,
        Store::Apart(apart) => apart.webkit(|| new_in_memory(AnyClass::get("WKWebsiteDataStore")?))?,
    };
    // SAFETY: on the main thread; WebKit's own message, asked for first. The
    // store does not hold its delegate, which is kept for good.
    unsafe {
        let known: bool = msg_send![&store, respondsToSelector: sel!(set_delegate:)];
        if known && let Some(delegate) = store_delegate() {
            let _: () = msg_send![&store, set_delegate: &*delegate];
        }
    }
    Some(store)
}

/// The store a profile's cookies and logins are in.
fn find_store(profile: Profile) -> Option<Retained<AnyObject>> {
    let class = AnyClass::get("WKWebsiteDataStore")?;
    // SAFETY: on the main thread; class methods of WKWebsiteDataStore, the
    // one that is not in every macOS (14 and later) asked for first.
    unsafe {
        match profile {
            Profile::Person => return msg_send_id![class, defaultDataStore],
            Profile::Private => return in_memory(&PRIVATE, class),
            Profile::Agent => {}
        }
        let known: bool = msg_send![class, respondsToSelector: sel!(dataStoreForIdentifier:)];
        if known {
            let alloc: Allocated<AnyObject> = msg_send_id![class!(NSUUID), alloc];
            let id: Option<Retained<AnyObject>> = msg_send_id![alloc, initWithUUIDString: &*nsstring(AGENT_STORE)];
            // A nil identifier would raise.
            if let Some(id) = id {
                let store: Option<Retained<AnyObject>> = msg_send_id![class, dataStoreForIdentifier: &*id];
                if store.is_some() {
                    return store;
                }
            }
        }
        in_memory(&AGENTS, class)
    }
}

/// The store in `kept`, one that writes nothing down; made when there is
/// none.
fn in_memory(kept: &'static Kept, class: &AnyClass) -> Option<Retained<AnyObject>> {
    if let Some(store) = kept.with(|k| k.borrow().clone()) {
        return Some(store);
    }
    let made = new_in_memory(class);
    kept.with(|k| k.borrow_mut().clone_from(&made));
    made
}

/// One more store that writes nothing down, empty.
fn new_in_memory(class: &AnyClass) -> Option<Retained<AnyObject>> {
    // SAFETY: on the main thread; a class method of WKWebsiteDataStore.
    unsafe { msg_send_id![class, nonPersistentDataStore] }
}

/// Whether a page can be opened, or why not.
pub fn ready() -> Result<(), String> {
    if webkit() { Ok(()) } else { Err("WebKit cannot be had on this Mac".into()) }
}

/// Whether a page can have a store of its own (see `Store::Apart`), or why not.
pub fn can_be_apart() -> Result<(), String> {
    ready()?;
    // SAFETY: WebKit's class is asked whether it has the message.
    let known = AnyClass::get("WKWebsiteDataStore").is_some_and(|class| unsafe { msg_send![class, respondsToSelector: sel!(nonPersistentDataStore)] });
    if known { Ok(()) } else { Err("this WebKit has no stores in memory".into()) }
}

/// Lets the private store go once no private view is left.
pub(super) fn sweep_private() {
    if PRIVATE_VIEWS.get() == 0 {
        let store = PRIVATE.with(|p| p.borrow_mut().take());
        drop(store);
    }
}

/// Removes what `profile`'s store has: cookies and all that sites keep, the
/// cache, or both. Pages that are open keep what they hold in memory.
pub fn clear_data(profile: Profile, cookies_and_site_data: bool, cache: bool) {
    let none_private = profile == Profile::Private && PRIVATE.with(|p| p.borrow().is_none());
    if none_private || !webkit() {
        return;
    }
    let (Some(store), Some(class)) = (data_store(&Store::Of(profile)), AnyClass::get("WKWebsiteDataStore")) else {
        return;
    };
    // SAFETY: on the main thread; WebKit's and Foundation's messages. The
    // types are a set of strings, and WebKit copies the block, which takes
    // nothing.
    unsafe {
        let all: Retained<AnyObject> = msg_send_id![class, allWebsiteDataTypes];
        let all: Retained<AnyObject> = msg_send_id![&all, allObjects];
        let count: usize = msg_send![&all, count];
        let all = (0..count).filter_map(|i| {
            let kind: Retained<AnyObject> = msg_send_id![&all, objectAtIndex: i];
            ns_text(&kind)
        });
        let types: Retained<AnyObject> = msg_send_id![class!(NSMutableSet), set];
        for kind in data_types(all.collect(), cookies_and_site_data, cache) {
            let _: () = msg_send![&types, addObject: &*nsstring(&kind)];
        }
        let since: Retained<AnyObject> = msg_send_id![class!(NSDate), distantPast];
        // WebKit takes no nil for it.
        let done = RcBlock::new(|| {});
        let _: () = msg_send![&store, removeDataOfTypes: &*types, modifiedSince: &*since, completionHandler: &*done];
    }
}

fn rules_store() -> Option<Retained<AnyObject>> {
    // SAFETY: a class method of WKContentRuleListStore, on the main thread.
    unsafe { msg_send_id![AnyClass::get("WKContentRuleListStore")?, defaultStore] }
}

fn no_rules(identifier: &str, why: &str) {
    push(Event::RulesReady { identifier: identifier.to_string(), result: Err(why.to_string()) });
}

/// Gets the content rules `json` ready, from what WebKit compiled earlier
/// under `identifier` when it has that: other rules need another identifier.
/// `Event::RulesReady` follows. The views that asked for rules (see
/// `Browser::rules`) have these from then on, in place of the ones before.
pub fn rules_compile(identifier: &str, json: &str) {
    if !webkit() {
        return no_rules(identifier, "WebKit cannot be had");
    }
    let Some(store) = rules_store() else {
        return no_rules(identifier, "WebKit has no place for content rules");
    };
    let (name, json, to) = (identifier.to_string(), json.to_string(), store.clone());
    let found = RcBlock::new(move |list: *mut AnyObject, _error: *mut AnyObject| {
        // SAFETY: WebKit passes a WKContentRuleList or nil.
        match unsafe { Retained::retain(list) } {
            Some(list) => use_rules(&name, list),
            None => compile(&to, &name, &json),
        }
    });
    // SAFETY: on the main thread, where WebKit calls back; it copies the
    // block, whose two arguments are objects.
    unsafe {
        let _: () = msg_send![&store, lookUpContentRuleListForIdentifier: &*nsstring(identifier), completionHandler: &*found];
    }
}

fn compile(store: &AnyObject, identifier: &str, json: &str) {
    let name = identifier.to_string();
    let made = RcBlock::new(move |list: *mut AnyObject, error: *mut AnyObject| {
        // SAFETY: WebKit passes the list or an NSError, the other nil.
        unsafe {
            match Retained::retain(list) {
                Some(list) => use_rules(&name, list),
                None => no_rules(&name, &error.as_ref().map(|e| rules_error(e)).unwrap_or_default()),
            }
        }
    });
    // SAFETY: as in `rules_compile`.
    unsafe {
        let _: () = msg_send![
            store,
            compileContentRuleListForIdentifier: &*nsstring(identifier),
            encodedContentRuleList: &*nsstring(json),
            completionHandler: &*made
        ];
    }
}

/// Why rules did not compile. WebKit leaves its words for it where a help
/// anchor would be; the error's own text is only a number.
unsafe fn rules_error(error: &AnyObject) -> String {
    // SAFETY: the caller passes an NSError; what is there is read as text
    // only when it is.
    unsafe {
        let why: Option<Retained<AnyObject>> = msg_send_id![error, helpAnchor];
        why.and_then(|why| ns_text(&why)).filter(|why| !why.is_empty()).unwrap_or_else(|| error_text(error))
    }
}

/// Gives `list` to the views that want rules, in place of the one before.
fn use_rules(identifier: &str, list: Retained<AnyObject>) {
    let old = RULES.with(|r| r.borrow_mut().replace(list.clone()));
    let views: Vec<usize> = VIEWS.with(|v| v.borrow().iter().filter(|(_, e)| e.rules).map(|(&view, _)| view).collect());
    for view in views {
        // SAFETY: a view in `VIEWS` is alive; this is the main thread.
        if let Some(view) = unsafe { (view as *const AnyObject).as_ref() } {
            if let Some(old) = &old {
                give_rules(view, old, false);
            }
            give_rules(view, &list, true);
        }
    }
    push(Event::RulesReady { identifier: identifier.to_string(), result: Ok(()) });
}

pub(super) fn give_rules(view: &AnyObject, list: &AnyObject, on: bool) {
    // SAFETY: on the main thread; `view` is a WKWebView, whose configuration
    // is a copy with the same controller, and `list` a WKContentRuleList.
    unsafe {
        let config: Retained<AnyObject> = msg_send_id![view, configuration];
        let controller: Retained<AnyObject> = msg_send_id![&config, userContentController];
        if on {
            let _: () = msg_send![&controller, addContentRuleList: list];
        } else {
            let _: () = msg_send![&controller, removeContentRuleList: list];
        }
    }
}
