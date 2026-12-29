//! TASK-577 (PG-04 R16) focal tests for the dry-run `game.plan`.
//!
//! Covers: indirect (transitive) dependency, shared resource
//! aggregation, paths with spaces, invalid start scene, the real
//! LUMI campaign project (`examples/lumi/campana`), a generic
//! project with no fixed store paths, plan invalidation when a
//! dependency changes, dry-run CLI purity, and the diagnostic
//! vocabulary (plugin / controller / graphic / duplicate /
//! format / template / semantic loss).
//!
//! Run: `CARGO_TARGET_DIR=$PWD/target bld rust cargo test -p editor-application --test game_plan`

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use editor_application::adapters::in_memory::InMemoryProjectStore;
use editor_application::doctor::game_plan::{
    GamePlanRequest, PlanDiagnosticKind, TemplateRequest, build_game_plan, fingerprint_is_current,
};
use editor_application::doctor::game_plan_cli::execute as plan_execute;
use editor_application::ports::project_store::ProjectStore;
use serde_json::{Value, json};

fn store_with(files: &[(&str, Vec<u8>)]) -> InMemoryProjectStore {
    let store = InMemoryProjectStore::new();
    for (path, bytes) in files {
        store.write(path, bytes, true).expect("seed write");
    }
    store
}

fn request_with_store_template() -> GamePlanRequest {
    GamePlanRequest {
        template: Some(TemplateRequest::StorePath("tpl/player".to_string())),
        ..Default::default()
    }
}

fn scene_json(scene_id: &str, entities: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "version": "0.1",
        "scene_id": scene_id,
        "name": scene_id,
        "entities": entities,
    }))
    .expect("scene json")
}

fn entity(id: &str, components: Value) -> Value {
    json!({"id": id, "local_id": id, "name": id, "components": components})
}

fn component(type_id: &str, values: Value) -> Value {
    json!({"type_id": type_id, "values": values})
}

fn has_kind(
    plan: &editor_application::doctor::game_plan::GamePlan,
    kind: PlanDiagnosticKind,
) -> bool {
    plan.diagnostics.iter().any(|d| d.kind == kind)
}

const PROJECT_MAIN: &[u8] =
    br#"{"version":"0.1","name":"Test","scenes":["main"],"active_scene":"main"}"#;

/// Indirect dependency: scene --instance--> scene asset
/// --components--> resource + logic graph. The resource origin
/// must be the asset body, proving transitivity.
#[test]
fn indirect_dependency_resolves_transitively() {
    let scene = serde_json::to_vec(&json!({
        "version": "0.1",
        "scene_id": "main",
        "name": "Main",
        "entities": [],
        "instances": {
            "inst1": {
                "instance_id": "inst1",
                "asset_ref": "characters/hero",
                "asset_version_seen": 1,
                "id_map": {}
            }
        }
    }))
    .unwrap();
    let asset = serde_json::to_vec(&json!({
        "asset_id": "asset_hero",
        "logical_path": "characters/hero",
        "role": "actor",
        "version": 1,
        "entities": [{
            "local_id": "root",
            "local_path": "root",
            "name": "Hero",
            "components": [
                component("editor.Sprite2D", json!({"asset": "hero.png"})),
                component("editor.LogicBinding", json!({"asset_id": "logic/jump", "version": 1}))
            ]
        }]
    }))
    .unwrap();
    let logic = serde_json::to_vec(&json!({
        "asset_id": "logic_jump",
        "logical_path": "logic/jump",
        "version": 1,
        "nodes": [{"node_id": "n1", "role": "controller", "node_type_id": "controller.if", "field_values": {}}],
        "edges": []
    }))
    .unwrap();
    let store = store_with(&[
        ("project.json", PROJECT_MAIN.to_vec()),
        ("scenes/main.scene.json", scene),
        ("assets/characters/hero.asset.json", asset),
        ("logic_graphs/jump.logic.json", logic),
        ("resources/hero.png", b"png-bytes".to_vec()),
        ("tpl/player", b"player".to_vec()),
    ]);
    let plan = build_game_plan(&store, &request_with_store_template()).unwrap();
    assert!(!plan.is_blocked(), "diagnostics: {:?}", plan.diagnostics);

    let asset_dep = plan
        .dependencies
        .iter()
        .find(|d| d.kind == "scene_asset" && d.resolved)
        .expect("scene_asset dep");
    assert_eq!(asset_dep.destination, "assets/characters/hero.asset.json");
    assert_eq!(asset_dep.variant.as_deref(), Some("asset_version_seen=1"));

    let resource = plan
        .dependencies
        .iter()
        .find(|d| d.kind == "resource" && d.reference == "hero.png")
        .expect("transitive resource dep");
    assert!(resource.resolved);
    assert_eq!(resource.destination, "resources/hero.png");
    assert_eq!(
        resource.origins[0].path, "assets/characters/hero.asset.json",
        "resource origin is the asset body (transitive hop)"
    );

    let logic_dep = plan
        .dependencies
        .iter()
        .find(|d| d.kind == "logic_graph")
        .expect("logic dep");
    assert!(logic_dep.resolved);
    assert_eq!(logic_dep.destination, "logic_graphs/jump.logic.json");
}

