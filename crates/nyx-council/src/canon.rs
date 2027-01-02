//! The one way in which a thing is written before it is hashed: the same bytes
//! on every machine, whatever the order, the Unicode form or the language.

use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::ids::Hash;
use crate::nfc::nfc;

/// The number of this form. It is in each plan, so that another form can never
/// be taken for the same content.
pub const FORM: u32 = 1;

/// JSON with sorted keys, text in form NFC and no spaces.
pub fn canonical(value: &Value) -> String {
    let mut out = String::new();
    write(value, &mut out);
    out
}

fn write(value: &Value, out: &mut String) {
    match value {
        Value::String(text) => out.push_str(&Value::String(nfc(text)).to_string()),
        Value::Array(all) => {
            out.push('[');
            for (i, one) in all.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write(one, out);
            }
            out.push(']');
        }
        Value::Object(map) => {
            let mut keys: Vec<(String, &Value)> = map.iter().map(|(k, v)| (nfc(k), v)).collect();
            keys.sort_by(|a, b| a.0.cmp(&b.0));
            out.push('{');
            for (i, (key, one)) in keys.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&Value::String(key).to_string());
                out.push(':');
                write(one, out);
            }
            out.push('}');
        }
        other => out.push_str(&other.to_string()),
    }
}

/// The SHA-256 of the canonical form.
pub fn hash(thing: &impl Serialize) -> Hash {
    // Only types of this crate come here, and all of them can be written.
    let value = serde_json::to_value(thing).unwrap_or(Value::Null);
    hash_text(&canonical(&value))
}

pub fn hash_text(text: &str) -> Hash {
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(text.as_bytes()) {
        for half in [byte >> 4, byte & 15] {
            hex.push(char::from_digit(half.into(), 16).unwrap_or('0'));
        }
    }
    Hash(hex)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn order_of_keys_and_unicode_form_do_not_count() {
        let one = json!({"b": ["Vie\u{323}\u{302}t"], "a": {"y": 1, "x": null}});
        let two = json!({"a": {"x": null, "y": 1}, "b": ["Việt"]});
        assert_eq!(canonical(&one), "{\"a\":{\"x\":null,\"y\":1},\"b\":[\"Việt\"]}");
        assert_eq!(hash(&one), hash(&two));
        assert_ne!(hash(&json!(["a", "b"])), hash(&json!(["b", "a"])));
    }

    #[test]
    fn the_hash_is_sha256() {
        let empty = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        assert_eq!(hash_text("").as_str(), empty);
    }
}
