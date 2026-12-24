//! Small helpers for calling macOS.

use std::ffi::{CStr, CString, c_char};

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send, msg_send_id};

#[link(name = "Foundation", kind = "framework")]
unsafe extern "C" {}

/// An NSString. What follows a NUL in `text` is left out.
pub fn nsstring(text: &str) -> Retained<AnyObject> {
    let bytes = text.as_bytes();
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    let text = CString::new(&bytes[..end]).expect("cut before the first NUL");
    // SAFETY: the text is NUL-terminated UTF-8, and NSString copies it.
    unsafe { msg_send_id![class!(NSString), stringWithUTF8String: text.as_ptr()] }
}

/// The text of an NSString; empty for nil.
///
/// # Safety
/// `text` must be nil or point to an NSString.
pub unsafe fn text_of(text: *mut AnyObject) -> String {
    if text.is_null() {
        return String::new();
    }
    // SAFETY: an NSString, as the caller promises; the bytes are copied
    // before the string can go away.
    unsafe {
        let c: *const c_char = msg_send![text, UTF8String];
        if c.is_null() {
            return String::new();
        }
        CStr::from_ptr(c).to_string_lossy().into_owned()
    }
}

/// What an NSError says, with its domain and number; empty for nil.
///
/// # Safety
/// `error` must be nil or point to an NSError.
pub unsafe fn error_text(error: *mut AnyObject) -> String {
    if error.is_null() {
        return String::new();
    }
    // SAFETY: an NSError, as the caller promises; both strings are its own.
    unsafe {
        let said: *mut AnyObject = msg_send![error, localizedDescription];
        let domain: *mut AnyObject = msg_send![error, domain];
        let code: isize = msg_send![error, code];
        format!("{} ({} {code})", text_of(said), text_of(domain))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2::rc::autoreleasepool;

    #[test]
    fn text_goes_there_and_back() {
        autoreleasepool(|_| {
            let back = |text: &str| {
                let string = nsstring(text);
                // SAFETY: an NSString made just now.
                unsafe { text_of(Retained::as_ptr(&string).cast_mut()) }
            };
            assert_eq!(back("chạy cargo test"), "chạy cargo test");
            assert_eq!(back("a\0b"), "a");
        });
    }

    #[test]
    fn nil_is_empty() {
        // SAFETY: nil is allowed.
        unsafe {
            assert_eq!(text_of(std::ptr::null_mut()), "");
            assert_eq!(error_text(std::ptr::null_mut()), "");
        }
    }
}
