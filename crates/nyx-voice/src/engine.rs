//! An `AVAudioEngine` that listens. The calls that can raise an exception are
//! in `engine.m`.

use std::ffi::{CStr, c_char, c_void};
use std::ptr;

use block2::Block;
use objc2::runtime::AnyObject;

#[link(name = "AVFoundation", kind = "framework")]
unsafe extern "C" {}

unsafe extern "C" {
    fn nyx_voice_engine_new(
        made: *mut *mut AnyObject,
        rate: *mut f64,
        channels: *mut u32,
        kind: *mut usize,
    ) -> *mut c_char;
    fn nyx_voice_engine_start(
        engine: *mut AnyObject,
        frames: u32,
        tap: *const c_void,
    ) -> *mut c_char;
    fn nyx_voice_engine_stop(engine: *mut AnyObject);
}

/// Gets an AVAudioPCMBuffer and an AVAudioTime.
pub type Tap = Block<dyn Fn(*mut AnyObject, *mut AnyObject)>;

/// The format of the input device.
#[derive(Clone, Copy, Debug, Default)]
pub struct Format {
    pub rate: f64,
    pub channels: u32,
    /// An `AVAudioCommonFormat`.
    pub kind: usize,
}

/// Dropping it stops it.
pub struct Engine(*mut AnyObject);

impl Engine {
    pub fn new() -> Result<(Engine, Format), String> {
        let mut engine = ptr::null_mut();
        let mut format = Format::default();
        // SAFETY: all four lead to variables of the right type.
        unsafe {
            result(nyx_voice_engine_new(
                &mut engine,
                &mut format.rate,
                &mut format.channels,
                &mut format.kind,
            ))?;
        }
        Ok((Engine(engine), format))
    }

    /// Starts to call `tap`, about every `frames` samples.
    pub fn start(&self, frames: u32, tap: &Tap) -> Result<(), String> {
        // SAFETY: the engine is ours until dropped, and it copies the block,
        // whose two arguments are objects.
        unsafe { result(nyx_voice_engine_start(self.0, frames, ptr::from_ref(tap).cast())) }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        // SAFETY: the engine is ours, and not used after this.
        unsafe { nyx_voice_engine_stop(self.0) }
    }
}

/// # Safety
/// `error` must be NULL or text from malloc that nobody else uses.
unsafe fn result(error: *mut c_char) -> Result<(), String> {
    if error.is_null() {
        return Ok(());
    }
    // SAFETY: as the caller promises.
    unsafe {
        let text = CStr::from_ptr(error).to_string_lossy().into_owned();
        libc::free(error.cast());
        Err(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::{class, msg_send_id};

    /// An object that is no engine raises an exception for every call, as an
    /// engine does whose device is gone. Needs no microphone.
    #[test]
    fn an_exception_becomes_an_error() {
        // SAFETY: a plain new object, which the engine takes over.
        let object: Retained<AnyObject> = unsafe { msg_send_id![class!(NSObject), new] };
        let engine = Engine(Retained::into_raw(object));
        let tap = RcBlock::new(|_: *mut AnyObject, _: *mut AnyObject| {});
        let error = engine.start(4800, &tap).unwrap_err();
        assert!(error.starts_with("NSInvalidArgumentException: "), "{error}");
        // Nothing gets out of the way it ends either.
        drop(engine);
    }
}
