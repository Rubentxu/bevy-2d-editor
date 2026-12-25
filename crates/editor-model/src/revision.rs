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

use std::io::Write;

use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Revision of a byte payload: the lowercase SHA-256 hex digest
/// of `bytes`, exactly as given (see module docs).
pub fn revision_of_bytes(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// Fallible revision of a JSON payload: propagates any
/// serialization error instead of hashing a fallback. Prefer
/// this entry point where the caller has an error channel.
pub fn try_revision_of_json<T: Serialize>(payload: &T) -> Result<String, serde_json::Error> {
    let bytes = serde_json::to_vec(payload)?;
    // `to_vec` output is valid JSON text by construction, so the
    // parse only fails if a custom `Serialize` impl emitted bytes
    // that are not JSON — still propagated, never defaulted.
    // The serialize-then-parse round trip is deliberate (TASK-397):
    // `serde_json::to_value` is NOT equivalent, because its Value
    // serializer widens `f32` to `f64` (0.8f32 encodes as
    // "0.800000011920929", not "0.8"), which would change the
    // revision of every aggregate carrying f32 fields (rig state).
    // Canonical bytes are then streamed into the hasher by
    // `try_revision_of_json_value`, without cloning the payload.
    let value: Value = serde_json::from_slice(&bytes)?;
    try_revision_of_json_value(&value)
}

/// Revision of a JSON payload: the lowercase SHA-256 hex digest
/// of its canonical JSON encoding (compact, object keys sorted
/// recursively; see module docs). Works for typed aggregates and
/// for untyped [`Value`]s alike.
///
/// On serialization failure this returns a domain-separated
/// sentinel digest (see [`serialization_failure_revision`]),
/// never the revision of the empty payload: a failed payload
/// can therefore never alias a real document through the
/// compare-and-swap check. Callers with an error channel should
/// prefer [`try_revision_of_json`].
pub fn revision_of_json<T: Serialize>(payload: &T) -> String {
    match try_revision_of_json(payload) {
        Ok(revision) => revision,
        Err(e) => serialization_failure_revision(&e),
    }
}

/// Fallible revision of an already-parsed JSON [`Value`]:
/// propagates any serialization error instead of hashing a
/// fallback.
pub fn try_revision_of_json_value(value: &Value) -> Result<String, serde_json::Error> {
    // Stream the canonical encoding straight into SHA-256: no
    // cloned tree and no intermediate canonical byte buffer. The
    // bytes hashed are exactly `to_vec` of the key-sorted value
    // (object keys sorted by reference, leaf strings/numbers
    // encoded by serde_json itself); TASK-397 corpus hashes pin
    // this identity. TASK-285/337 error behaviour is unchanged:
    // serialization of a `Value` cannot fail here, and any error
    // from the leaf writers is propagated like before.
    let mut hasher = HashWriter(Sha256::new());
    write_canonical(&mut hasher, value)?;
    Ok(hex::encode(hasher.0.finalize()))
}

/// Revision of an already-parsed JSON [`Value`]: the lowercase
/// SHA-256 hex digest of its canonical encoding (compact, object
/// keys sorted recursively; see module docs). On serialization
/// failure returns the domain-separated sentinel of
/// [`serialization_failure_revision`], never the empty-payload
/// revision; prefer [`try_revision_of_json_value`] where the
/// caller has an error channel.
pub fn revision_of_json_value(value: &Value) -> String {
    match try_revision_of_json_value(value) {
        Ok(revision) => revision,
        Err(e) => serialization_failure_revision(&e),
    }
}

/// Digest of a serialization failure (TASK-337): the preimage is
/// prefixed with a domain separator that no successful JSON
/// payload can produce (canonical JSON never starts with a NUL
/// byte), so a failed serialization can never collide with the
/// revision of the empty payload — or of any successful payload —
/// and a CAS check against it fails safe as a conflict.
fn serialization_failure_revision(error: &serde_json::Error) -> String {
    let mut preimage = Vec::with_capacity(32 + error.to_string().len());
    preimage.extend_from_slice(b"\0revision-serialization-failed\0");
    preimage.extend_from_slice(error.to_string().as_bytes());
    revision_of_bytes(&preimage)
}

/// `io::Write` sink hashing everything written to it. Writes
/// never fail, so canonical streaming cannot introduce an
/// I/O-shaped error into the revision rule.
struct HashWriter(Sha256);

impl Write for HashWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.update(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn put<W: Write>(writer: &mut W, bytes: &[u8]) -> Result<(), serde_json::Error> {
    // Unreachable with HashWriter (writes always succeed); the
    // mapping only satisfies the fallible signature.
    writer
        .write_all(bytes)
        .map_err(|e| serde::ser::Error::custom(e.to_string()))
}

/// Write `value` as compact JSON with object keys sorted
/// lexicographically (byte order), recursively — the canonical
/// encoding documented at the top of this module. Keys are
/// sorted by reference; nothing in the payload is cloned. Leaf
/// strings and numbers are encoded by serde_json itself, so
/// their bytes (escapes, number formatting) match `to_vec` of
/// the canonicalized value exactly.
fn write_canonical<W: Write>(writer: &mut W, value: &Value) -> Result<(), serde_json::Error> {
    match value {
        Value::Null => put(writer, b"null")?,
        Value::Bool(b) => put(writer, if *b { b"true" } else { b"false" })?,
        Value::Number(n) => serde_json::to_writer(&mut *writer, n)?,
        Value::String(s) => serde_json::to_writer(&mut *writer, s)?,
        Value::Array(items) => {
            put(writer, b"[")?;
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    put(writer, b",")?;
                }
                write_canonical(writer, item)?;
            }
            put(writer, b"]")?;
        }
        Value::Object(map) => {
            put(writer, b"{")?;
            // Fast path: keys already non-decreasing in iteration
            // order (always true for serde_json's default BTreeMap)
            // stream as-is with no allocation. Otherwise sort key
            // references; the emitted order is sorted either way.
            let mut prev: Option<&String> = None;
            let mut sorted = true;
            for (key, _) in map.iter() {
                if let Some(p) = prev
                    && p > key
                {
                    sorted = false;
                    break;
                }
                prev = Some(key);
            }
            if sorted {
                write_entries(writer, map.iter())?;
            } else {
                let mut entries: Vec<(&String, &Value)> = map.iter().collect();
                entries.sort_by(|a, b| a.0.cmp(b.0));
                write_entries(writer, entries.into_iter())?;
            }
            put(writer, b"}")?;
        }
    }
    Ok(())
}

fn write_entries<'a, W: Write, I: Iterator<Item = (&'a String, &'a Value)>>(
    writer: &mut W,
    entries: I,
) -> Result<(), serde_json::Error> {
    for (i, (key, item)) in entries.enumerate() {
        if i > 0 {
            put(writer, b",")?;
        }
        serde_json::to_writer(&mut *writer, key)?;
        put(writer, b":")?;
        write_canonical(writer, item)?;
    }
    Ok(())
}
