//! The microphone, through `AVAudioEngine`.

use std::cell::Cell;
use std::ptr;

use block2::RcBlock;
use objc2::rc::autoreleasepool;
use objc2::runtime::{AnyObject, Bool};
use objc2::{class, msg_send};

use crate::audio;
use crate::engine::Engine;
use crate::objc::nsstring;
use crate::source::{Feed, Source};

/// `AVMediaTypeAudio`.
const AUDIO: &str = "soun";
/// `AVAuthorizationStatusNotDetermined` and `AVAuthorizationStatusAuthorized`.
const NOT_DETERMINED: isize = 0;
const AUTHORIZED: isize = 3;
/// `AVAudioPCMFormatFloat32`.
const FLOAT32: usize = 1;

/// The Mac's current input device.
#[derive(Default)]
pub struct Mic {
    running: Option<Engine>,
}

impl Source for Mic {
    fn allowed(&self) -> Option<bool> {
        // SAFETY: a class message with an NSString; the answer is an NSInteger.
        let status: isize = autoreleasepool(|_| unsafe {
            msg_send![class!(AVCaptureDevice), authorizationStatusForMediaType: &*nsstring(AUDIO)]
        });
        match status {
            NOT_DETERMINED => None,
            status => Some(status == AUTHORIZED),
        }
    }

    fn ask(&self, answer: Box<dyn Fn(bool) + Send>) {
        let done = RcBlock::new(move |granted: Bool| answer(granted.as_bool()));
        // SAFETY: macOS copies the block and calls it once, on any thread;
        // what it holds is `Send`.
        autoreleasepool(|_| unsafe {
            let _: () = msg_send![
                class!(AVCaptureDevice),
                requestAccessForMediaType: &*nsstring(AUDIO),
                completionHandler: &*done
            ];
        });
    }

    fn start(&mut self, feed: Feed) -> Result<u32, String> {
        self.stop();
        let (engine, format) = Engine::new()?;
        // This is what the input has when there is no microphone.
        if format.rate < 1.0 || format.channels == 0 {
            return Err("no microphone was found".into());
        }
        if format.kind != FLOAT32 {
            return Err(format!("the microphone has an unknown sample format ({})", format.kind));
        }
        let channel = Cell::new(0);
        let tap = RcBlock::new(move |buffer: *mut AnyObject, _when: *mut AnyObject| {
            // SAFETY: the engine passes an AVAudioPCMBuffer, which is ours
            // until the block returns.
            let read = unsafe { samples_of(buffer, channel.get()) };
            if let Some((samples, rate, loudest)) = read {
                channel.set(loudest);
                feed.push_at(samples, rate);
            }
        });
        // A tenth of a second. macOS takes it as a wish and may hand over
        // more or less at a time.
        let frames = (format.rate / 10.0) as u32;
        let start = engine.start(frames, &tap);
        start.map_err(|why| format!("the microphone did not start: {why}"))?;
        self.running = Some(engine);
        Ok(format.rate.round() as u32)
    }

    fn stop(&mut self) {
        self.running = None;
    }
}

/// The loudest channel of an AVAudioPCMBuffer, its sample rate, and which
/// channel that is; `last` is the one before. `None` when it is empty. The
/// rate is the buffer's own: a device that changes while it is started can
/// have another one than the format that was read before.
///
/// # Safety
/// `buffer` must be an AVAudioPCMBuffer.
unsafe fn samples_of(buffer: *mut AnyObject, last: usize) -> Option<(Vec<i16>, u32, usize)> {
    // SAFETY: as the caller promises; these only read, and raise nothing.
    // `floatChannelData` is nil for other samples than floats. It has a
    // pointer for each channel, and each leads to `frameLength` samples,
    // `stride` apart, also when the channels are interleaved.
    unsafe {
        let format: *mut AnyObject = msg_send![buffer, format];
        let rate: f64 = msg_send![format, sampleRate];
        let channels: u32 = msg_send![format, channelCount];
        let frames: u32 = msg_send![buffer, frameLength];
        let stride: usize = msg_send![buffer, stride];
        let data: *const ptr::NonNull<f32> = msg_send![buffer, floatChannelData];
        if data.is_null() || frames == 0 || channels == 0 || rate < 1.0 {
            return None;
        }
        let data = std::slice::from_raw_parts(data, channels as usize);
        let samples = |channel: usize| {
            let start = data[channel].as_ptr();
            (0..frames as usize).map(move |i| *start.add(i * stride))
        };
        let energies: Vec<f32> =
            (0..data.len()).map(|channel| samples(channel).map(|s| s * s).sum()).collect();
        let channel = audio::loudest(&energies, last);
        Some((samples(channel).map(audio::to_16_bits).collect(), rate.round() as u32, channel))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2::msg_send_id;
    use objc2::rc::{Allocated, Retained};

    /// A buffer like the ones the engine hands over, without an engine.
    #[test]
    fn the_loudest_channel_of_a_buffer_is_read() {
        for interleaved in [false, true] {
            // SAFETY: the messages and types AVFAudio declares; three frames
            // of two channels are written within the capacity asked for.
            let (samples, rate, channel) = autoreleasepool(|_| unsafe {
                let format: Allocated<AnyObject> = msg_send_id![class!(AVAudioFormat), alloc];
                let format: Retained<AnyObject> = msg_send_id![
                    format,
                    initWithCommonFormat: FLOAT32,
                    sampleRate: 48000.0f64,
                    channels: 2u32,
                    interleaved: Bool::new(interleaved)
                ];
                let buffer: Allocated<AnyObject> = msg_send_id![class!(AVAudioPCMBuffer), alloc];
                let buffer: Retained<AnyObject> =
                    msg_send_id![buffer, initWithPCMFormat: &*format, frameCapacity: 8u32];
                let _: () = msg_send![&buffer, setFrameLength: 3u32];
                let stride: usize = msg_send![&buffer, stride];
                let data: *const ptr::NonNull<f32> = msg_send![&buffer, floatChannelData];
                for frame in 0..3 {
                    for channel in 0..2 {
                        let at = (*data.add(channel)).as_ptr().add(frame * stride);
                        *at = if channel == 1 { frame as f32 / 2.0 } else { 0.0 };
                    }
                }
                samples_of(Retained::as_ptr(&buffer).cast_mut(), 0).unwrap()
            });
            assert_eq!((rate, channel), (48000, 1));
            assert_eq!(samples, [0, 16384, 32767], "interleaved: {interleaved}");
        }
    }
}