/// Shared resource: two scenes referencing the same file produce
/// one aggregated dependency with both origins.
#[test]
fn shared_resource_aggregates_origins() {
    let sprite = |asset: &str| component("editor.Sprite2D", json!({"asset": asset}));
    let store = store_with(&[
        (
            "scenes/a.scene.json",
            scene_json("a", json!([entity("e1", json!([sprite("shared.png")]))])),
        ),
        (
            "scenes/b.scene.json",
            scene_json("b", json!([entity("e1", json!([sprite("shared.png")]))])),
        ),
        ("resources/shared.png", b"png".to_vec()),
        ("tpl/player", b"player".to_vec()),
    ]);
    let plan = build_game_plan(&store, &request_with_store_template()).unwrap();
    let resources: Vec<_> = plan
        .dependencies
        .iter()
        .filter(|d| d.kind == "resource")
        .collect();
    assert_eq!(
        resources.len(),
        1,
        "shared resource aggregates: {resources:?}"
    );
    assert_eq!(resources[0].destination, "resources/shared.png");
    assert_eq!(resources[0].origins.len(), 2);
    let origin_paths: Vec<&str> = resources[0]
        .origins
        .iter()
        .map(|o| o.path.as_str())
        .collect();
    assert_eq!(origin_paths, ["scenes/a.scene.json", "scenes/b.scene.json"]);
}

/// Invalid start scene: `active_scene` names a missing scene.
/// The diagnostic blocks; the plan falls back to the first scene.
#[test]
fn invalid_start_scene_is_blocking() {
    let project = br#"{"version":"0.1","name":"Test","scenes":["main"],"active_scene":"ghost"}"#;
    let store = store_with(&[
        ("project.json", project.to_vec()),
        ("scenes/main.scene.json", scene_json("main", json!([]))),
        ("tpl/player", b"player".to_vec()),
    ]);
    let plan = build_game_plan(&store, &request_with_store_template()).unwrap();
    let diag = plan
        .diagnostics
        .iter()
        .find(|d| d.kind == PlanDiagnosticKind::InvalidStartScene)
        .expect("invalid_start_scene diagnostic");
    assert!(diag.blocking);
    assert_eq!(diag.reference.as_deref(), Some("ghost"));
    assert_eq!(diag.origin_path.as_deref(), Some("project.json"));
    assert_eq!(diag.origin_ref.as_deref(), Some("active_scene"));
    assert!(plan.is_blocked());
    assert_eq!(
        plan.start_scene.as_ref().expect("fallback start").scene_id,
        "main"
    );
}

