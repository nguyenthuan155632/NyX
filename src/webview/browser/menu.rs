//! The menu of a page.

use super::*;

/// A row of the menu WebKit made: its identifier, or a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Row<'a> {
    Item(&'a str),
    Line,
}

/// A row of the menu shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Slot {
    /// WebKit's, by its place.
    Kept(usize),
    /// WebKit's Open Link in New Window under NyX's name: what it asks for
    /// is an `Event::NewTab`.
    AsTab(usize),
    /// WebKit's Download Image under the name other browsers have for it.
    Save(usize),
    Own(MenuItem),
    Line,
}

/// The identifiers of WebKit's menu entries all start so.
pub(super) const MENU_PREFIX: &str = "WKMenuItemIdentifier";
const SAVE_IMAGE: &str = "Save Image";

/// The page's menu: WebKit's without the entries that open windows or save a
/// video, and NyX's. Those that save an image or what a link leads to start a
/// download (see `chosen_download`). `under`: the link that was clicked, `None`
/// when it is not known whether there is one.
pub(super) fn page_menu(rows: &[Row], under: Option<Option<&str>>) -> Vec<Slot> {
    let to_web = under.flatten().is_some_and(|url| matches!(url_scheme(url).as_str(), "http" | "https"));
    let mut slots = Vec::new();
    let mut inspect = Slot::Own(MenuItem::InspectElement);
    // One line between entries, none at the top.
    let line = |slots: &mut Vec<Slot>| {
        if !matches!(slots.last(), None | Some(Slot::Line)) {
            slots.push(Slot::Line);
        }
    };
    for (i, row) in rows.iter().enumerate() {
        let Row::Item(id) = row else {
            line(&mut slots);
            continue;
        };
        match id.strip_prefix(MENU_PREFIX).unwrap_or_default() {
            "OpenLinkInNewWindow" if under.is_none() => slots.push(Slot::AsTab(i)),
            "OpenLinkInNewWindow" if to_web => slots.push(Slot::Own(MenuItem::OpenLinkInNewTab)),
            "OpenLinkInNewWindow" | "OpenImageInNewWindow" | "OpenMediaInNewWindow" | "OpenFrameInNewWindow" => {}
            "DownloadImage" => slots.push(Slot::Save(i)),
            "DownloadLinkedFile" if under.is_none() || to_web => slots.push(Slot::Kept(i)),
            "DownloadLinkedFile" | "DownloadMedia" => {}
            // WebKit's own goes to the very element.
            "InspectElement" => inspect = Slot::Kept(i),
            _ => slots.push(Slot::Kept(i)),
        }
    }
    if to_web && !slots.contains(&Slot::Own(MenuItem::OpenLinkInNewTab)) {
        slots.insert(0, Slot::Own(MenuItem::OpenLinkInNewTab));
    }
    line(&mut slots);
    slots.extend([MenuItem::CopyAddress, MenuItem::Print, MenuItem::ViewSource].map(Slot::Own));
    slots.push(inspect);
    slots
}

impl MenuItem {
    /// Each in its place: the entry's tag is that place.
    pub(super) const ALL: [MenuItem; 5] =
        [MenuItem::OpenLinkInNewTab, MenuItem::CopyAddress, MenuItem::Print, MenuItem::ViewSource, MenuItem::InspectElement];

    pub(super) fn title(self) -> &'static str {
        match self {
            MenuItem::OpenLinkInNewTab => "Open Link in New Tab",
            MenuItem::CopyAddress => "Copy Address",
            MenuItem::Print => "Print\u{2026}",
            MenuItem::ViewSource => "View Source",
            MenuItem::InspectElement => "Inspect Element",
        }
    }
}

pub(super) extern "C" fn right_mouse_down(this: &AnyObject, _sel: Sel, event: *mut AnyObject) {
    clicked(this);
    // SAFETY: as in `mouse_down`.
    unsafe {
        if let Some(superclass) = AnyClass::get("WKWebView") {
            let _: () = msg_send![super(this, superclass), rightMouseDown: event];
        }
    }
}

