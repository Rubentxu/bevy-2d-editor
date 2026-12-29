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
    CAPABILITIES, CapabilitySurface, EvidenceStatus, derived_codemode_tools, derived_mcp_tools,
    derived_webmcp_tools, passports, validate_passports,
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
    assert_eq!(CAPABILITIES.len(), 131);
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
        "anim.clip_upsert",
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
