//! TASK-187: Capability Passport parity gate.
//!
//! The canonical passports ([`passports`], derived from the TASK-171
//! inventory) must validate; mutated copies must fail loudly. The
//! negative cases are the gate's red proof: an operation with no
//! applicable adapter and no justified exception, a divergent
//! contract, and a missing passport each produce explicit errors.
//! They are synthetic in-memory mutations only — never applied to
//! the canonical inventory.

use editor_protocol::{
    CAPABILITIES, CapabilityAbsence, CapabilityConsultationRequest, CapabilitySurface,
    CheckedEffect, CheckedOutcome, EvidenceStatus, SessionAvailability, channel_coverage_errors,
    channel_view, consult_capabilities, derived_codemode_tools, derived_mcp_tools,
    derived_webmcp_tools, passport_by_id, passports, validate_passports,
};

#[test]
fn passports_cover_inventory_and_validate() {
    let derived = passports();
    assert_eq!(derived.len(), CAPABILITIES.len());
    for (passport, entry) in derived.iter().zip(CAPABILITIES.iter()) {
        assert_eq!(
            passport.id, entry.id,
            "passport order must follow inventory"
        );
        assert!(passport.declared, "{} must be declared", passport.id);
        assert!(
            !passport.contract.is_empty(),
            "{} contract must name its source entry point",
            passport.id
        );
        if passport.implemented {
            assert!(
                !passport.surfaces.is_empty(),
                "{} is implemented but has no applicable surface",
                passport.id
            );
            assert!(
                passport.authorized,
                "{} implemented must be authorized here",
                passport.id
            );
        } else {
            assert!(
                !passport.authorized,
                "{} not-implemented must not be authorized",
                passport.id
            );
            assert!(
                !passport.verified,
                "{} not-implemented must not be verified",
                passport.id
            );
            assert!(
                passport.exception.is_some(),
                "{} not-implemented must carry a justified exception",
                passport.id
            );
        }
        if passport.verified {
            assert!(
                passport.implemented,
                "{} verified implies implemented",
                passport.id
            );
        }
    }
    validate_passports(&derived).expect("canonical passports must pass the TASK-187 gate");
}

