use super::*;

pub(super) fn window_size(grid: (usize, usize), m: CellMetrics) -> WindowSize {
    WindowSize::with_cells(grid.0 as u16, grid.1 as u16, m.cell_w as u16, m.cell_h as u16)
}

/// Inner window size in physical pixels whose content area holds exactly the
/// configured grid at these cell metrics.
pub(crate) fn window_px_for_grid(cfg: &Config, m: CellMetrics, scale: f32) -> (u32, u32) {
    let probe_side = 4000.0 * scale;
    let probe = ui::content_rect(probe_side, probe_side, scale);
    let pad = 2.0 * cfg.padding * scale;
    let w = f32::from(cfg.cols) * m.cell_w + pad + (probe_side - probe.w);
    let h = f32::from(cfg.rows) * m.cell_h + pad + (probe_side - probe.h);
    (w.ceil() as u32, h.ceil() as u32)
}

/// The size for a window that is to be `size` large, where there is `room` for one on
/// the screen. All in points.
pub(crate) fn size_within(size: (f64, f64), room: Option<(f64, f64)>) -> (f64, f64) {
    let room = room.unwrap_or((f64::INFINITY, f64::INFINITY));
    (size.0.min(room.0).max(MIN_WINDOW.0), size.1.min(room.1).max(MIN_WINDOW.1))
}

/// How much room there is for a new window, in points: on the screen where macOS opens
/// it, without the menu bar and the Dock.
pub(super) fn room_for_window() -> Option<(f64, f64)> {
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send, msg_send_id};
    // SAFETY: AppKit's messages with the types it declares, on the main thread.
    let screen: webview::Frame = unsafe {
        let screen: Option<Retained<AnyObject>> = msg_send_id![class!(NSScreen), mainScreen];
        msg_send![&screen?, visibleFrame]
    };
    Some((screen.w, screen.h)).filter(|(width, height)| *width > 0.0 && *height > 0.0)
}

/// Grid that fits `rect`, at least one cell.
pub(crate) fn grid_of(m: CellMetrics, rect: Rect) -> (usize, usize) {
    let (cols, lines) = m.grid(rect.w, rect.h);
    (cols.max(1), lines.max(1))
}

pub(super) fn set_icon(win: &mut Win, icon: CursorIcon) {
    if icon != win.icon {
        win.icon = icon;
        win.window.set_cursor(icon);
    }
}

/// Whether the person asked the system for less motion (Accessibility,
/// Display). AppKit keeps the answer: this reads it and no more.
pub(super) fn less_motion() -> bool {
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send, msg_send_id};

    // SAFETY: a documented property of NSWorkspace, which any thread may read.
    unsafe {
        let workspace: Retained<AnyObject> = msg_send_id![class!(NSWorkspace), sharedWorkspace];
        msg_send![&workspace, accessibilityDisplayShouldReduceMotion]
    }
}

/// Takes Cmd+Q away from the application menu's Quit item, so the key comes
/// to NyX like its other shortcuts. Quit stays in the menu; both ask before
/// ending a running program (`App::quit`).
pub(super) fn unbind_menu_quit() {
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, Sel};
    use objc2::{class, msg_send, msg_send_id, sel};

    // SAFETY: called on the main thread once the application has its menu;
    // these are plain NSMenu / NSMenuItem messages.
    unsafe {
        let app: Option<Retained<AnyObject>> = msg_send_id![class!(NSApplication), sharedApplication];
        let menu: Option<Retained<AnyObject>> = match &app {
            Some(app) => msg_send_id![app, mainMenu],
            None => None,
        };
        let Some(menu) = menu else {
            return;
        };
        let empty: Retained<AnyObject> = msg_send_id![class!(NSString), string];
        let count: isize = msg_send![&menu, numberOfItems];
        for i in 0..count {
            let item: Option<Retained<AnyObject>> = msg_send_id![&menu, itemAtIndex: i];
            let sub: Option<Retained<AnyObject>> = match &item {
                Some(item) => msg_send_id![item, submenu],
                None => None,
            };
            let Some(sub) = sub else {
                continue;
            };
            let items: isize = msg_send![&sub, numberOfItems];
            for j in 0..items {
                let entry: Option<Retained<AnyObject>> = msg_send_id![&sub, itemAtIndex: j];
                let Some(entry) = entry else {
                    continue;
                };
                let action: Option<Sel> = msg_send![&entry, action];
                if action == Some(sel!(terminate:)) {
                    let _: () = msg_send![&entry, setKeyEquivalent: &*empty];
                }
            }
        }
    }
}

/// The window's number (`NSWindow.windowNumber`): what the window server,
/// and other apps through it, know the window by. Not positive before the
/// window is first on screen. Call on the main thread.
fn window_number(window: &Window) -> Option<isize> {
    let window = content_view(window)?.window()?;
    // SAFETY: on the main thread, as the caller promises.
    Some(unsafe { window.windowNumber() })
}

/// The window's content view. Call on the main thread.
pub(super) fn content_view(window: &Window) -> Option<objc2::rc::Retained<objc2_app_kit::NSView>> {
    use objc2::rc::Retained;
    use objc2_app_kit::NSView;
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let Ok(RawWindowHandle::AppKit(handle)) = window.window_handle().map(|h| h.as_raw()) else {
        return None;
    };
    // SAFETY: winit hands out a valid NSView pointer, and we are on the main
    // thread, as the caller promises.
    unsafe { Retained::<NSView>::retain(handle.ns_view.as_ptr().cast()) }
}

/// The number a `tabs` request lists the window under: `None` until it has
/// been on screen.
pub(super) fn listed_number(window: &Window) -> Option<i64> {
    window_number(window).filter(|&n| n > 0).map(|n| n as i64)
}

/// Background blur radius of the window, in points: a layer of ours under the
/// content (see `backdrop`). Where that cannot be had, the window server's
/// blur: winit only offers it on/off (a fixed radius of 80), so this makes
/// the same private call with our radius.
pub(super) fn set_blur_radius(window: &Window, radius: f32) {
    use std::ffi::c_void;

    if content_view(window).is_some_and(|view| backdrop::set_radius(&view, radius)) {
        return;
    }

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn CGSMainConnectionID() -> *mut c_void;
        fn CGSSetWindowBackgroundBlurRadius(
            connection: *mut c_void,
            window_number: isize,
            radius: i64,
        ) -> i32;
    }

    let Some(number) = window_number(window) else {
        window.set_blur(radius > 0.0);
        return;
    };
    // SAFETY: the two CGS functions are the ones winit itself declares and
    // calls for `set_blur`, with the same argument types.
    let status =
        unsafe { CGSSetWindowBackgroundBlurRadius(CGSMainConnectionID(), number, radius.round() as i64) };
    if status != 0 {
        window.set_blur(radius > 0.0);
    }
}
