//! The single content-revision rule (TASK-285): a revision is the
//! lowercase SHA-256 hex digest of a payload's canonical bytes.
//! Every surface (filesystem store, scene/rig services, generator
//! receipts, SDK export verification) derives revisions through
//! this module only, so the same payload yields the same revision
//! from any caller and compare-and-swap checks never disagree
//! across surfaces because of divergent per-site reimplementations.
//!
//! ## Canonicalization per payload type
//!
//! - **Bytes** ([`revision_of_bytes`]): the payload bytes hashed
//!   exactly as given, no transformation. This is the rule for
//!   stored document bytes and generated artifact bytes: for byte
//!   payloads whitespace and key order *do* change the revision,
//!   because the bytes themselves are the payload.
//! - **JSON** ([`revision_of_json`], [`revision_of_json_value`]):
//!   compact JSON (no insignificant whitespace) with object keys
//!   sorted lexicographically, recursively, at every depth. Arrays
//!   keep their order; strings, booleans and null encode as
//!   `serde_json` encodes them. Numbers encode as the held value:
//!   `1` and `1.0` are different JSON numbers and hash differently.
//!   Two JSON payloads that differ only in whitespace or object
//!   key order therefore yield the same revision.
//!
//! ## Compatibility with previously computed revisions
//!
//! The byte rule and the untyped-JSON rule are byte-identical to
//! the per-site rules they replace (stored bytes were already
//! hashed raw; `serde_json::Value` objects already sorted keys
//! because `preserve_order` is disabled workspace-wide), so
//! persisted artifact receipts keep validating unchanged. Typed
//! aggregates (rig state, scene document, asset catalog) were
//! previously hashed in declaration field order and now hash in
//! sorted-key canonical JSON, so their revision *values* change;
//! verified at migration time that no typed-aggregate revision is
//! persisted in user data (the rig/document payloads carry no
//! revision field and semantic annotations live in memory), and
//! revision tokens are read-then-presented CAS values, so a token
//! minted by an older build fails safe as a revision conflict.

use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Revision of a byte payload: the lowercase SHA-256 hex digest
/// of `bytes`, exactly as given (see module docs).
pub fn revision_of_bytes(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// Revision of a JSON payload: the lowercase SHA-256 hex digest
/// of its canonical JSON encoding (compact, object keys sorted
/// recursively; see module docs). Works for typed aggregates and
/// for untyped [`Value`]s alike.
pub fn revision_of_json<T: Serialize>(payload: &T) -> String {
    let bytes = serde_json::to_vec(payload).unwrap_or_default();
    revision_of_bytes(&canonical_json_bytes(&bytes))
}

/// Revision of an already-parsed JSON [`Value`]: the lowercase
/// SHA-256 hex digest of its canonical encoding (compact, object
/// keys sorted recursively; see module docs).
pub fn revision_of_json_value(value: &Value) -> String {
    let bytes = serde_json::to_vec(&canonicalize(value)).unwrap_or_default();
    revision_of_bytes(&bytes)
}

/// Canonical JSON bytes for a serialized JSON text: parse, sort
/// object keys recursively, re-emit compact. Parsing preserves
/// number values, so re-emission keeps the original number
/// representations while normalizing key order and whitespace.
fn canonical_json_bytes(bytes: &[u8]) -> Vec<u8> {
    match serde_json::from_slice::<Value>(bytes) {
        Ok(value) => serde_json::to_vec(&canonicalize(&value)).unwrap_or_default(),
        Err(_) => bytes.to_vec(),
    }
}

/// Rebuild `value` with every object's keys sorted
/// lexicographically (byte order), recursively.
fn canonicalize(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut entries: Vec<(&String, &Value)> = map.iter().collect();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            let mut sorted = serde_json::Map::with_capacity(entries.len());
            for (key, item) in entries {
                sorted.insert(key.clone(), canonicalize(item));
            }
            Value::Object(sorted)
        }
        Value::Array(items) => Value::Array(items.iter().map(canonicalize).collect()),
        other => other.clone(),
    }
}