/// Real LUMI campaign (examples/lumi/campana): shape-discovered
/// despite the non-canonical layout. `lumi.png` is genuinely
/// absent from the campaign folder (it lives under examples/lumi/
/// arte and in the SDK project), so the plan must report it
/// missing while resolving the 8-scene chain and declared audio.
#[test]
fn lumi_campana_resolves_real_project() {
    use editor_application::adapters::filesystem::FilesystemProjectStore;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/lumi/campana");
    let template = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/lumi/arte/lumi.png");
    assert!(root.is_dir(), "LUMI campana at {}", root.display());
    let store = FilesystemProjectStore::new(&root).expect("store");
    let request = GamePlanRequest {
        template: Some(TemplateRequest::HostPath(template)),
        ..Default::default()
    };
    let plan = build_game_plan(&store, &request).unwrap();
    assert_eq!(plan.manifest_kind, "campaign");
    assert_eq!(plan.manifest_path.as_deref(), Some("campana.json"));
    let ids: Vec<&str> = plan.scenes.iter().map(|s| s.scene_id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "nivel-1", "nivel-2", "nivel-3", "nivel-4", "nivel-5", "nivel-6", "nivel-7", "nivel-8"
        ]
    );
    assert_eq!(
        plan.start_scene.as_ref().expect("start").scene_id,
        "nivel-1"
    );
    assert_eq!(plan.transitions.len(), 7);
    assert!(plan.transitions.iter().all(|t| t.via == "campaign_next"));

    for sound in [
        "audio/salto.wav",
        "audio/recogida.wav",
        "audio/victoria.wav",
    ] {
        let dep = plan
            .dependencies
            .iter()
            .find(|d| d.kind == "resource" && d.destination == sound)
            .unwrap_or_else(|| panic!("declared audio dep {sound}"));
        assert!(dep.resolved, "{sound} resolved");
    }
    let sprite = plan
        .dependencies
        .iter()
        .find(|d| d.kind == "resource" && d.reference == "lumi.png")
        .expect("lumi.png dep");
    assert!(!sprite.resolved, "lumi.png is absent from campana/");
    assert!(has_kind(&plan, PlanDiagnosticKind::MissingFile));
    assert!(has_kind(&plan, PlanDiagnosticKind::SemanticLoss));
    assert!(
        !plan.diagnostics.iter().any(|d| matches!(
            d.kind,
            PlanDiagnosticKind::UnsupportedPlugin
                | PlanDiagnosticKind::UnsupportedController
                | PlanDiagnosticKind::UnsupportedGraphic
                | PlanDiagnosticKind::MissingTemplate
        )),
        "unexpected blocking kinds: {:?}",
        plan.diagnostics
    );

    let again = build_game_plan(&store, &request).unwrap();
    assert_eq!(plan.fingerprint, again.fingerprint, "deterministic plan");
}

