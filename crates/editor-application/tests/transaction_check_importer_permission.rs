//! Tests for `transaction_kernel_check_importer_permission` (ADR-0040 step 3 — v0.93).

use editor_application::importer_registry::ImporterRegistry;
use editor_application::transaction::{
    ChangeOrigin, ChangeSet, KernelError, transaction_kernel_check_importer_permission,
};
use editor_model::importer::{
    Importer, ImporterDescriptor, ImporterInput, ImporterVersion, ImporterVersionRange, ParseOutput,
};
use editor_model::Principal;
use editor_model::ports::ImporterRegistryPort;
use std::sync::Arc;

struct DummyImporter {
    descriptor: ImporterDescriptor,
}

impl Importer for DummyImporter {
    fn descriptor(&self) -> ImporterDescriptor {
        self.descriptor.clone()
    }
    fn parse(
        &self,
        _: ImporterInput<'_>,
    ) -> Result<ParseOutput, editor_model::importer::ImporterError> {
        Ok(ParseOutput::default())
    }
    fn build_change_set(
        &self,
        draft: ParseOutput,
        _: editor_model::session::EditorSnapshot,
    ) -> Result<editor_model::importer::BuildChangeSetOutput, editor_model::importer::ImporterError>
    {
        Ok(editor_model::importer::BuildChangeSetOutput {
            provenance_diff: None,
            change_set_json: serde_json::to_string(&draft).unwrap(),
        })
    }
}

fn test_registry() -> Arc<Mutex<dyn ImporterRegistryPort>> {
    Arc::new(Mutex::new(ImporterRegistry::with_builtins()))
}

fn empty_registry() -> Arc<Mutex<dyn ImporterRegistryPort>> {
    Arc::new(Mutex::new(ImporterRegistry::empty()))
}

// We need Mutex in scope for the Arc type alias.
use std::sync::Mutex;

#[test]
fn importer_permission_check_no_op_for_human_origin() {
    let mut cs: ChangeSet<String> = ChangeSet::new(
        "cs1".into(),
        ChangeOrigin::Human,
        Principal::User,
        "test".into(),
    );
    cs.add_resource(editor_model::ResourceKind::Scene, "test.json");
    assert!(transaction_kernel_check_importer_permission(&cs, &empty_registry()).is_ok());
}

#[test]
fn importer_permission_check_no_op_for_agent_origin() {
    let mut cs: ChangeSet<String> = ChangeSet::new(
        "cs2".into(),
        ChangeOrigin::Agent,
        Principal::parse_or_unknown("agent:code-writer"),
        "test".into(),
    );
    cs.add_resource(editor_model::ResourceKind::Scene, "test.json");
    assert!(transaction_kernel_check_importer_permission(&cs, &empty_registry()).is_ok());
}

#[test]
fn importer_permission_check_no_op_for_plugin_origin() {
    let mut cs: ChangeSet<String> = ChangeSet::new(
        "cs3".into(),
        ChangeOrigin::Plugin,
        Principal::parse_or_unknown("extension:builtin.test"),
        "test".into(),
    );
    cs.add_resource(editor_model::ResourceKind::Scene, "test.json");
    // Plugin origin should pass through without checking the importer registry
    assert!(transaction_kernel_check_importer_permission(&cs, &empty_registry()).is_ok());
}

#[test]
fn importer_permission_denied_for_unknown_importer() {
    let registry = test_registry();

    let mut cs: ChangeSet<String> = ChangeSet::new(
        "cs4".into(),
        ChangeOrigin::Importer,
        Principal::parse_or_unknown("importer:builtin.unknown"),
        "test".into(),
    );
    cs.add_resource(editor_model::ResourceKind::Scene, "test.json");

    let err = transaction_kernel_check_importer_permission(&cs, &registry).unwrap_err();
    assert!(matches!(err, KernelError::PermissionDenied { .. }));
}

#[test]
fn importer_permission_denied_for_missing_prefix() {
    let mut cs: ChangeSet<String> = ChangeSet::new(
        "cs5".into(),
        ChangeOrigin::Importer,
        Principal::parse_or_unknown("builtin.aseprite"), // missing "importer:" prefix
        "test".into(),
    );
    cs.add_resource(editor_model::ResourceKind::Scene, "test.json");

    let err = transaction_kernel_check_importer_permission(&cs, &empty_registry()).unwrap_err();
    assert!(matches!(err, KernelError::PermissionDenied { .. }));
}

#[test]
fn importer_permission_allowed_for_builtin_aseprite() {
    let registry = test_registry();

    let mut cs: ChangeSet<String> = ChangeSet::new(
        "cs6".into(),
        ChangeOrigin::Importer,
        Principal::parse_or_unknown("importer:builtin.aseprite"),
        "test".into(),
    );
    cs.add_resource(editor_model::ResourceKind::Scene, "test.json");

    assert!(transaction_kernel_check_importer_permission(&cs, &registry).is_ok());
}

#[test]
fn importer_permission_allowed_for_builtin_ldtk() {
    let registry = test_registry();

    let mut cs: ChangeSet<String> = ChangeSet::new(
        "cs7".into(),
        ChangeOrigin::Importer,
        Principal::parse_or_unknown("importer:builtin.ldtk"),
        "test".into(),
    );
    cs.add_resource(editor_model::ResourceKind::Scene, "test.json");

    assert!(transaction_kernel_check_importer_permission(&cs, &registry).is_ok());
}

#[test]
fn importer_permission_allowed_for_builtin_tiled() {
    let registry = test_registry();

    let mut cs: ChangeSet<String> = ChangeSet::new(
        "cs8".into(),
        ChangeOrigin::Importer,
        Principal::parse_or_unknown("importer:builtin.tiled"),
        "test".into(),
    );
    cs.add_resource(editor_model::ResourceKind::Scene, "test.json");

    assert!(transaction_kernel_check_importer_permission(&cs, &registry).is_ok());
}
