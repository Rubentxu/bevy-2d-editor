//! BSN file export — serializes a `SceneAssetDocument` to `.bsn` text.
//!
//! This is the **output** path for the `.bsn` file I/O capability. Import
//! (`.bsn` text → `SceneAssetDocument` / `BsnIr`) is deferred to a future
//! slice. The trait abstraction in this module is the swap point for
//! Bevy's official writer (PR #23639) when it stabilizes; see ADR-0010
//! for the migration path.
//!
//! Per ADR-0005 §BSN IR: the export goes through `BsnIr` (lossy
//! projection of the editor source-of-truth; exact field-by-field map
//! in `bsn_ir` module docs, proven by `tests/bsn_roundtrip_corpus.rs`)
//! and then through a private `emit_bsn_text` that produces raw `.bsn`
//! syntax — no Rust `commands.spawn_scene_list(...)` wrapper and no
//! Rust tuple commas inside `Children`.
//!
//! Unknown component types (anything that is not a mapped `editor.*`
//! type or an editor-only type) are emitted as opaque passthrough
//! with their verbatim `type_id` and a lossless JSON-value encoding,
//! so re-import restores them exactly. `game.*` types use the same
//! passthrough encoding with the full `type_id` (the Rust-source
//! emitter in `bsn_codegen` remains the PascalCase path).

use std::fmt::Write as FmtWrite;

use crate::bsn_ir::{
    BsnComponentProjection, BsnIr, BsnIrNode, NodeKind, bsn_ir_from_scene_asset,
    project_bsn_component,
};
use crate::code_export::CodeGenResult;
use crate::dynamic_scene::ExportWarning;
use crate::scene_asset::SceneAssetDocument;

/// Errors that can occur when exporting a `SceneAssetDocument` to `.bsn` text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BsnExportError {
    /// The document has no entities, so there is nothing to export.
    EmptyScene,
    /// The IR contains a shape we do not support (reserved for future use).
    UnsupportedShape(String),
    /// Generic IO error placeholder (e.g., file write). The current slice
    /// returns text, not a file path, so this variant is reserved.
    IoError(String),
}

impl std::fmt::Display for BsnExportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BsnExportError::EmptyScene => {
                f.write_str("SceneAssetDocument has no entities; nothing to export")
            }
            BsnExportError::UnsupportedShape(s) => {
                write!(f, "Unsupported BSN shape: {}", s)
            }
            BsnExportError::IoError(s) => write!(f, "BSN export IO error: {}", s),
        }
    }
}

impl std::error::Error for BsnExportError {}

/// The swappable contract for `.bsn` file export.
///
/// Implementations of `BsnExporter` take a `SceneAssetDocument` (the editor
/// source of truth) and produce the raw `.bsn` text suitable for hand-off
/// to a Bevy runtime. New Bevy-native impls can land without disturbing
/// callers.
pub trait BsnExporter: Send + Sync {
    /// Serialize the document to `.bsn` text.
    fn export_to_bsn_text(&self, doc: &SceneAssetDocument) -> Result<String, BsnExportError>;
}

// ─────────────────────────────────────────────────────────────────────────────
// EditorCoreBsnExporter (impl 1)
// ─────────────────────────────────────────────────────────────────────────────

/// The editor's own `.bsn` writer. Builds the `BsnIr` from the document and
/// emits raw `.bsn` text. This is the only working impl today.
pub struct EditorCoreBsnExporter;