/// TASK-290: the passport `evidence` field is the single
/// [`EvidenceStatus`] vocabulary collapsing the four predicates —
/// `pass` exactly where verified, `ui-only`/`not-implemented`
/// mirroring the entry availability, `available` otherwise. No
/// passport may claim `pass`/`wired` execution evidence its
/// predicates do not back, and the wire/machine spellings stay
/// the enum's own.
#[test]
fn passport_evidence_derives_from_predicates() {
    for passport in passports() {
        let entry = CAPABILITIES
            .iter()
            .find(|e| e.id == passport.id)
            .expect("passport id in inventory");
        let expected = if !passport.implemented {
            EvidenceStatus::NotImplemented
        } else if entry.status == EvidenceStatus::UiOnly {
            EvidenceStatus::UiOnly
        } else if passport.verified {
            EvidenceStatus::Pass
        } else {
            EvidenceStatus::Available
        };
        assert_eq!(
            passport.evidence, expected,
            "{} evidence must derive from its predicates",
            passport.id
        );
        assert_eq!(
            passport.evidence.is_implemented(),
            passport.implemented,
            "{} evidence implemented-ness must match the predicate",
            passport.id
        );
        if passport.evidence == EvidenceStatus::Pass {
            assert!(
                passport.verified,
                "{} pass evidence requires verified",
                passport.id
            );
        }
    }
    // One vocabulary, two spellings, owned by the enum.
    assert_eq!(EvidenceStatus::NotRun.wire_name(), "not-run");
    assert_eq!(EvidenceStatus::NotRun.machine_code(), "not_run");
    assert_eq!(EvidenceStatus::UiOnly.wire_name(), "ui-only");
    assert_eq!(EvidenceStatus::Pass.wire_name(), "pass");
    assert_eq!(EvidenceStatus::Wired.wire_name(), "wired");
    assert!(!EvidenceStatus::Pass.is_availability());
    assert!(EvidenceStatus::Available.is_availability());
    // TASK-277/321 contract intact: 114 real capabilities, none
    // gained or lost by the representation change. TASK-564 adds
    // `asset.create_tile_layer` (115): the public native route for
    // creating a TileLayer, previously GUI-only. TASK-587 adds the
    // 8 `editor-build-cli` game operations (123): plan/play/stop/
    // build/status/cancel/export/verify in CLI+SDK. TASK-628 adds
    // 7 `editor-mcp` runtime-session operations (130):
    // launch/inspect/step/tape/batch/cancel/close on the shared
    // RuntimeService contract (MCP+WebMCP+CodeMode surfaces).
    // TASK-810 adds `entity.templates` (131): the canonical entity
    // creation templates (composition + schema defaults) in Rust.
    // TASK-799 adds `atlas.pack` (132): the existing batch
    // `atlas-pack` dispatch as the inventoried contract (no new
    // domain operation; host-delivered, no WebMcp surface).
    // TASK-798 adds `sprite.compose_export` (133): the composed
    // sprite batch+export case as one Rust operation.
    // TASK-801 adds `illuminator.pack_set` (134): the existing batch
    // `illuminator-pack-set` dispatch as the inventoried contract
    // (no new domain operation; host-delivered, no WebMcp surface).
    // TASK-800 adds `physics.simplify_rebake` (135): the collision
    // contour simplify+rebake case as one Rust operation.
    // TASK-803 adds `audio.render` (136): the existing
    // `SoundRecipe::export` / `audio-render` dispatch as the
    // inventoried contract (no new domain operation; host-delivered,
    // no WebMcp surface).
    // TASK-802 adds `localization.apply_batch` (137): the bilingual
    // batch verb over the existing LocalizationService operation
    // (host-delivered, no WebMcp surface).
    // TASK-804 adds `world.generate` (138): the existing seeded
    // `world-generate` dispatch as the inventoried contract (no new
    // domain operation; host-delivered, no WebMcp surface).
    // TASK-805 adds `screen_flow.set_transition` (139): the
    // screen-flow transition verb over the pure validate_config
    // gate (host-delivered, no WebMcp surface).
    assert_eq!(CAPABILITIES.len(), 139);
}