/// TASK-750: a nested subproject is a separate project root, not
/// part of the container's snapshot. The container plan must classify
/// only its own scenes (no duplicate id, no nested input paths), and
/// the same subproject opened as its own root must still resolve its
/// scenes standalone.
#[test]
fn nested_subproject_is_excluded_from_container_and_resolves_standalone() {
    use editor_application::adapters::filesystem::FilesystemProjectStore;
    let root = temp_project_dir("nested-subproject");
    let nested = root.join("gravedad/project");
    std::fs::create_dir_all(root.join("scenes")).unwrap();
    std::fs::create_dir_all(root.join("tpl")).unwrap();
    std::fs::create_dir_all(nested.join("scenes")).unwrap();
    std::fs::create_dir_all(nested.join("tpl")).unwrap();
    std::fs::write(root.join("tpl/player"), b"player").unwrap();
    std::fs::write(nested.join("tpl/player"), b"player").unwrap();
    std::fs::write(
        root.join("project.json"),
        br#"{"version":"0.1","name":"Root","scenes":["shared"],"active_scene":"shared"}"#,
    )
    .unwrap();
    std::fs::write(
        root.join("scenes/shared.scene.json"),
        scene_json("shared", json!([entity("root-e1", json!([]))])),
    )
    .unwrap();
    std::fs::write(
        nested.join("project.json"),
        br#"{"version":"0.1","name":"Nested","scenes":["shared"],"active_scene":"shared"}"#,
    )
    .unwrap();
    std::fs::write(
        nested.join("scenes/shared.scene.json"),
        scene_json(
            "shared",
            json!([
                entity("nested-e1", json!([])),
                entity("nested-e2", json!([]))
            ]),
        ),
    )
    .unwrap();

    let store = FilesystemProjectStore::new(&root).expect("root store");
    let plan = build_game_plan(&store, &request_with_store_template()).unwrap();
    let ids: Vec<&str> = plan.scenes.iter().map(|s| s.scene_id.as_str()).collect();
    assert_eq!(ids, ["shared"], "only the root project's scene resolves");
    assert_eq!(plan.scenes[0].path, "scenes/shared.scene.json");
    assert_eq!(plan.scenes[0].entity_count, 1, "root scene body wins");
    assert_eq!(
        plan.start_scene.as_ref().expect("start").path,
        "scenes/shared.scene.json"
    );
    assert!(
        !has_kind(&plan, PlanDiagnosticKind::DuplicateId),
        "nested subproject scene must not collide: {:?}",
        plan.diagnostics
    );
    assert!(
        plan.diagnostics.iter().all(|d| !d
            .origin_path
            .as_deref()
            .is_some_and(|p| p.starts_with("gravedad/project/"))),
        "no diagnostics from nested subproject: {:?}",
        plan.diagnostics
    );
    assert!(
        plan.inputs
            .iter()
            .all(|input| !input.path.starts_with("gravedad/project/")),
        "nested files must not enter plan inputs: {:?}",
        plan.inputs
    );

    // The nested subproject is usable standalone when it is the root.
    let nested_store = FilesystemProjectStore::new(&nested).expect("nested store");
    let nested_plan = build_game_plan(&nested_store, &request_with_store_template()).unwrap();
    assert_eq!(
        nested_plan
            .scenes
            .iter()
            .map(|s| s.scene_id.as_str())
            .collect::<Vec<_>>(),
        ["shared"]
    );
    assert_eq!(nested_plan.scenes[0].path, "scenes/shared.scene.json");
    assert_eq!(
        nested_plan.scenes[0].entity_count, 2,
        "standalone nested root resolves its own scene body"
    );

    let _ = std::fs::remove_dir_all(&root);
}

/// Generic project with no fixed store paths: custom scene dir,
/// custom manifest name, custom audio dir. Discovery is by JSON
/// shape, so nothing here assumes `scenes/` or `campana.json`.
#[test]
fn generic_project_without_fixed_paths() {
    let manifest = serde_json::to_vec(&json!({
        "title": "Mi campaña",
        "levels": [
            {"id": "intro", "next": "boss"},
            {"id": "boss"}
        ],
        "audio": {"sounds": {"hit": {"file": "sonidos/hit.wav"}}}
    }))
    .unwrap();
    let sprite = component("editor.Sprite2D", json!({"asset": "retrato.png"}));
    let store = store_with(&[
        ("mi-campana.json", manifest),
        (
            "niveles/intro.scene.json",
            scene_json("intro", json!([entity("p", json!([sprite]))])),
        ),
        ("niveles/boss.scene.json", scene_json("boss", json!([]))),
        ("sonidos/hit.wav", b"wav".to_vec()),
        ("resources/retrato.png", b"png".to_vec()),
        ("tpl/player", b"player".to_vec()),
    ]);
    let plan = build_game_plan(&store, &request_with_store_template()).unwrap();
    assert!(!plan.is_blocked(), "diagnostics: {:?}", plan.diagnostics);
    assert_eq!(plan.manifest_kind, "campaign");
    let ids: Vec<&str> = plan.scenes.iter().map(|s| s.scene_id.as_str()).collect();
    assert_eq!(ids, ["intro", "boss"]);
    assert_eq!(plan.start_scene.as_ref().expect("start").scene_id, "intro");
    assert_eq!(plan.transitions.len(), 1);
    let audio = plan
        .dependencies
        .iter()
        .find(|d| d.destination == "sonidos/hit.wav")
        .expect("declared audio dep");
    assert!(audio.resolved);
    assert_eq!(audio.origins[0].path, "mi-campana.json");
    assert_eq!(audio.origins[0].reference, "audio.sounds.hit.file");
}

