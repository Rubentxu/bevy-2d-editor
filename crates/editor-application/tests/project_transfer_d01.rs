//! TASK-827 (Studio D01) domain legs for transferring the editable
//! project with all its sources.
//!
//! The shell packaging (`scripts/package-native-studio.sh`, driven by
//! `scripts/test-package-native-studio.sh`) is the delivery surface;
//! this suite pins the Rust contracts it consumes, on a fixture with a
//! reusable scene asset, a logic graph, a world, a schema and a shared
//! resource:
//!
//! - AC1: the plan-linked closure (`collect_files`) carries the asset,
//!   graph, world, schema and shared resource; copying it to another
//!   root yields the same fingerprint and the same editable identity
//!   (scene ids, asset id, logical paths).
//! - AC2: the copy re-plans after the source is deleted; a store-level
//!   modify changes the fingerprint and restoring the bytes (undo)
//!   brings it back. The live Bevy-window gesture leg is NOT_RUN (see
//!   `docs/studio-consolidacion/paridad/D01.md`) — never claimed here.
//! - AC3 (negative): a missing mandatory resource blocks the plan with
//!   origins naming every use, and a linked credential-shaped file
//!   fails `collect_files` closed.
//! - AC4: shared-resource origins are identical in source and copy
//!   (uses of the source and of the derived copy); a partial `.bsn`
//!   never enters the copy set nor replaces the scene JSON; the B05
//!   catalog rename on copied documents preserves the persistent
//!   editable ID while the execution-side instance pin
//!   (`asset_version_seen`) stays a reference, not an identity.
//!
//! Run: `CARGO_TARGET_DIR=$PWD/target bld rust cargo test -p editor-application --test project_transfer_d01`

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use editor_application::adapters::filesystem::FilesystemProjectStore;
use editor_application::adapters::in_memory::InMemoryProjectStore;
use editor_application::doctor::game_build::{GameBuildError, collect_files};
use editor_application::doctor::game_plan::{
    GamePlanRequest, PlanDiagnosticKind, TemplateRequest, build_game_plan,
};
use editor_application::ports::project_store::ProjectStore;
use serde_json::json;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_root(tag: &str) -> PathBuf {
    let n = TEMP_COUNTER.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("d01-test-{tag}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn write(root: &Path, rel: &str, bytes: &[u8]) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    std::fs::write(path, bytes).expect("write fixture file");
}

fn fixture_files() -> Vec<(&'static str, Vec<u8>)> {
    let sprite = |asset: &str| json!({"type_id": "editor.Sprite2D", "values": {"asset": asset}});
    let scene_main = serde_json::to_vec(&json!({
        "version": "0.1", "scene_id": "main", "name": "Main",
        "entities": [{
            "id": "p1", "local_id": "p1", "name": "Player",
            "components": [
                sprite("hero.png"),
                {"type_id": "editor.LogicBinding",
                 "values": {"asset_id": "logic/jump", "version": 1}}
            ]
        }],
        "instances": {"inst1": {
            "instance_id": "inst1", "asset_ref": "characters/hero",
            "asset_version_seen": 1, "id_map": {}
        }}
    }))
    .unwrap();
    let scene_segunda = serde_json::to_vec(&json!({
        "version": "0.1", "scene_id": "segunda", "name": "Segunda",
        "entities": [{
            "id": "p2", "local_id": "p2", "name": "Player2",
            "components": [sprite("hero.png")]
        }]
    }))
    .unwrap();
    let asset = serde_json::to_vec(&json!({
        "asset_id": "asset_hero", "logical_path": "characters/hero",
        "role": "actor", "version": 1,
        "entities": [{
            "local_id": "root", "local_path": "root", "name": "Hero",
            "components": [sprite("hero.png")]
        }]
    }))
    .unwrap();
    let logic = serde_json::to_vec(&json!({
        "asset_id": "logic_jump", "logical_path": "logic/jump", "version": 1,
        "nodes": [{"node_id": "n1", "role": "controller",
                   "node_type_id": "controller.if", "field_values": {}}],
        "edges": []
    }))
    .unwrap();
    let world = serde_json::to_vec(&json!({
        "id": "w1", "name": "Mundo", "version": 1,
        "layout_policy": {"kind": "free"},
        "levels": [{"level_id": "lvl-main", "asset_ref": "characters/hero",
                    "position": [0, 0]}],
        "links": [], "updated_at": 0
    }))
    .unwrap();
    let schema = serde_json::to_vec(&json!({
        "version": "0.1", "type_id": "game.PlayerController",
        "display_name": "Player Controller", "kind": "simple",
        "auto_spawn": true, "exports_to_bevy": true,
        "fields": [{"name": "speed", "field_type": "F32",
                    "default": 200.0, "constraints": []}]
    }))
    .unwrap();
    vec![
        ("project.json", br#"{"version":"0.1","name":"d01-fixture","scenes":["main","segunda"],"schemas":["game.PlayerController"],"active_scene":"main","scene_assets":[{"asset_id":"asset_hero","logical_path":"characters/hero","role":"actor","current_version":1,"tags":[],"created_at":0,"updated_at":0}],"worlds":[{"world_id":"w1","logical_path":"worlds/mundo.world.json","current_version":1,"created_at":0,"updated_at":0}],"active_world":"w1"}"#.to_vec()),
        ("scenes/main.scene.json", scene_main),
        ("scenes/segunda.scene.json", scene_segunda),
        ("assets/characters/hero.asset.json", asset),
        ("logic_graphs/jump.logic.json", logic),
        ("worlds/mundo.world.json", world),
        ("schemas/game.PlayerController.schema.json", schema),
        ("resources/hero.png", b"png-d01-fixture-hero".to_vec()),
        (
            "resources/hero.png.meta.json",
            br#"{"source_uri":"imports/hero.png"}"#.to_vec(),
        ),
        ("scripts/win.txt", b"right right space\n".to_vec()),
    ]
}

fn write_fixture(root: &Path) {
    for (rel, bytes) in fixture_files() {
        write(root, rel, &bytes);
    }
}

fn plan_at(root: &Path, template: &Path) -> editor_application::doctor::game_plan::GamePlan {
    let store = FilesystemProjectStore::new(root).expect("store");
    let request = GamePlanRequest {
        template: Some(TemplateRequest::HostPath(template.to_path_buf())),
        ..Default::default()
    };
    build_game_plan(&store, &request).expect("plan resolves")
}

fn copy_collect_set(src: &Path, dst: &Path, files: &std::collections::BTreeSet<String>) {
    for rel in files {
        let bytes = std::fs::read(src.join(rel)).expect("read source file");
        write(dst, rel, &bytes);
    }
}

/// AC1: the linked closure (reusable asset, logic graph, world,
/// schema, shared resource) transfers to another root with identical
/// fingerprint and editable identity.
#[test]
fn ac1_linked_closure_survives_copy_with_same_fingerprint_and_identity() {
    let base = temp_root("ac1");
    let src = base.join("src");
    let dst = base.join("dst");
    let template = base.join("tpl-player");
    std::fs::write(&template, b"player").unwrap();
    write_fixture(&src);

    let plan_src = plan_at(&src, &template);
    assert!(
        !plan_src.is_blocked(),
        "fixture must plan clean: {:?}",
        plan_src.diagnostics
    );
    let files = collect_files(&plan_src).expect("collect linked closure");
    for expected in [
        "project.json",
        "scenes/main.scene.json",
        "scenes/segunda.scene.json",
        "assets/characters/hero.asset.json",
        "logic_graphs/jump.logic.json",
        "worlds/mundo.world.json",
        "schemas/game.PlayerController.schema.json",
        "resources/hero.png",
        "resources/hero.png.meta.json",
    ] {
        assert!(
            files.contains(expected),
            "closure misses {expected}: {files:?}"
        );
    }

    copy_collect_set(&src, &dst, &files);
    let plan_dst = plan_at(&dst, &template);
    assert_eq!(
        plan_dst.fingerprint, plan_src.fingerprint,
        "fingerprint preserved"
    );
    let src_ids: Vec<&str> = plan_src
        .scenes
        .iter()
        .map(|s| s.scene_id.as_str())
        .collect();
    let dst_ids: Vec<&str> = plan_dst
        .scenes
        .iter()
        .map(|s| s.scene_id.as_str())
        .collect();
    assert_eq!(src_ids, dst_ids, "editable scene identity preserved");
    assert_eq!(dst_ids, ["main", "segunda"]);

    let asset_bytes = std::fs::read(dst.join("assets/characters/hero.asset.json")).unwrap();
    let asset: serde_json::Value = serde_json::from_slice(&asset_bytes).unwrap();
    assert_eq!(
        asset["asset_id"], "asset_hero",
        "persistent asset ID preserved"
    );
    assert_eq!(asset["logical_path"], "characters/hero");

    // The execution-side pin travels as a reference, not an identity:
    // the instance occurrence keeps its version_seen variant (the
    // world-link occurrence of the same asset carries no pin).
    let pinned: Vec<Option<&str>> = plan_dst
        .dependencies
        .iter()
        .filter(|d| d.kind == "scene_asset" && d.destination == "assets/characters/hero.asset.json")
        .map(|d| d.variant.as_deref())
        .collect();
    assert!(
        pinned.contains(&Some("asset_version_seen=1")),
        "instance pin must survive the copy: {pinned:?}"
    );

    let _ = std::fs::remove_dir_all(&base);
}

/// AC2 (domain leg): without the source the copy still resolves;
/// modifying it changes the fingerprint and restoring the bytes
/// (undo) restores the fingerprint. GUI gestures: NOT_RUN, see D01.md.
#[test]
fn ac2_copy_reopens_without_source_and_undo_restores_fingerprint() {
    let base = temp_root("ac2");
    let src = base.join("src");
    let dst = base.join("dst");
    let template = base.join("tpl-player");
    std::fs::write(&template, b"player").unwrap();
    write_fixture(&src);

    let plan_src = plan_at(&src, &template);
    let files = collect_files(&plan_src).expect("collect");
    copy_collect_set(&src, &dst, &files);
    let original_scene = std::fs::read(dst.join("scenes/main.scene.json")).unwrap();

    std::fs::remove_dir_all(&src).expect("source removed");
    let reopened = plan_at(&dst, &template);
    assert_eq!(
        reopened.fingerprint, plan_src.fingerprint,
        "reopen without source"
    );

    let store = FilesystemProjectStore::new(&dst).expect("store");
    let mut modified = original_scene.clone();
    modified.extend_from_slice(br#" "#);
    // Rename the scene title in place: a real document edit.
    let text = String::from_utf8(modified)
        .unwrap()
        .replace("\"Main\"", "\"MainEditada\"");
    store
        .write("scenes/main.scene.json", text.as_bytes(), true)
        .expect("modify copy");
    let changed = plan_at(&dst, &template);
    assert_ne!(
        changed.fingerprint, reopened.fingerprint,
        "edit invalidates plan"
    );

    store
        .write("scenes/main.scene.json", &original_scene, true)
        .expect("undo edit");
    let restored = plan_at(&dst, &template);
    assert_eq!(
        restored.fingerprint, reopened.fingerprint,
        "undo restores identity"
    );

    let _ = std::fs::remove_dir_all(&base);
}

/// AC3 (negative): a missing mandatory resource blocks with every
/// origin named; a linked credential-shaped file fails closed.
#[test]
fn ac3_missing_dependency_blocks_and_forbidden_link_fails_closed() {
    let base = temp_root("ac3");
    let template = base.join("tpl-player");
    std::fs::write(&template, b"player").unwrap();

    let broken = base.join("broken");
    write_fixture(&broken);
    std::fs::remove_file(broken.join("resources/hero.png")).unwrap();
    let plan = plan_at(&broken, &template);
    assert!(plan.is_blocked(), "missing mandatory resource must block");
    let diag = plan
        .diagnostics
        .iter()
        .find(|d| {
            d.kind == PlanDiagnosticKind::MissingFile && d.reference.as_deref() == Some("hero.png")
        })
        .expect("missing_file diagnostic names hero.png");
    assert_eq!(
        diag.origin_path.as_deref(),
        Some("assets/characters/hero.asset.json")
    );
    let dep = plan
        .dependencies
        .iter()
        .find(|d| d.kind == "resource" && d.reference == "hero.png")
        .expect("unresolved resource dep");
    assert!(!dep.resolved);
    let origins: Vec<&str> = dep.origins.iter().map(|o| o.path.as_str()).collect();
    assert_eq!(
        origins,
        [
            "assets/characters/hero.asset.json",
            "scenes/main.scene.json",
            "scenes/segunda.scene.json"
        ],
        "every use is named"
    );

    // Credential-shaped but present and linked: the copy set refuses.
    let secret = base.join("secret");
    write_fixture(&secret);
    write(&secret, "resources/api_token.png", b"png");
    let scene = std::fs::read(secret.join("scenes/segunda.scene.json")).unwrap();
    let text = String::from_utf8(scene)
        .unwrap()
        .replace("hero.png", "api_token.png");
    write(&secret, "scenes/segunda.scene.json", text.as_bytes());
    let plan_secret = plan_at(&secret, &template);
    match collect_files(&plan_secret) {
        Err(GameBuildError::ForbiddenInclusion(message)) => {
            assert!(
                message.contains("api_token.png"),
                "forbidden error names the file: {message}"
            );
        }
        other => panic!("expected ForbiddenInclusion, got {other:?}"),
    }

    let _ = std::fs::remove_dir_all(&base);
}

fn hero_png_origins(plan: &editor_application::doctor::game_plan::GamePlan) -> Vec<String> {
    let dep = plan
        .dependencies
        .iter()
        .find(|d| d.kind == "resource" && d.reference == "hero.png")
        .expect("shared hero.png dep");
    assert!(dep.resolved);
    dep.origins.iter().map(|o| o.path.clone()).collect()
}

fn texture_doc(
    scene_id: &str,
    entity_name: &str,
    texture_path: &str,
) -> editor_model::SceneDocument {
    use editor_model::ids::{LocalId, StableId};
    use editor_model::schema::ComponentTypeId;
    let entity_id = format!("{entity_name}_id");
    editor_model::SceneDocument {
        version: "0.1".to_string(),
        scene_id: scene_id.to_string(),
        name: scene_id.to_string(),
        entities: vec![editor_model::Entity {
            id: StableId::new(entity_id.clone()),
            local_id: LocalId::new(entity_id),
            name: entity_name.to_string(),
            parent: None,
            components: vec![editor_model::ComponentInstance {
                type_id: ComponentTypeId("editor.TextureRef".to_string()),
                values: json!({"path": texture_path}),
            }],
            extension_data: Default::default(),
        }],
        instances: Default::default(),
        extension_data: Default::default(),
    }
}

/// AC4: shared uses read the same in source and copy; a partial
/// `.bsn` derived file never enters the copy set and never replaces
/// the scene JSON; renaming a copied resource through the B05 catalog
/// preserves its persistent editable ID (the instance pin above stays
/// an execution reference, not the identity).
#[test]
fn ac4_shared_uses_survive_copy_bsn_partial_and_rename() {
    let base = temp_root("ac4");
    let src = base.join("src");
    let dst = base.join("dst");
    let template = base.join("tpl-player");
    std::fs::write(&template, b"player").unwrap();
    write_fixture(&src);
    // Partial derived export sitting beside the original scene.
    write(&src, "scenes/main.bsn", b"BSN-PARTIAL-GARBAGE");

    let plan_src = plan_at(&src, &template);
    assert!(
        !plan_src.is_blocked(),
        "diagnostics: {:?}",
        plan_src.diagnostics
    );
    let files = collect_files(&plan_src).expect("collect");
    assert!(
        !files.iter().any(|f| f.ends_with(".bsn")),
        "derived .bsn must not enter the editable copy set: {files:?}"
    );
    copy_collect_set(&src, &dst, &files);
    assert!(
        !dst.join("scenes/main.bsn").exists(),
        "partial .bsn must not ship as a replacement"
    );
    assert_eq!(
        std::fs::read(dst.join("scenes/main.scene.json")).unwrap(),
        std::fs::read(src.join("scenes/main.scene.json")).unwrap(),
        "original scene JSON byte-identical after transfer"
    );

    let plan_dst = plan_at(&dst, &template);
    assert_eq!(plan_dst.fingerprint, plan_src.fingerprint);
    let expected = vec![
        "assets/characters/hero.asset.json".to_string(),
        "scenes/main.scene.json".to_string(),
        "scenes/segunda.scene.json".to_string(),
    ];
    assert_eq!(hero_png_origins(&plan_src), expected, "source uses");
    assert_eq!(hero_png_origins(&plan_dst), expected, "derived-copy uses");

    // B05 rename leg on documents in the copied shape: persistent ID
    // and version survive; only the logical label moves.
    use editor_application::reimport::{
        compute_fingerprint, find_asset_uses, rename_managed_resource, save_sidecar,
    };
    use editor_model::external_source::{
        ExternalSource, ExternalSourceKind, OwnershipRule, SourceMapping,
    };
    use editor_model::importer::ImporterVersion;
    use editor_model::scene_asset::SceneAssetRole;
    use editor_model::scene_asset_catalog::{SceneAssetCatalog, SceneAssetCatalogEntry};
    use editor_model::time::Timestamp;

    let store = InMemoryProjectStore::new();
    store.write("imports/hero.png", b"png-v1", true).unwrap();
    save_sidecar(
        &store,
        "textures/hero.png",
        &ExternalSource {
            kind: ExternalSourceKind::Aseprite,
            source_uri: "imports/hero.png".to_string(),
            fingerprint: compute_fingerprint(b"png-v1"),
            importer_id: "builtin.png815".to_string(),
            importer_version: ImporterVersion::new(1, 0, 0),
            last_import_time: Timestamp(0),
            mappings: vec![SourceMapping::new(
                "frame:0",
                "textures/hero.png",
                OwnershipRule::SourceOwned,
            )],
            ownership_rules: vec![],
            schema_version: 1,
            conflict_policy: None,
        },
    )
    .unwrap();

    let mut catalog = SceneAssetCatalog::new();
    catalog
        .register(SceneAssetCatalogEntry {
            asset_id: "id_png_hero".to_string(),
            logical_path: "textures/hero.png".to_string(),
            role: SceneAssetRole::Actor,
            current_version: 3,
            tags: vec![],
            created_at: 0,
            updated_at: 0,
            preview_resource: None,
        })
        .unwrap();
    let mut docs = vec![
        texture_doc("main", "player", "textures/hero.png"),
        texture_doc("segunda", "player", "textures/hero.png"),
    ];
    assert_eq!(find_asset_uses(&docs, "textures/hero.png").len(), 2);

    let outcome = rename_managed_resource(
        &mut catalog,
        &mut docs,
        &store,
        "id_png_hero",
        "textures/hero-renamed.png",
    )
    .expect("rename on copied documents succeeds");
    assert_eq!(
        outcome.asset_id, "id_png_hero",
        "editable identity preserved"
    );
    assert_eq!(outcome.rewritten_uses.len(), 2, "both derived uses follow");
    let entry = catalog.get("id_png_hero").expect("same ID after rename");
    assert_eq!(entry.current_version, 3, "version untouched by rename");
    assert_eq!(entry.logical_path, "textures/hero-renamed.png");
    assert_eq!(
        find_asset_uses(&docs, "textures/hero-renamed.png").len(),
        2,
        "uses readable under the new label"
    );
    assert!(find_asset_uses(&docs, "textures/hero.png").is_empty());

    let _ = std::fs::remove_dir_all(&base);
}
