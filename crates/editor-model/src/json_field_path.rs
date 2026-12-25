//! Technical JSON field-path navigation shared by the asset and logic
//! operation logs (TASK-434).
//!
//! This module owns *only* the mechanics of walking a `Vec<String>` path
//! over a `serde_json::Value` and replacing the leaf, returning the
//! previous leaf value. It carries no command semantics and no domain
//! errors: each operation log keeps its own public wrapper
//! (`set_field_path_vec`) and maps [`JsonFieldPathError`] onto its own
//! error type, preserving ADR-0007's separate command surfaces.
//!
//! Contract:
//! - An empty path is an error; nothing is mutated.
//! - Navigation never creates absent fields: intermediate segments and
//!   the leaf are looked up with fresh references only (`get_mut` /
//!   `contains_key`), never `entry(..).or_insert(..)`. On any error the
//!   value is left exactly as it was before the call, because the leaf is
//!   only replaced after the whole path has resolved.
//! - The previous leaf value is returned without copying its subtree:
//!   it is moved out via the `Option<Value>` returned by
//!   `serde_json::Map::insert` after the presence check. The only clone
//!   is the owned leaf key string that `insert` requires, exactly as
//!   before.

/// Why a field-path replacement could not be performed.
///
/// The segment carried by each variant is the path element the original
/// per-surface implementations named in their error messages, so the
/// wrappers can reconstruct those messages byte-for-byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum JsonFieldPathError<'a> {
    /// The path had no segments.
    EmptyPath,
    /// Traversal reached a non-object value before consuming `segment`
    /// (the segment that was about to be looked up on that value).
    TraversalThroughNonObject(&'a str),
    /// `segment` is absent from its parent object (intermediate or leaf).
    MissingField(&'a str),
    /// The leaf's parent is not an object, so `segment` cannot be set.
    LeafParentNonObject(&'a str),
}

/// Replace the leaf at `path` in `value` with `new`, returning the
/// previous leaf value.
///
/// Returns [`JsonFieldPathError`] without creating any absent field and
/// without mutating `value` on failure.
pub(crate) fn replace_at_field_path<'a>(
    value: &'a mut serde_json::Value,
    path: &'a [String],
    new: serde_json::Value,
) -> Result<serde_json::Value, JsonFieldPathError<'a>> {
    if path.is_empty() {
        return Err(JsonFieldPathError::EmptyPath);
    }
    let mut current = value;
    for part in &path[..path.len() - 1] {
        let obj = current
            .as_object_mut()
            .ok_or(JsonFieldPathError::TraversalThroughNonObject(part))?;
        // `get_mut` never creates the absent key.
        current = obj
            .get_mut(part)
            .ok_or(JsonFieldPathError::MissingField(part))?;
    }
    let leaf = path.last().expect("path is non-empty");
    let obj = current
        .as_object_mut()
        .ok_or(JsonFieldPathError::LeafParentNonObject(leaf))?;
    // Presence is checked before `insert` so a missing leaf errors
    // instead of being created; `insert` then hands back the previous
    // value, so no clone of the old subtree is needed.
    if !obj.contains_key(leaf.as_str()) {
        return Err(JsonFieldPathError::MissingField(leaf));
    }
    Ok(obj
        .insert(leaf.clone(), new)
        .expect("leaf presence checked above"))
}