/// TASK-196: the WebMCP tool list is derived from the passports
/// (implemented + `WebMcp` surface, deduplicated by tool name) —
/// never hand-listed in the frontend adapter. This test pins the
/// derivation; the frontend catalog test recomputes the same list
/// from the committed `capabilities.json` golden.
#[test]
fn derived_webmcp_tools_match_passport_surfaces() {
    let tools = derived_webmcp_tools();
    let names: Vec<&str> = tools.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        [
            "scene.get",
            "capabilities.list",
            "entity.create",
            "entity.rename",
            "entity.delete",
            "entity.get",
            "entity.list",
            // TASK-810: canonical entity creation templates.
            "entity.templates",
            "entity.reparent",
            "component.add",
            "component.remove",
            "component.set_field",
            "component.set_field_multiple",
            "component.schemas",
            // TASK-796: level lane on the graphic-session level
            // bridge over the focused Scene Asset.
            "asset.open",
            "asset.create_tile_layer",
            "asset.paint_tile",
            "asset.erase_tile",
            // TASK-797: logic lane on the graphic-session logic
            // bridge over the focused graph + scene (inventory
            // order: logic entries precede the anim entries).
            "logic.open",
            "logic.validate",
            "logic.apply_command",
            "logic.bind",
            // TASK-795: animation lane on the graphic-session
            // animation bridge over the focused SceneDocument
            // (inventory order).
            "anim.clip_upsert",
            "anim.clip_list",
            "anim.marker_add",
            "anim.assign",
            // TASK-794: the three rig ops with a WebMcp surface
            // (GUI + WebMCP on the graphic-session rig bridge).
            "rig.get",
            "rig.edit_clip_rotation_key",
            "rig.set_instance_bone_rotation",
            // TASK-269: playground workspace tools on the
            // graphic-session bridge (Gui + WebMcp surfaces).
            "playground.run",
            "playground.snapshot",
            "discover",
            "describe",
            "inspect",
            // TASK-628: runtime-session adapters over the shared
            // RuntimeService contract (host-backed in the page).
            "runtime.launch",
            "runtime.inspect",
            "runtime.step",
            "runtime.tape",
            "runtime.batch",
            "runtime.cancel",
            "runtime.close",
            "scene.undo",
        ],
        "TASK-196 derived WebMCP tool names"
    );
    let all = passports();
    for (name, passport_id) in &tools {
        let passport = all
            .iter()
            .find(|p| p.id == *passport_id)
            .unwrap_or_else(|| panic!("derived tool {name} passport missing"));
        assert!(
            passport.implemented,
            "{name}: derived tool must be implemented"
        );
        assert!(
            passport.surfaces.contains(&CapabilitySurface::WebMcp),
            "{name}: derived tool passport must declare the WebMcp surface"
        );
    }
    // No duplicates (inventory order, first occurrence wins).
    let mut dedup = names.clone();
    dedup.sort();
    dedup.dedup();
    assert_eq!(
        dedup.len(),
        names.len(),
        "derived WebMCP tool names must be unique"
    );
    // Session-only boundary: native filesystem / asset-bridge /
    // logic-bridge ops carry no WebMcp surface and never derive.
    for excluded in [
        "scene.create",
        "scene.save",
        "scene.list",
        "scene.rename",
        "instance.place",
        "asset.import",
        "asset.add_entity",
        "logic.create",
        "logic.list",
        "logic.node_types",
        "logic.add_node",
        "logic.remove_node",
        "logic.set_node_field",
        "logic.connect",
        "logic.disconnect",
        "logic.unbind",
        "anim.clip_remove",
        "anim.clip_rename",
        "anim.marker_remove",
        "lens.list",
    ] {
        assert!(
            !names.contains(&excluded),
            "{excluded} must not derive a WebMCP tool (no graphic-session dispatcher analogue)"
        );
    }
}

/// TASK-271: selection/change_set passports declare only
/// Cli/Sdk — `editor-mcp-server` wires no handler for them, so
/// neither the derived MCP tools nor the Code Mode allowlist may
/// advertise them (the MCP-not-applicable exception is declared).
#[test]
fn selection_and_change_set_do_not_derive_mcp_or_codemode_tools() {
    let all = passports();
    let mcp_tools = derived_mcp_tools();
    let mcp_names: Vec<&str> = mcp_tools.iter().map(|(n, _)| n.as_str()).collect();
    let codemode_tools = derived_codemode_tools();
    let codemode_names: Vec<&str> = codemode_tools.iter().map(|(n, _)| n.as_str()).collect();
    for id in [
        "selection.resolve",
        "selection.annotate",
        "change_set.preview",
        "change_set.apply",
        "change_set.reject",
    ] {
        let passport = all
            .iter()
            .find(|p| p.id == id)
            .unwrap_or_else(|| panic!("passport {id} must exist"));
        assert_eq!(
            passport.surfaces,
            &[CapabilitySurface::Cli, CapabilitySurface::Sdk],
            "{id} must declare only Cli/Sdk after the TASK-271 audit"
        );
        assert!(
            passport
                .exception
                .is_some_and(|e| e.starts_with("MCP/CodeMode not applicable:")),
            "{id} must declare the MCP/CodeMode exception: {:?}",
            passport.exception
        );
        assert!(!mcp_names.contains(&id), "{id} must not derive an MCP tool");
        assert!(
            !codemode_names.contains(&id),
            "{id} must not derive a Code Mode allowlist entry"
        );
    }
    // The PG ops with wired handlers keep deriving MCP tools.
    for present in ["discovery.query", "gallery.list", "playground.run"] {
        assert!(
            mcp_names.contains(&present),
            "{present} must derive an MCP tool"
        );
    }
}

