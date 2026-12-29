//! TASK-22 spoof/permission tests at the application seam.
//!
//! These drive exactly the functions the WASM seams call after parsing
//! the boundary wire string into a typed [`Principal`]:
//! `check_plugin_permission`, `check_importer_permission`, the legacy
//! `transaction_kernel_check_*` wrappers, and
//! `Principal::parse_for_origin` (the submit-seam validator).
//!
//! Achievable contract proven here (AC3): a declared origin cannot cross
//! kinds, malformed/lookalike extension ids are rejected, and an
//! extension principal for an unregistered id gains no permission.
//! NOT proven (by design, see `principal` module doc): a page caller
//! declaring a well-formed registered extension id is indistinguishable
//! from that extension — parsing is not authentication.

use editor_application::extension::ExtensionRegistry;
use editor_application::importer_registry::ImporterRegistry;
use editor_application::transaction::{
    ChangeOrigin, ChangeSet, KernelError, Principal, ResourceRef, check_importer_permission,
    check_plugin_permission, transaction_kernel_check_importer_permission,
    transaction_kernel_check_plugin_permission,
};
use editor_model::extension::ExtensionId;
use editor_model::ports::{ExtensionRegistryPort, ImporterRegistryPort};
use std::sync::{Arc, Mutex};

fn builtin_registries() -> (
    Arc<Mutex<dyn ExtensionRegistryPort>>,
    Arc<Mutex<dyn ImporterRegistryPort>>,
) {
    (
        Arc::new(Mutex::new(ExtensionRegistry::with_builtins())),
        Arc::new(Mutex::new(ImporterRegistry::with_builtins())),
    )
}

fn scene_resources() -> Vec<ResourceRef> {
    vec![ResourceRef::Scene("scenes/current.json".to_string())]
}

fn extension_principal(id: &str) -> Principal {
    Principal::Extension(ExtensionId::new(id.to_string()))
}

#[test]
fn direct_plugin_check_authorizes_only_the_typed_extension_kind() {
    let (extensions, _importers) = builtin_registries();
    // Registered extension WITH Commands/Propose over a scene resource.
    assert!(
        check_plugin_permission(
            &extension_principal("builtin.logic-bricks.controllers"),
            &scene_resources(),
            &extensions
        )
        .is_ok()
    );
    // Registered extension WITHOUT Commands permission.
    let err = check_plugin_permission(
        &extension_principal("builtin.logic-recipes"),
        &scene_resources(),
        &extensions,
    )
    .unwrap_err();
    assert!(matches!(err, KernelError::PermissionDenied { .. }));
    // Well-formed but UNregistered extension id gains nothing.
    let err = check_plugin_permission(
        &extension_principal("com.unknown.extension"),
        &scene_resources(),
        &extensions,
    )
    .unwrap_err();
    assert!(matches!(err, KernelError::PermissionDenied { .. }));
    // Every non-extension principal kind is denied fail-closed, even
    // with an empty resource set.
    for principal in [
        Principal::User,
        Principal::System,
        Principal::Agent("code-writer".into()),
        Principal::Importer("builtin.aseprite".into()),
    ] {
        assert!(
            check_plugin_permission(&principal, &scene_resources(), &extensions).is_err(),
            "{principal:?} must not obtain plugin standing"
        );
        assert!(
            check_plugin_permission(&principal, &[], &extensions).is_err(),
            "{principal:?} must be denied even with no resources"
        );
    }
}

#[test]
fn direct_importer_check_authorizes_only_registered_importers() {
    let (_extensions, importers) = builtin_registries();
    assert!(
        check_importer_permission(&Principal::Importer("builtin.aseprite".into()), &importers)
            .is_ok()
    );
    assert!(
        check_importer_permission(&Principal::Importer("builtin.unknown".into()), &importers)
            .is_err()
    );
    for principal in [
        Principal::User,
        extension_principal("builtin.aseprite"),
        Principal::Agent("builtin.aseprite".into()),
    ] {
        assert!(
            check_importer_permission(&principal, &importers).is_err(),
            "{principal:?} must not obtain importer standing"
        );
    }
}

fn plugin_cs(actor: &str) -> ChangeSet<String> {
    let mut cs: ChangeSet<String> = ChangeSet::new(
        "spoof".into(),
        ChangeOrigin::Plugin,
        Principal::parse_or_unknown(actor),
        "test".into(),
    );
    cs.add_resource(editor_model::ResourceKind::Scene, "test.json");
    cs
}

