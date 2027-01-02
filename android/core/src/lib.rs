//! The phone's side of the remote, for NyX for Android to load.
//!
//! [`jni`] has the functions that Kotlin calls, [`calls`] what they do. Between
//! the two sides there are only strings, whole numbers and the bytes of a
//! picture: what is more is JSON. An answer is `{"ok":true,…}`, or `{"ok":false,"error":{"kind":"…"}}`
//! with a `text` beside the `kind` for some. Nothing panics into Java.

mod answer;
mod calls;
mod jni;
mod sessions;
mod taps;
mod whole;

#[cfg(test)]
mod tests;