/// Changing a dependency invalidates the plan; changing an
/// unrelated file does not.
#[test]
fn changing_a_dependency_invalidates_the_plan() {
    let sprite = component("editor.Sprite2D", json!({"asset": "hero.png"}));
    let store = store_with(&[
        ("project.json", PROJECT_MAIN.to_vec()),
        (
            "scenes/main.scene.json",
            scene_json("main", json!([entity("e1", json!([sprite]))])),
        ),
        ("resources/hero.png", b"version-1".to_vec()),
        ("tpl/player", b"player".to_vec()),
    ]);
    let request = request_with_store_template();
    let plan = build_game_plan(&store, &request).unwrap();
    assert!(fingerprint_is_current(&store, &request, &plan).unwrap());

    store
        .write("resources/hero.png", b"version-2", true)
        .unwrap();
    assert!(
        !fingerprint_is_current(&store, &request, &plan).unwrap(),
        "dependency change must invalidate"
    );
    let plan2 = build_game_plan(&store, &request).unwrap();
    assert_ne!(plan.fingerprint, plan2.fingerprint);

    store.write("notas.txt", b"unrelated", true).unwrap();
    let plan3 = build_game_plan(&store, &request).unwrap();
    assert_eq!(
        plan2.fingerprint, plan3.fingerprint,
        "unrelated file is not a plan input"
    );
}

/// Diagnostic vocabulary: unsupported plugin component.
#[test]
fn unsupported_plugin_is_blocking() {
    let store = store_with(&[
        (
            "scenes/main.scene.json",
            scene_json(
                "main",
                json!([entity(
                    "e1",
                    json!([component("plugin.Missing", json!({}))])
                )]),
            ),
        ),
        ("tpl/player", b"player".to_vec()),
    ]);
    let plan = build_game_plan(&store, &request_with_store_template()).unwrap();
    let diag = plan
        .diagnostics
        .iter()
        .find(|d| d.kind == PlanDiagnosticKind::UnsupportedPlugin)
        .expect("unsupported_plugin");
    assert!(diag.blocking);
    assert_eq!(diag.reference.as_deref(), Some("plugin.Missing"));
    assert_eq!(
        diag.origin_ref.as_deref(),
        Some("entities[e1].components[plugin.Missing]")
    );
}

/// Diagnostic vocabulary: rust-controller logic node.
#[test]
fn unsupported_controller_is_blocking() {
    let logic = serde_json::to_vec(&json!({
        "asset_id": "logic_jump",
        "logical_path": "logic/jump",
        "version": 1,
        "nodes": [{
            "node_id": "c1",
            "role": "controller",
            "node_type_id": "rust-controller",
            "controller_id": "acme.jump_controller",
            "field_values": {}
        }],
        "edges": []
    }))
    .unwrap();
    let store = store_with(&[
        (
            "scenes/main.scene.json",
            scene_json(
                "main",
                json!([entity(
                    "e1",
                    json!([component(
                        "editor.LogicBinding",
                        json!({"asset_id": "logic/jump"})
                    )])
                )]),
            ),
        ),
        ("logic_graphs/jump.logic.json", logic),
        ("tpl/player", b"player".to_vec()),
    ]);
    let plan = build_game_plan(&store, &request_with_store_template()).unwrap();
    let diag = plan
        .diagnostics
        .iter()
        .find(|d| d.kind == PlanDiagnosticKind::UnsupportedController)
        .expect("unsupported_controller");
    assert!(diag.blocking);
    assert_eq!(diag.reference.as_deref(), Some("acme.jump_controller"));
}