#[test]
fn gate_fails_without_adapter_or_justification() {
    let mut mutated = passports();
    let victim = mutated
        .iter_mut()
        .find(|p| p.id == "entity.create")
        .expect("victim passport exists");
    victim.surfaces = &[];
    victim.exception = None;
    let errors =
        validate_passports(&mutated).expect_err("gate must fail: no adapter, no exception");
    assert!(
        errors.iter().any(|e| e.contains("entity.create")),
        "error must name the offending capability: {errors:?}"
    );
}

#[test]
fn gate_fails_on_divergent_contract() {
    let mut mutated = passports();
    let victim = mutated
        .iter_mut()
        .find(|p| p.id == "entity.create")
        .expect("victim passport exists");
    victim.contract = "editor-scene-cli entity-create (divergent)";
    let errors = validate_passports(&mutated).expect_err("gate must fail: divergent contract");
    assert!(
        errors
            .iter()
            .any(|e| e.contains("entity.create") && e.contains("diverges")),
        "error must name the divergence: {errors:?}"
    );
}

#[test]
fn gate_fails_on_missing_passport() {
    let mut mutated = passports();
    mutated.retain(|p| p.id != "entity.create");
    let errors = validate_passports(&mutated).expect_err("gate must fail: missing passport");
    assert!(
        errors.iter().any(|e| e.contains("entity.create")),
        "error must name the missing capability: {errors:?}"
    );
}

/// TASK-793 AC1 (Rust axis): the channel view keeps the published
/// contract, session availability and last checked effect separate
/// on real inventory entries. `rig.get` carries static `pass`
/// evidence in its passport, yet without a supplied session effect
/// the last-effect axis must read not-run — static evidence never
/// upgrades into a checked effect, and the required permission is
/// reported without ever being granted.
#[test]
fn channel_view_separates_published_session_and_checked_effect() {
    let derived = passports();
    let rig_get = passport_by_id(&derived, "rig.get").expect("rig.get passport");
    assert_eq!(rig_get.evidence, EvidenceStatus::Pass);
    assert!(rig_get.verified);

    let view = channel_view(rig_get, Some(CapabilitySurface::WebMcp), true, None);
    assert_eq!(view.id, "rig.get");
    assert_eq!(view.contract, "editor-scene-cli rig-get");
    assert_eq!(view.required_permission, "project.read");
    assert!(!view.permission_granted, "the inventory grants nothing");
    assert_eq!(view.published_evidence, EvidenceStatus::Pass);
    assert!(view.verified_static);
    assert_eq!(view.session_availability, SessionAvailability::Available);
    assert!(!view.is_visual_only());
    assert_eq!(
        view.last_effect_outcome(),
        CheckedOutcome::NotRun,
        "static pass evidence must not become a session-checked effect"
    );
    assert!(view.last_effect_cause().contains("no checked effect"));

    let checked = channel_view(
        rig_get,
        Some(CapabilitySurface::WebMcp),
        true,
        Some(CheckedEffect {
            surface: CapabilitySurface::WebMcp,
            revision: Some("rig-rev-1".to_string()),
            outcome: CheckedOutcome::Pass,
            cause: "rig.get read-back returned the mutated rig_revision".to_string(),
        }),
    );
    assert_eq!(checked.last_effect_outcome(), CheckedOutcome::Pass);
    assert_eq!(
        checked.last_effect.as_ref().unwrap().revision.as_deref(),
        Some("rig-rev-1")
    );
    assert!(checked.last_effect_cause().contains("read-back"));

    // A denial is its own outcome with its cause, never a pass.
    let denied = channel_view(
        rig_get,
        Some(CapabilitySurface::Mcp),
        true,
        Some(CheckedEffect {
            surface: CapabilitySurface::Mcp,
            revision: None,
            outcome: CheckedOutcome::Denied,
            cause: "tool `rig.set_bone_rotation` requires project.write; \
                    server is --read-only"
                .to_string(),
        }),
    );
    assert_eq!(denied.last_effect_outcome(), CheckedOutcome::Denied);
    assert!(denied.last_effect_cause().contains("--read-only"));
}