#[test]
fn plugin_wrapper_rejects_declared_plugin_spoofs_and_lookalikes() {
    let (extensions, _importers) = builtin_registries();
    // Declared Plugin but actor is not an extension principal.
    for actor in [
        "user",
        "system",
        "agent:code-writer",
        "importer:builtin.aseprite",
        "builtin.logic-bricks.controllers",
    ] {
        let err =
            transaction_kernel_check_plugin_permission(&plugin_cs(actor), &extensions).unwrap_err();
        assert!(
            matches!(err, KernelError::PermissionDenied { .. }),
            "actor {actor:?} under Plugin origin must be denied"
        );
    }
    // Malformed / lookalike extension ids. The pre-TASK-22 strip_prefix
    // rule accepted every one of these as plugin-shaped (see the model
    // falsation test); each must now be denied.
    for actor in [
        "extension:",
        "extension: ",
        "extension:builtin.logic-bricks.controllers ",
        "extension: builtin.logic-bricks.controllers",
        "Extension:builtin.logic-bricks.controllers",
        "EXTENSION:builtin.logic-bricks.controllers",
        "extension:builtin.logic-bricks.controllers:extra",
        "extension:builtin..logic-bricks.controllers",
        "extension:builtin/logic-bricks.controllers",
        "extension:com.unknown.extension",
    ] {
        let err =
            transaction_kernel_check_plugin_permission(&plugin_cs(actor), &extensions).unwrap_err();
        assert!(
            matches!(err, KernelError::PermissionDenied { .. }),
            "actor {actor:?} must be denied"
        );
    }
    // Positive controls through the wrapper.
    assert!(
        transaction_kernel_check_plugin_permission(
            &plugin_cs("extension:builtin.logic-bricks.controllers"),
            &extensions
        )
        .is_ok()
    );
    // Historical no-op contract for non-Plugin origins is preserved.
    let mut human: ChangeSet<String> =
        ChangeSet::new("h".into(), ChangeOrigin::Human, Principal::User, "t".into());
    human.add_resource(editor_model::ResourceKind::Scene, "test.json");
    assert!(transaction_kernel_check_plugin_permission(&human, &extensions).is_ok());
}

#[test]
fn importer_wrapper_rejects_declared_importer_spoofs_and_lookalikes() {
    let (_extensions, importers) = builtin_registries();
    let importer_cs = |actor: &str| {
        let mut cs: ChangeSet<String> = ChangeSet::new(
            "imp".into(),
            ChangeOrigin::Importer,
            Principal::parse_or_unknown(actor),
            "test".into(),
        );
        cs.add_resource(editor_model::ResourceKind::Scene, "test.json");
        cs
    };
    for actor in [
        "user",
        "extension:builtin.aseprite",
        "builtin.aseprite",
        "importer:",
        "importer:builtin.aseprite ",
        "Importer:builtin.aseprite",
        "importer:builtin.unknown",
    ] {
        let err = transaction_kernel_check_importer_permission(&importer_cs(actor), &importers)
            .unwrap_err();
        assert!(
            matches!(err, KernelError::PermissionDenied { .. }),
            "actor {actor:?} under Importer origin must be denied"
        );
    }
    assert!(
        transaction_kernel_check_importer_permission(
            &importer_cs("importer:builtin.aseprite"),
            &importers
        )
        .is_ok()
    );
    // Historical no-op for non-Importer origins preserved.
    let mut plugin: ChangeSet<String> = ChangeSet::new(
        "p".into(),
        ChangeOrigin::Plugin,
        Principal::parse_or_unknown("extension:builtin.test"),
        "t".into(),
    );
    plugin.add_resource(editor_model::ResourceKind::Scene, "test.json");
    assert!(transaction_kernel_check_importer_permission(&plugin, &importers).is_ok());
}

#[test]
fn submit_seam_validator_blocks_user_declared_extension_escalation() {
    // AC3 at the exact validator the WASM submit seams call: a
    // user-declared origin can never parse as an extension principal,
    // even when the declared id is a registered, privileged one.
    for origin in [
        ChangeOrigin::Human,
        ChangeOrigin::Agent,
        ChangeOrigin::Migration,
        ChangeOrigin::Recipe,
        ChangeOrigin::Importer,
        ChangeOrigin::RuntimeApplyBack,
    ] {
        assert!(
            Principal::parse_for_origin(&origin, "extension:builtin.logic-bricks.controllers")
                .is_err(),
            "extension actor under {origin:?} must be rejected"
        );
    }
    // Malformed extension actors are rejected under Plugin before any
    // permission check (and therefore before an applicable ChangeSet).
    for actor in [
        "extension:",
        "extension: ",
        "Extension:builtin.logic-bricks.controllers",
        "extension:builtin.logic-bricks.controllers ",
        "extension:a:b",
        "user",
    ] {
        assert!(
            Principal::parse_for_origin(&ChangeOrigin::Plugin, actor).is_err(),
            "actor {actor:?} under Plugin must be rejected"
        );
    }
    // Bare-id construction used by submit_plugin_change_set_wasm rejects
    // forged ids before the pending ChangeSet is stored.
    for bad_id in [
        "",
        " ",
        "builtin.logic-bricks.controllers ",
        "a:b",
        "../builtin.logic-bricks.controllers",
        "builtin..logic-bricks.controllers",
    ] {
        assert!(
            Principal::extension(bad_id).is_err(),
            "extension id {bad_id:?} must be rejected"
        );
    }
    assert!(
        Principal::extension("builtin.logic-bricks.controllers").is_ok(),
        "legitimate extension id must keep working"
    );
}