/// Diagnostic vocabulary: duplicate scene id and incompatible
/// format version, in two minimal stores.
#[test]
fn duplicate_id_and_incompatible_format_are_blocking() {
    let dup = store_with(&[
        ("scenes/a.scene.json", scene_json("same", json!([]))),
        ("scenes/b.scene.json", scene_json("same", json!([]))),
        ("tpl/player", b"player".to_vec()),
    ]);
    let plan = build_game_plan(&dup, &request_with_store_template()).unwrap();
    assert!(has_kind(&plan, PlanDiagnosticKind::DuplicateId));
    assert!(
        plan.diagnostics
            .iter()
            .filter(|d| d.kind == PlanDiagnosticKind::DuplicateId)
            .all(|d| d.blocking)
    );

    let future = serde_json::to_vec(&json!({
        "version": "9.9", "scene_id": "main", "name": "Main", "entities": []
    }))
    .unwrap();
    let store = store_with(&[
        ("scenes/main.scene.json", future),
        ("tpl/player", b"player".to_vec()),
    ]);
    let plan = build_game_plan(&store, &request_with_store_template()).unwrap();
    let diag = plan
        .diagnostics
        .iter()
        .find(|d| d.kind == PlanDiagnosticKind::IncompatibleFormat)
        .expect("incompatible_format");
    assert!(diag.blocking);
    assert_eq!(diag.reference.as_deref(), Some("9.9"));
}

/// Diagnostic vocabulary: destination without template blocks;
/// semantic loss (editorial-only component) only warns.
#[test]
fn missing_template_blocks_but_semantic_loss_warns() {
    let store = store_with(&[(
        "scenes/main.scene.json",
        scene_json(
            "main",
            json!([entity(
                "e1",
                json!([component("editor.Visible", json!({"visible": true}))])
            )]),
        ),
    )]);
    let plan = build_game_plan(&store, &GamePlanRequest::default()).unwrap();
    let template_diag = plan
        .diagnostics
        .iter()
        .find(|d| d.kind == PlanDiagnosticKind::MissingTemplate)
        .expect("missing_template");
    assert!(template_diag.blocking);
    let loss = plan
        .diagnostics
        .iter()
        .find(|d| d.kind == PlanDiagnosticKind::SemanticLoss)
        .expect("semantic_loss");
    assert!(!loss.blocking);
    assert_eq!(loss.reference.as_deref(), Some("editor.Visible"));

    // With a template the same project is distributable: the
    // warning remains, the block is gone.
    store.write("tpl/player", b"player", true).unwrap();
    let plan = build_game_plan(&store, &request_with_store_template()).unwrap();
    assert!(!plan.is_blocked());
    assert!(has_kind(&plan, PlanDiagnosticKind::SemanticLoss));
}

/// Diagnostic vocabulary: unsupported graphic format.
#[test]
fn unsupported_graphic_format_is_blocking() {
    let store = store_with(&[
        (
            "scenes/main.scene.json",
            scene_json(
                "main",
                json!([entity(
                    "e1",
                    json!([component("editor.Sprite2D", json!({"asset": "anim.gif"}))])
                )]),
            ),
        ),
        ("resources/anim.gif", b"gif".to_vec()),
        ("tpl/player", b"player".to_vec()),
    ]);
    let plan = build_game_plan(&store, &request_with_store_template()).unwrap();
    let diag = plan
        .diagnostics
        .iter()
        .find(|d| d.kind == PlanDiagnosticKind::UnsupportedGraphic)
        .expect("unsupported_graphic");
    assert!(diag.blocking);
    assert_eq!(diag.reference.as_deref(), Some("anim.gif"));
}

// ---- filesystem helpers (spaces + dry run) ----

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_project_dir(tag: &str) -> PathBuf {
    let n = TEMP_COUNTER.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("gameplan-test-{tag}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp project dir");
    dir
}