/// TASK-793 AC1: UI-only entries are published but visual-only —
/// no session (Gui included) can dispatch them, and the cause says
/// so instead of letting the published contract imply availability.
#[test]
fn channel_view_marks_ui_only_entries_visual_only() {
    let derived = passports();
    let select = passport_by_id(&derived, "editor.selectEntity").expect("ui-only passport");
    assert_eq!(select.evidence, EvidenceStatus::UiOnly);
    for surface in [CapabilitySurface::Gui, CapabilitySurface::WebMcp] {
        let view = channel_view(select, Some(surface), true, None);
        assert_eq!(
            view.session_availability,
            SessionAvailability::VisualOnly,
            "{surface:?} must stay visual-only for ui-only entries"
        );
        assert!(view.is_visual_only());
        assert_eq!(view.last_effect_outcome(), CheckedOutcome::NotRun);
    }
    // Declared MCP-not-applicable entries name that cause, ahead of
    // the generic not-on-surface reading (scene.open, TASK-195).
    let open = passport_by_id(&derived, "scene.open").expect("scene.open passport");
    let view = channel_view(open, Some(CapabilitySurface::Mcp), true, None);
    assert_eq!(
        view.session_availability,
        SessionAvailability::McpNotApplicable
    );
    assert!(view.session_cause.contains("not applicable"));
}

/// TASK-793 AC3 (deliberate negatives): a published ID with no
/// wired handler, and a handler whose exercised response is empty,
/// must each fail channel coverage naming the tool — and neither
/// may be recorded as success. The positive control (the full
/// derived MCP surface discovered, handled and exercised) passes
/// with zero errors, so the failures above are the defects' doing,
/// not the validator's. Inputs are the real derived MCP tool list;
/// no synthetic catalog is credited anywhere.
#[test]
fn channel_coverage_fails_on_missing_handler_and_empty_response() {
    let published: Vec<String> = derived_mcp_tools()
        .iter()
        .map(|(name, _)| name.clone())
        .collect();
    assert!(
        published.iter().any(|n| n == "rig.get"),
        "rig.get must be in the derived MCP surface"
    );
    assert!(
        published.iter().any(|n| n == "component.set_field"),
        "component.set_field must be in the derived MCP surface"
    );

    // Positive control.
    let exercised_ok: Vec<(String, bool)> =
        published.iter().map(|name| (name.clone(), true)).collect();
    assert!(
        channel_coverage_errors(&published, &published, &published, &exercised_ok).is_empty(),
        "fully discovered+handled+exercised surface must pass coverage"
    );

    // Deliberate defect 1: rig.get published and discovered, but
    // its handler removed from the channel's dispatch set.
    let handled: Vec<String> = published
        .iter()
        .filter(|n| n.as_str() != "rig.get")
        .cloned()
        .collect();
    let errors = channel_coverage_errors(&published, &published, &handled, &[]);
    assert!(
        errors
            .iter()
            .any(|e| e.contains("rig.get") && e.contains("without a wired handler")),
        "coverage must fail naming the handler-less rig.get: {errors:?}"
    );

    // Deliberate defect 2: component.set_field handled, but its
    // exercised response is empty — no success may be recorded.
    let exercised_empty: Vec<(String, bool)> = published
        .iter()
        .map(|name| (name.clone(), name.as_str() != "component.set_field"))
        .collect();
    let errors = channel_coverage_errors(&published, &published, &published, &exercised_empty);
    assert!(
        errors
            .iter()
            .any(|e| e.contains("component.set_field") && e.contains("empty response")),
        "coverage must fail naming the empty component.set_field: {errors:?}"
    );
    assert_eq!(
        errors.len(),
        1,
        "only the deliberately emptied tool may fail: {errors:?}"
    );
}