/// AppKit is about to show the menu WebKit made for the page: what of it
/// stays is put back in, with NyX's entries (see `page_menu`).
pub(super) extern "C" fn will_open_menu(this: &AnyObject, _sel: Sel, menu: *mut AnyObject, event: *mut AnyObject) {
    // SAFETY: AppKit passes an NSMenu and the NSEvent that opens it; the
    // superclass is as in `mouse_down`. The items are held while they are
    // out of the menu.
    unsafe {
        if let Some(superclass) = AnyClass::get("WKWebView") {
            let _: () = msg_send![super(this, superclass), willOpenMenu: menu, withEvent: event];
        }
        let Some((pane, under)) = entry(this, |e| (e.pane, e.under.take())) else {
            return;
        };
        let (Some(menu), Some(target)) = (menu.as_ref(), delegate()) else {
            return;
        };
        let count: isize = msg_send![menu, numberOfItems];
        let items: Vec<Retained<AnyObject>> = (0..count).map(|i| msg_send_id![menu, itemAtIndex: i]).collect();
        let name = |item: &Retained<AnyObject>| {
            let line: bool = msg_send![item, isSeparatorItem];
            let id: Option<Retained<AnyObject>> = msg_send_id![item, identifier];
            (!line).then(|| id.and_then(|id| ns_text(&id)).unwrap_or_default())
        };
        let names: Vec<Option<String>> = items.iter().map(name).collect();
        // Another menu than a page's, such as a list to choose from.
        if !names.iter().flatten().any(|n| n.starts_with(MENU_PREFIX)) {
            return;
        }
        let rows: Vec<Row> = names.iter().map(|n| n.as_deref().map_or(Row::Line, Row::Item)).collect();
        let slots = page_menu(&rows, under.as_ref().map(Option::as_deref));
        let _: () = msg_send![menu, removeAllItems];
        for slot in slots {
            let item = match slot {
                Slot::Kept(i) => items[i].clone(),
                Slot::AsTab(i) => {
                    let _: () = msg_send![&items[i], setTitle: &*nsstring(MenuItem::OpenLinkInNewTab.title())];
                    items[i].clone()
                }
                Slot::Save(i) => {
                    let _: () = msg_send![&items[i], setTitle: &*nsstring(SAVE_IMAGE)];
                    items[i].clone()
                }
                Slot::Line => msg_send_id![class!(NSMenuItem), separatorItem],
                Slot::Own(own) => {
                    let alloc: Allocated<AnyObject> = msg_send_id![class!(NSMenuItem), alloc];
                    let item: Retained<AnyObject> = msg_send_id![
                        alloc,
                        initWithTitle: &*nsstring(own.title()),
                        action: sel!(nyxPageMenu:),
                        keyEquivalent: &*nsstring("")
                    ];
                    let _: () = msg_send![&item, setTarget: &*target];
                    let _: () = msg_send![&item, setTag: own as isize];
                    item
                }
            };
            let _: () = msg_send![menu, addItem: &*item];
        }
        MENU.with(|m| *m.borrow_mut() = Some((pane, under.flatten())));
    }
}

/// An entry of NyX's was chosen in the menu opened last.
pub(super) extern "C" fn menu_chosen(_this: &AnyObject, _sel: Sel, item: *mut AnyObject) {
    // SAFETY: AppKit passes the NSMenuItem.
    let tag: isize = unsafe { msg_send![item, tag] };
    let item = usize::try_from(tag).ok().and_then(|tag| MenuItem::ALL.get(tag).copied());
    if let (Some(item), Some((pane, link))) = (item, MENU.with(|m| m.borrow_mut().take())) {
        push(Event::Menu { pane, item, link: link.filter(|_| item == MenuItem::OpenLinkInNewTab) });
    }
}

/// WebKit's own way to say what a menu is opened on: the link is noted for
/// `will_open_menu`, which comes next, and the menu stays as it is.
pub(super) extern "C" fn menu_for(
    _this: &AnyObject,
    _sel: Sel,
    view: *mut AnyObject,
    menu: *mut AnyObject,
    element: *mut AnyObject,
    _info: *mut AnyObject,
    done: *mut KeyDone,
) {
    // SAFETY: WebKit passes a _WKContextMenuElementInfo and a handler to be
    // called once with an NSMenu. Its classes are its own: each message is
    // asked for first.
    unsafe {
        let get = |from: *const AnyObject, sel: Sel| -> Option<*const AnyObject> {
            let known: bool = !from.is_null() && msg_send![from, respondsToSelector: sel];
            known.then(|| forwarded(from, sel))
        };
        let under = get(element, sel!(hitTestResult)).and_then(|hit| get(hit, sel!(absoluteLinkURL)));
        let under = under.map(|url| url_parts(url.cast_mut()).map(|(text, _)| text));
        entry(view, |e| e.under = under);
        if let Some(done) = done.as_ref() {
            done.call((menu,));
        }
    }
}
