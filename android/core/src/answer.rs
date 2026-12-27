//! What every call gives back: JSON that says whether it worked.

use std::panic::{AssertUnwindSafe, catch_unwind};

use serde::Serialize;
use serde_json::{Value, json};

/// Why a call did not work, as `{"kind":"…"}` or `{"kind":"…","text":"…"}`.
pub(crate) struct Failure(Value);

impl Failure {
    /// One of the errors of `nyx-remote`, which are written like this already.
    pub(crate) fn of(error: &impl Serialize) -> Self {
        Self(serde_json::to_value(error).unwrap_or_else(|_| json!({ "kind": "other" })))
    }

    pub(crate) fn new(kind: &str, text: impl Into<String>) -> Self {
        Self(json!({ "kind": kind, "text": text.into() }))
    }

    /// The app sent something that is not as it should be.
    pub(crate) fn unreadable(what: &str, error: impl std::fmt::Display) -> Self {
        Self::new("other", format!("{what} cannot be read: {error}"))
    }
}

/// Do `work` and write down what came of it: the fields of the object it gives
/// beside `"ok":true`, or its failure. A panic is a failure too.
pub(crate) fn answer(work: impl FnOnce() -> Result<Value, Failure>) -> String {
    let outcome = catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| Err(Failure::new("other", "something went wrong inside the app")));
    let answer = match outcome {
        Ok(mut fields) => {
            fields["ok"] = Value::Bool(true);
            fields
        }
        Err(Failure(error)) => json!({ "ok": false, "error": error }),
    };
    answer.to_string()
}