#[test]
fn gate_fails_on_incoherent_predicates() {
    let mut mutated = passports();
    // `edit.delete` is implemented+authorized but NOT verified by
    // this gate (frontend ops verify in the frontend suite), so
    // flipping `verified` makes the predicates incoherent.
    let victim = mutated
        .iter_mut()
        .find(|p| p.id == "edit.delete")
        .expect("victim passport exists");
    victim.verified = true;
    let errors = validate_passports(&mutated).expect_err("gate must fail: incoherent predicates");
    assert!(
        errors.iter().any(|e| e.contains("edit.delete")),
        "error must name the offending capability: {errors:?}"
    );
}

/// TASK-800 AC2 (WebMCP axis): `physics.simplify_rebake` declares
/// no WebMcp surface — the operation reads/writes native project
/// files, so in a browser session it is delivered to the host and
/// must never gain a filesystem capability. The channel view for
/// WebMCP therefore reads not-run with no session effect, while
/// the CLI contract and permission stay published.
#[test]
fn physics_simplify_rebake_webmcp_is_host_delivery_not_run() {
    let derived = passports();
    let passport = passport_by_id(&derived, "physics.simplify_rebake").expect("physics passport");
    assert_eq!(passport.required_permission, "project.external-write");
    assert!(
        !passport
            .surfaces
            .contains(&editor_protocol::CapabilitySurface::WebMcp),
        "no WebMcp surface declared: {passport:?}"
    );
    assert!(
        passport
            .surfaces
            .contains(&editor_protocol::CapabilitySurface::Cli),
        "CLI surface declared: {passport:?}"
    );

    let view = channel_view(passport, Some(CapabilitySurface::WebMcp), false, None);
    assert_eq!(view.id, "physics.simplify_rebake");
    assert_eq!(view.contract, "editor-scene-cli physics-simplify-rebake");
    assert_eq!(view.last_effect_outcome(), CheckedOutcome::NotRun);
    assert!(
        view.last_effect.is_none(),
        "no WebMCP checked effect exists"
    );
}