fn tree_snapshot(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("read_dir") {
            let entry = entry.expect("dir entry");
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else {
                let relative = path
                    .strip_prefix(root)
                    .expect("relative")
                    .to_string_lossy()
                    .replace('\\', "/");
                out.insert(relative, std::fs::read(&path).expect("read file"));
            }
        }
    }
    out
}

/// Paths with spaces: project dir, scene path and resource name
/// all carry spaces and still resolve.
#[test]
fn paths_with_spaces_resolve() {
    use editor_application::adapters::filesystem::FilesystemProjectStore;
    let root = temp_project_dir("con espacios");
    let scene_dir = root.join("my levels");
    std::fs::create_dir_all(&scene_dir).unwrap();
    std::fs::create_dir_all(root.join("resources")).unwrap();
    std::fs::create_dir_all(root.join("tpl")).unwrap();
    std::fs::write(root.join("tpl/player"), b"player").unwrap();
    std::fs::write(root.join("resources/mi sprite.png"), b"png").unwrap();
    let sprite = component("editor.Sprite2D", json!({"asset": "mi sprite.png"}));
    std::fs::write(
        scene_dir.join("main scene.scene.json"),
        scene_json("main", json!([entity("e1", json!([sprite]))])),
    )
    .unwrap();

    let store = FilesystemProjectStore::new(&root).expect("store");
    let plan = build_game_plan(&store, &request_with_store_template()).unwrap();
    assert!(!plan.is_blocked(), "diagnostics: {:?}", plan.diagnostics);
    let dep = plan
        .dependencies
        .iter()
        .find(|d| d.kind == "resource")
        .expect("resource dep");
    assert!(dep.resolved);
    assert_eq!(dep.destination, "resources/mi sprite.png");
    assert_eq!(dep.origins[0].path, "my levels/main scene.scene.json");
    let _ = std::fs::remove_dir_all(&root);
}

/// CLI dry run: executing `plan` creates/modifies nothing, and a
/// missing project dir is refused (exit 2) without creating it.
#[test]
fn cli_plan_is_a_dry_run() {
    let root = temp_project_dir("dryrun");
    std::fs::create_dir_all(root.join("scenes")).unwrap();
    std::fs::create_dir_all(root.join("resources")).unwrap();
    std::fs::write(root.join("resources/tpl.bin"), b"template").unwrap();
    std::fs::write(
        root.join("scenes/main.scene.json"),
        scene_json("main", json!([])),
    )
    .unwrap();
    let before = tree_snapshot(&root);

    let template = root
        .join("resources/tpl.bin")
        .to_string_lossy()
        .into_owned();
    let result = plan_execute(vec![
        "plan".to_string(),
        "--project-dir".to_string(),
        root.to_string_lossy().into_owned(),
        "--template".to_string(),
        template,
    ]);
    assert_eq!(result.exit_code, 0, "stderr: {}", result.stderr);
    let value: Value = serde_json::from_str(&result.stdout).expect("plan json on stdout");
    assert_eq!(value["ok"], json!(true));
    assert_eq!(value["plan"]["summary"]["scene_count"], json!(1));
    // TASK-605: same TASK-587 envelope as `editor-build-cli plan`.
    assert_eq!(value["operation"], json!("plan"));
    assert_eq!(value["phase"], json!("planned"));
    assert_eq!(value["identity"]["revision"], value["fingerprint"]);
    assert_eq!(value["next_action"], json!("build"));
    assert_eq!(value["error"], Value::Null);
    assert_eq!(tree_snapshot(&root), before, "dry run mutated the project");

    let missing = root.join("no-such-dir");
    let result = plan_execute(vec![
        "plan".to_string(),
        "--project-dir".to_string(),
        missing.to_string_lossy().into_owned(),
    ]);
    assert_eq!(result.exit_code, 2);
    assert!(!missing.exists(), "dry run must not create the project dir");
    let _ = std::fs::remove_dir_all(&root);
}