impl BsnExporter for EditorCoreBsnExporter {
    fn export_to_bsn_text(&self, doc: &SceneAssetDocument) -> Result<String, BsnExportError> {
        // Reject Logic role — BSN export is for scene assets only
        if matches!(doc.role, crate::scene_asset::SceneAssetRole::Logic) {
            return Err(BsnExportError::UnsupportedShape(
                "logic role is not exported to .bsn".into(),
            ));
        }
        if doc.entities.is_empty() {
            return Err(BsnExportError::EmptyScene);
        }
        let ir = bsn_ir_from_scene_asset(doc);
        let mut warnings: Vec<ExportWarning> = Vec::new();
        let text = emit_bsn_text(&ir, &mut warnings);
        Ok(text)
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// BevyBsnExporter (impl 2 — placeholder for future Bevy-native writer)
// ─────────────────────────────────────────────────────────────────────────────

/// Swap point for the future Bevy-native `.bsn` writer (ADR-0010).
///
/// Until Bevy PR #23639 (BSN scene writer) and PR #23648 (BSN asset
/// catalog) land on Bevy main, this exporter fails closed with a typed
/// `UnsupportedShape` error instead of silently doing nothing
/// (TASK-715). The public re-export in `lib.rs` is retained so the
/// swap stays a one-line `impl` change when the Bevy writer lands.
pub struct BevyBsnExporter;

impl BsnExporter for BevyBsnExporter {
    fn export_to_bsn_text(&self, _doc: &SceneAssetDocument) -> Result<String, BsnExportError> {
        Err(BsnExportError::UnsupportedShape(
            "Bevy-native BSN writer unavailable: waiting on Bevy PR #23639 (ADR-0010 swap point)"
                .into(),
        ))
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Public convenience API
// ─────────────────────────────────────────────────────────────────────────────

/// Export a `SceneAssetDocument` to `.bsn` text using the editor's own
/// `EditorCoreBsnExporter`. Equivalent to `EditorCoreBsnExporter::export_to_bsn_text`.
pub fn export_to_bsn_text(doc: &SceneAssetDocument) -> Result<String, BsnExportError> {
    EditorCoreBsnExporter.export_to_bsn_text(doc)
}

/// Emit `.bsn` text from a pre-built `BsnIr` (the same emitter the
/// document path uses). `asset_refs` and `patches` have no text
/// representation and are dropped; see `bsn_ir` module docs.
pub fn bsn_text_from_ir(ir: &BsnIr) -> String {
    let mut warnings = Vec::new();
    emit_bsn_text(ir, &mut warnings)
}

// ─────────────────────────────────────────────────────────────────────────────
// Internal: raw `.bsn` emitter
// ─────────────────────────────────────────────────────────────────────────────

/// Emit raw `.bsn` text (no Rust wrapper) from a `BsnIr`. The output is
/// valid `.bsn` syntax that can be loaded by Bevy's (forthcoming) `.bsn`
/// asset loader.
fn emit_bsn_text(ir: &BsnIr, _warnings: &mut Vec<ExportWarning>) -> String {
    let mut out = String::new();

    if ir.scene_root.components.is_empty()
        && ir.scene_root.children.is_empty()
        && ir.scene_root.identifier == "empty"
    {
        return String::new();
    }

    emit_bsn_node(
        &mut out,
        &ir.scene_root,
        0,
        _warnings,
        Some(&ir.extension_data),
    );
    out
}

/// Recursively emit a single `bsn!{ ... }` block for a `BsnIrNode`. The
/// output is `.bsn`-native (no Rust tuple commas, no `,` after `Children`
/// items) so the file is a valid `.bsn` asset, not a Rust source.
/// `doc_extension` is `Some` only for the root call (document-level
/// `extension_data` carrier); entity-level data rides on the node.
fn emit_bsn_node(
    out: &mut String,
    node: &BsnIrNode,
    indent: usize,
    warnings: &mut Vec<ExportWarning>,
    doc_extension: Option<&std::collections::BTreeMap<String, serde_json::Value>>,
) {
    let indent_str = "    ".repeat(indent);

    let _ = writeln!(out, "{}bsn!{{", indent_str);
    let _ = writeln!(out, "{}#{}", indent_str, node.identifier);
    if let NodeKind::SceneComponent(type_id) = &node.kind {
        let _ = writeln!(out, "{}@{}", indent_str, type_id);
    }

    for (type_id, values) in &node.components {
        emit_component(out, type_id, values, indent + 1, warnings);
    }

    // Unknown-field carriers (TASK-37): synthetic components consumed
    // by the importer back into `extension_data`. Emitted only when
    // non-empty so ordinary documents are unchanged.
    if let Some(ext) = doc_extension.filter(|m| !m.is_empty()) {
        let obj = serde_json::Value::Object(ext.clone().into_iter().collect());
        emit_passthrough_component(out, "editor.extension_doc", &obj, indent + 1);
    }
    if !node.extension_data.is_empty() {
        let obj = serde_json::Value::Object(node.extension_data.clone().into_iter().collect());
        emit_passthrough_component(out, "editor.extension", &obj, indent + 1);
    }

    if !node.children.is_empty() {
        let _ = writeln!(out, "{}Children [", indent_str);
        for child in &node.children {
            emit_bsn_node(out, child, indent + 1, warnings, None);
        }
        let _ = writeln!(out, "{}]", indent_str);
    }

    let _ = writeln!(out, "{}}}", indent_str);
}

/// Emit a single component inside a `bsn!{ ... }` block. The format here
/// is the `.bsn` syntax (e.g. `Name("...")`, `Transform { ... }`).
fn emit_component(
    out: &mut String,
    type_id: &str,
    values: &serde_json::Value,
    indent: usize,
    _warnings: &mut Vec<ExportWarning>,
) {
    let indent_str = "    ".repeat(indent);

    // Field reading is shared with the Rust-source emitter
    // (`project_bsn_component`, TASK-705); this emitter only owns the
    // `.bsn` text formatting and the opaque passthrough policy.
    match project_bsn_component(type_id, values) {
        BsnComponentProjection::EditorOnly => {
            // Silently skip editor-only types: editor.Visible, editor.Locked
        }
        BsnComponentProjection::Name(name) => {
            let _ = writeln!(out, "{}Name(\"{}\")", indent_str, escape_string(name));
        }
        BsnComponentProjection::Transform2D(t) => {
            writeln!(
                out,
                "{}Transform {{ translation: Vec2::new({}, {}), rotation: {}, scale: Vec2::new({}, {}) }}",
                indent_str, t.translation_x, t.translation_y, t.rotation, t.scale_x, t.scale_y
            )
            .unwrap();
        }
        BsnComponentProjection::Sprite2D(s) => {
            writeln!(
                out,
                "{}Sprite {{ image: \"{}\", color: Color::srgba({}, {}, {}, {}) }}",
                indent_str,
                escape_string(s.asset),
                s.color_r,
                s.color_g,
                s.color_b,
                s.color_a
            )
            .unwrap();

            let (ax, ay) = s.anchor_offset;
            if ax != 0.0 || ay != 0.0 {
                let _ = writeln!(out, "{}Anchor(Vec2::new({}, {}))", indent_str, ax, ay).unwrap();
            }
        }
        // `game.*` and every unknown type: opaque passthrough with the
        // verbatim type_id (TASK-37). The type_id must consist of
        // identifier characters `[A-Za-z0-9_.:]` to re-parse; anything
        // else is emitted verbatim and will fail import (documented
        // limitation in bsn_ir module docs).
        BsnComponentProjection::Other(other) => {
            emit_passthrough_component(out, other, values, indent);
        }
    }
}

/// Emit an opaque passthrough component: object values become a
/// struct literal, any other JSON value becomes a tuple form. The
/// importer (`bsn_import`) parses both back to the identical
/// `type_id` + JSON value.
fn emit_passthrough_component(
    out: &mut String,
    type_id: &str,
    values: &serde_json::Value,
    indent: usize,
) {
    let indent_str = "    ".repeat(indent);
    match values {
        serde_json::Value::Object(obj) => {
            let mut parts: Vec<String> = Vec::new();
            for (k, v) in obj {
                parts.push(format!(
                    "\"{}\": {}",
                    escape_string(k),
                    format_bsn_literal_lossless(v)
                ));
            }
            let _ = writeln!(out, "{}{} {{ {} }}", indent_str, type_id, parts.join(", "));
        }
        other => {
            let _ = writeln!(
                out,
                "{}{}({})",
                indent_str,
                type_id,
                format_bsn_literal_lossless(other)
            );
        }
    }
}

/// Lossless JSON → `.bsn` literal encoding understood by
/// `bsn_import::parse_value_inner`: `null`, booleans, numbers,
/// quoted strings, objects as `{ "k": v }`, arrays as `(v, …)`.
/// Residual limits: integers beyond `i64` range re-parse as `f64`,
/// and control characters other than `\n`/`\r`/`\t` inside strings
/// have no escape in this grammar.
fn format_bsn_literal_lossless(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::Null => "null".to_string(),
        serde_json::Value::Bool(b) => b.to_string(),
        serde_json::Value::Number(n) => n.to_string(),
        serde_json::Value::String(s) => format!("\"{}\"", escape_string(s)),
        serde_json::Value::Array(items) => {
            let parts: Vec<String> = items.iter().map(format_bsn_literal_lossless).collect();
            format!("({})", parts.join(", "))
        }
        serde_json::Value::Object(obj) => {
            let parts: Vec<String> = obj
                .iter()
                .map(|(k, val)| {
                    format!(
                        "\"{}\": {}",
                        escape_string(k),
                        format_bsn_literal_lossless(val)
                    )
                })
                .collect();
            format!("{{ {} }}", parts.join(", "))
        }
    }
}

fn escape_string(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
        .replace('\t', "\\t")
}

// ─────────────────────────────────────────────────────────────────────────────
// Public convenience: convenience alias for code_export
// ─────────────────────────────────────────────────────────────────────────────

/// Export and return both the text and any warnings. Currently a thin
/// wrapper that returns an empty warning list (the IR is lossy by design,
/// but most warnings are not generated at this level).
pub fn export_to_bsn_text_with_warnings(
    doc: &SceneAssetDocument,
) -> Result<CodeGenResult, BsnExportError> {
    let text = export_to_bsn_text(doc)?;
    Ok(CodeGenResult {
        source: text,
        warnings: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene_asset::{
        RelationshipKind, SceneAssetDocument, SceneAssetEntity, SceneAssetLocalId,
        SceneAssetMetadata,
    };
    use editor_model::ComponentInstance;
    use std::collections::BTreeMap;

    fn make_doc(entities: Vec<SceneAssetEntity>) -> SceneAssetDocument {
        SceneAssetDocument {
            asset_id: "asset-1".to_string(),
            logical_path: "assets/test".to_string(),
            role: crate::scene_asset::SceneAssetRole::Actor,
            version: 1,
            entities,
            relationships: vec![],
            exposed_properties: vec![],
            metadata: SceneAssetMetadata::default(),
            layers: vec![],
            extension_data: BTreeMap::new(),
        }
    }

    #[test]
    fn empty_doc_rejected() {
        let doc = make_doc(vec![]);
        let result = export_to_bsn_text(&doc);
        assert!(matches!(result, Err(BsnExportError::EmptyScene)));
    }

    #[test]
    fn non_empty_doc_emits_bsn_block() {
        let entities = vec![SceneAssetEntity {
            local_id: SceneAssetLocalId::new("root"),
            local_path: "root".to_string(),
            name: "Root".to_string(),
            components: vec![ComponentInstance {
                type_id: crate::schema::ComponentTypeId::new("editor.Name"),
                values: serde_json::json!({"name": "Root"}),
            }],
            extension_data: BTreeMap::new(),
        }];
        let doc = make_doc(entities);
        let text = export_to_bsn_text(&doc).unwrap();
        assert!(text.contains("bsn!{"));
        assert!(text.contains("#root"));
        assert!(text.contains("Name(\"Root\")"));
    }

    #[test]
    fn no_legacy_commands_wrapper() {
        // Defense: .bsn files must not contain Rust wrapper syntax
        let entities = vec![SceneAssetEntity {
            local_id: SceneAssetLocalId::new("root"),
            local_path: "root".to_string(),
            name: "Root".to_string(),
            components: vec![],
            extension_data: BTreeMap::new(),
        }];
        let doc = make_doc(entities);
        let text = export_to_bsn_text(&doc).unwrap();
        assert!(!text.contains("commands.spawn_scene_list"));
        assert!(!text.contains("bsn_list!["));
        assert!(!text.contains(".unwrap();"));
    }

    #[test]
    fn children_blocks_use_bsn_native_commas() {
        // Children blocks should NOT have a trailing comma after each entry
        let root = SceneAssetEntity {
            local_id: SceneAssetLocalId::new("root"),
            local_path: "root".to_string(),
            name: "Root".to_string(),
            components: vec![],
            extension_data: BTreeMap::new(),
        };
        let child = SceneAssetEntity {
            local_id: SceneAssetLocalId::new("child"),
            local_path: "root/child".to_string(),
            name: "Child".to_string(),
            components: vec![],
            extension_data: BTreeMap::new(),
        };
        let mut doc = make_doc(vec![root.clone(), child.clone()]);
        doc.relationships
            .push(crate::scene_asset::SceneAssetRelationship {
                from_local_id: SceneAssetLocalId::new("root"),
                to_local_id: SceneAssetLocalId::new("child"),
                kind: RelationshipKind::Child,
                field_path: None,
            });
        let text = export_to_bsn_text(&doc).unwrap();
        // After Children [ we should see the child block, and after the
        // closing `}` of the child block there should NOT be a `,`.
        assert!(text.contains("Children ["));
        // The text between the child block's `}` and the `]` of Children
        // should be just whitespace and `]`, no comma.
        let child_open_idx = text.find("#child").unwrap();
        let child_close_idx = text[child_open_idx..].find("}").unwrap() + child_open_idx;
        let children_close_idx = text[child_close_idx..].rfind("]").unwrap() + child_close_idx;
        let between = &text[child_close_idx + 1..children_close_idx];
        assert!(
            !between.contains(','),
            "between child close and Children close found: {:?}",
            between
        );
    }

    #[test]
    fn logic_role_doc_rejected_with_unsupported_shape() {
        // Logic role documents must be rejected before IR build
        let entities = vec![SceneAssetEntity {
            local_id: SceneAssetLocalId::new("root"),
            local_path: "root".to_string(),
            name: "Root".to_string(),
            components: vec![ComponentInstance {
                type_id: crate::schema::ComponentTypeId::new("editor.Name"),
                values: serde_json::json!({"name": "Root"}),
            }],
            extension_data: BTreeMap::new(),
        }];
        let mut doc = make_doc(entities);
        doc.role = crate::scene_asset::SceneAssetRole::Logic;
        let result = export_to_bsn_text(&doc);
        assert!(matches!(
            result,
            Err(BsnExportError::UnsupportedShape(ref s)) if s.contains("logic")
        ));
    }

    #[test]
    fn actor_role_still_exports_successfully() {
        // Regression: Actor role must still work (non_empty_doc_emits_bsn_block)
        let entities = vec![SceneAssetEntity {
            local_id: SceneAssetLocalId::new("root"),
            local_path: "root".to_string(),
            name: "Root".to_string(),
            components: vec![ComponentInstance {
                type_id: crate::schema::ComponentTypeId::new("editor.Name"),
                values: serde_json::json!({"name": "Root"}),
            }],
            extension_data: BTreeMap::new(),
        }];
        let doc = make_doc(entities);
        let text = export_to_bsn_text(&doc).unwrap();
        assert!(text.contains("bsn!{"));
        assert!(text.contains("#root"));
        assert!(text.contains("Name(\"Root\")"));
    }

    // ─────────────────────────────────────────────────────────────────────────────
    // Regression tests: BsnExporter role rejection (ADR-0011 §D5)
    // ─────────────────────────────────────────────────────────────────────────────

    #[test]
    fn bsn_exporter_rejects_logic_role_scene_assets() {
        // Logic role assets must be rejected at export time (ADR-0011 §D5)
        let entities = vec![SceneAssetEntity {
            local_id: SceneAssetLocalId::new("root"),
            local_path: "root".to_string(),
            name: "Root".to_string(),
            components: vec![ComponentInstance {
                type_id: crate::schema::ComponentTypeId::new("editor.Name"),
                values: serde_json::json!({"name": "Root"}),
            }],
            extension_data: BTreeMap::new(),
        }];
        let mut doc = make_doc(entities);
        doc.role = crate::scene_asset::SceneAssetRole::Logic;
        let result = export_to_bsn_text(&doc);
        assert!(matches!(
            result,
            Err(BsnExportError::UnsupportedShape(ref s)) if s.contains("logic")
        ));
    }

    #[test]
    fn bsn_exporter_accepts_actor_role() {
        // Actor role assets export successfully
        let entities = vec![SceneAssetEntity {
            local_id: SceneAssetLocalId::new("player"),
            local_path: "player".to_string(),
            name: "Player".to_string(),
            components: vec![ComponentInstance {
                type_id: crate::schema::ComponentTypeId::new("editor.Name"),
                values: serde_json::json!({"name": "Player"}),
            }],
            extension_data: BTreeMap::new(),
        }];
        let doc = make_doc(entities);
        let text = export_to_bsn_text(&doc).unwrap();
        assert!(text.contains("bsn!{"));
        assert!(text.contains("#player"));
        assert!(text.contains("Name(\"Player\")"));
    }

    #[test]
    fn bsn_exporter_accepts_fragment_role() {
        // Fragment role assets export successfully
        let entities = vec![SceneAssetEntity {
            local_id: SceneAssetLocalId::new("wall"),
            local_path: "wall".to_string(),
            name: "Wall".to_string(),
            components: vec![ComponentInstance {
                type_id: crate::schema::ComponentTypeId::new("editor.Name"),
                values: serde_json::json!({"name": "Wall"}),
            }],
            extension_data: BTreeMap::new(),
        }];
        let mut doc = make_doc(entities);
        doc.role = crate::scene_asset::SceneAssetRole::Fragment;
        let text = export_to_bsn_text(&doc).unwrap();
        assert!(text.contains("bsn!{"));
        assert!(text.contains("#wall"));
        assert!(text.contains("Name(\"Wall\")"));
    }

    #[test]
    fn bsn_exporter_accepts_ui_role() {
        // UI role assets export successfully
        let entities = vec![SceneAssetEntity {
            local_id: SceneAssetLocalId::new("menu"),
            local_path: "menu".to_string(),
            name: "Menu".to_string(),
            components: vec![ComponentInstance {
                type_id: crate::schema::ComponentTypeId::new("editor.Name"),
                values: serde_json::json!({"name": "Menu"}),
            }],
            extension_data: BTreeMap::new(),
        }];
        let mut doc = make_doc(entities);
        doc.role = crate::scene_asset::SceneAssetRole::Ui;
        let text = export_to_bsn_text(&doc).unwrap();
        assert!(text.contains("bsn!{"));
        assert!(text.contains("#menu"));
        assert!(text.contains("Name(\"Menu\")"));
    }

    #[test]
    fn bevy_exporter_fails_closed_with_typed_unsupported() {
        // TASK-715: the ADR-0010 swap point must not be callable as a
        // silent no-op; it returns the typed UnsupportedShape until the
        // Bevy-native writer lands.
        let entities = vec![SceneAssetEntity {
            local_id: SceneAssetLocalId::new("root"),
            local_path: "root".to_string(),
            name: "Root".to_string(),
            components: vec![],
            extension_data: BTreeMap::new(),
        }];
        let doc = make_doc(entities);
        let result = BevyBsnExporter.export_to_bsn_text(&doc);
        assert!(matches!(
            result,
            Err(BsnExportError::UnsupportedShape(ref s)) if s.contains("PR #23639")
        ));
    }
}