/// TASK-826 AC4: the pre-context consultation filters by
/// operation (exact id or family), destination (surface) and
/// granted permission BEFORE any context is delivered. A
/// permission the session does not hold excludes the operation
/// with a typed cause; the positive control (same request with
/// the grant supplied) offers it with `permission_granted`.
/// Selection is the caller's axis: discovery resolves it (typed
/// failure on stale refs) before consulting, so a stale
/// selection never reaches this filter (pinned in discovery).
#[test]
fn consultation_filters_by_operation_destination_and_permission() {
    let derived = passports();
    let read_only = CapabilityConsultationRequest {
        operation: Some("component.set_field"),
        surface: Some(CapabilitySurface::Mcp),
        granted_permissions: Some(&["project.read"]),
        include_unavailable: false,
    };
    let denied = consult_capabilities(&derived, &read_only);
    assert!(
        denied.offered.is_empty(),
        "operation without its permission must not be offered: {:?}",
        denied
            .offered
            .iter()
            .map(|c| c.passport.id)
            .collect::<Vec<_>>()
    );
    assert!(
        denied.excluded.contains(&(
            "component.set_field",
            CapabilityAbsence::PermissionNotGranted
        )),
        "exclusion must name the missing permission: {:?}",
        denied.excluded
    );

    // Positive control: the same operation with its grant.
    let granted = CapabilityConsultationRequest {
        granted_permissions: Some(&["project.read", "project.external-write"]),
        ..read_only
    };
    let allowed = consult_capabilities(&derived, &granted);
    assert_eq!(allowed.offered.len(), 1, "exactly the requested operation");
    let consulted = &allowed.offered[0];
    assert_eq!(consulted.passport.id, "component.set_field");
    assert!(consulted.permission_granted);
    let view = consulted.channel_view(Some(CapabilitySurface::Mcp), true, None);
    assert!(view.permission_granted, "grant must reach the channel view");
    assert_eq!(view.last_effect_outcome(), CheckedOutcome::NotRun);

    // Destination axis: the same granted operation is absent on
    // a surface its passport does not declare (scene.open has
    // no MCP surface), with the typed not-on-surface cause via
    // the MCP-not-applicable exception.
    let wrong_destination = consult_capabilities(
        &derived,
        &CapabilityConsultationRequest {
            operation: Some("scene.open"),
            surface: Some(CapabilitySurface::Mcp),
            granted_permissions: Some(&["project.read"]),
            include_unavailable: false,
        },
    );
    assert!(wrong_destination.offered.is_empty());
    assert!(
        wrong_destination
            .excluded
            .contains(&("scene.open", CapabilityAbsence::McpNotApplicable)),
        "destination exclusion must be named: {:?}",
        wrong_destination.excluded
    );

    // Family axis: `entity` offers the entity family only, and
    // an unknown operation offers nothing (every passport
    // excluded as operation-mismatch, never silently broadened).
    let family = consult_capabilities(
        &derived,
        &CapabilityConsultationRequest {
            operation: Some("entity"),
            surface: Some(CapabilitySurface::Cli),
            granted_permissions: None,
            include_unavailable: false,
        },
    );
    assert!(
        !family.offered.is_empty()
            && family
                .offered
                .iter()
                .all(|c| c.passport.id.starts_with("entity.")),
        "family consultation must offer only entity.*: {:?}",
        family
            .offered
            .iter()
            .map(|c| c.passport.id)
            .collect::<Vec<_>>()
    );
    assert!(
        family.offered.iter().all(|c| !c.permission_granted),
        "no granted axis supplied: nothing is granted"
    );
    let unknown = consult_capabilities(
        &derived,
        &CapabilityConsultationRequest {
            operation: Some("nope.unknown"),
            surface: None,
            granted_permissions: None,
            include_unavailable: true,
        },
    );
    assert!(
        unknown.offered.is_empty(),
        "unknown operation must offer nothing even with include_unavailable"
    );
    assert_eq!(unknown.excluded.len(), CAPABILITIES.len());
    assert!(
        unknown
            .excluded
            .iter()
            .all(|(_, cause)| *cause == CapabilityAbsence::OperationMismatch)
    );
}

/// TASK-826 AC4 (permission axis, unavailable listing): with
/// `include_unavailable`, a permission-denied operation is
/// listed with `permission_granted == false` instead of being
/// silently dropped — the caller sees what it may not use and
/// why (the excluded list carries the cause when not listed).
#[test]
fn consultation_lists_permission_denied_when_unavailable_requested() {
    let derived = passports();
    let listed = consult_capabilities(
        &derived,
        &CapabilityConsultationRequest {
            operation: Some("component.set_field"),
            surface: Some(CapabilitySurface::Cli),
            granted_permissions: Some(&["project.read"]),
            include_unavailable: true,
        },
    );
    assert_eq!(listed.offered.len(), 1);
    assert_eq!(listed.offered[0].passport.id, "component.set_field");
    assert!(
        !listed.offered[0].permission_granted,
        "listed-denied must read permission_granted=false"
    );
    assert!(
        !listed
            .excluded
            .iter()
            .any(|(id, _)| *id == "component.set_field"),
        "the denied op is listed, not excluded, when unavailable are requested"
    );
    assert!(
        listed
            .excluded
            .iter()
            .all(|(_, cause)| *cause == CapabilityAbsence::OperationMismatch),
        "everything else is outside the requested operation: {:?}",
        listed.excluded
    );
}
