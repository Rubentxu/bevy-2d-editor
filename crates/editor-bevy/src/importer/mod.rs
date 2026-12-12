//! Importer module — built-in external source importers for editor-core.
//!
//! ## Architecture
//!
//! Importers live here (in `editor-core`) so they can be used by Bevy systems
//! during preview rebuild without importing `editor-application`. The trait impl
//! objects (`Arc<dyn Importer>`) are registered in `EditorSession::importer_registry`
//! (in `editor-application`) at session creation via `ImporterRegistry::with_builtins`.
//!
//! ## Built-in importers
//!
//! | ID | Kind | Supported versions |
//! |---|---|---|
//! | `builtin.aseprite` | `ExternalSourceKind::Aseprite` | 1.0.0 – 2.0.0 |
//! | `builtin.ldtk` | `ExternalSourceKind::Ldtk` | 1.0.0 – 1.5.0 |
//! | `builtin.tiled` | `ExternalSourceKind::Tiled` | 1.0.0 – 1.10.0 |
//!
//! ## Note on base64 encoding
//!
//! The `base64_engine` module is referenced but not directly imported in this module.
//! A minimal inline base64 implementation is used to avoid an extra dependency.

pub mod aseprite;
pub mod ldtk;
pub mod tiled;

// Re-export the public importer types for convenience.
pub use aseprite::AsepriteImporter;
pub use ldtk::LdtkImporter;
pub use tiled::TiledImporter;

/// The real `Importer` implementation for a built-in importer id.
///
/// Composition roots (the WASM surface) resolve importers through here so
/// a descriptor id always maps to the concrete implementation that owns
/// it. Any other id returns `None`; callers must surface a typed
/// Unsupported error — there is no stub implementation to fall back to.
pub fn real_importer_for_id(
    id: &str,
) -> Option<std::sync::Arc<dyn editor_model::importer::Importer>> {
    use editor_model::importer::Importer;

    match id {
        "builtin.aseprite" => {
            Some(std::sync::Arc::new(AsepriteImporter::new()) as std::sync::Arc<dyn Importer>)
        }
        "builtin.ldtk" => {
            Some(std::sync::Arc::new(LdtkImporter::new()) as std::sync::Arc<dyn Importer>)
        }
        "builtin.tiled" => {
            Some(std::sync::Arc::new(TiledImporter::new()) as std::sync::Arc<dyn Importer>)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::real_importer_for_id;
    use editor_model::importer::{Importer, ImporterInput};
    use editor_model::session::EditorSnapshot;

    fn fixture(rel: &str) -> Vec<u8> {
        let path = format!(
            "{}/../../tests/fixtures/{}",
            env!("CARGO_MANIFEST_DIR"),
            rel
        );
        std::fs::read(&path).unwrap_or_else(|e| panic!("read fixture {}: {}", path, e))
    }

    fn real_fixture_import(id: &str, fixture_rel: &str, source_uri: &str) {
        let importer =
            real_importer_for_id(id).unwrap_or_else(|| panic!("real importer {id} must exist"));
        assert_eq!(importer.descriptor().id, id);
        let bytes = fixture(fixture_rel);
        let parse_output = importer
            .parse(ImporterInput {
                bytes: &bytes,
                source_uri,
                fingerprint_hint: None,
            })
            .unwrap_or_else(|e| panic!("real parse via {id} must succeed: {e}"));
        assert!(
            !parse_output.resource_drafts.is_empty(),
            "real parse via {id} must produce resource drafts"
        );
        assert!(
            !parse_output.mappings.is_empty(),
            "real parse via {id} must produce provenance mappings"
        );

        let built = importer
            .build_change_set(parse_output, EditorSnapshot::new())
            .unwrap_or_else(|e| panic!("real build_change_set via {id} must succeed: {e}"));
        let ops: Vec<serde_json::Value> = serde_json::from_str(&built.change_set_json)
            .unwrap_or_else(|e| panic!("change set via {id} must be a JSON array: {e}"));
        assert!(
            !ops.is_empty(),
            "real import via {id} must produce verifiable operations"
        );
    }

    #[test]
    fn aseprite_fixture_imports_with_real_ops() {
        real_fixture_import("builtin.aseprite", "aseprite/sample.json", "sample.json");
    }

    #[test]
    fn ldtk_fixture_imports_with_real_ops() {
        real_fixture_import("builtin.ldtk", "ldtk/sample.ldtk", "sample.ldtk");
    }

    #[test]
    fn tiled_fixture_imports_with_real_ops() {
        real_fixture_import("builtin.tiled", "tiled/sample.json", "sample.json");
    }

    #[test]
    fn unknown_importer_ids_have_no_real_implementation() {
        assert!(real_importer_for_id("custom.bogus").is_none());
        assert!(real_importer_for_id("builtin.bogus").is_none());
        assert!(real_importer_for_id("").is_none());
    }

    #[test]
    fn garbage_bytes_are_rejected_by_real_aseprite_importer() {
        let importer = real_importer_for_id("builtin.aseprite").unwrap();
        let err = importer
            .parse(ImporterInput {
                bytes: b"not json at all",
                source_uri: "junk.json",
                fingerprint_hint: None,
            })
            .expect_err("garbage bytes must not parse");
        assert!(
            format!("{err:?}").contains("ParseError") || err.to_string().contains("parse"),
            "expected a parse rejection, got: {err:?}"
        );
    }
}
