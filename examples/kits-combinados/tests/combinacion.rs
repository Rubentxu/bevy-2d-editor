//! TASK-597 (KIT-02 R22) tests for combining two kits that reuse
//! one built-in recipe.
//!
//! The main test drives [`kits_combinados::run_combination`]
//! in-process over a temp project and asserts every acceptance
//! verdict of the report; the clash test isolates the
//! no-partial-writes guarantee. Per-tick evidence with the
//! shipped `play-scene` runner is recorded in README.md (the
//! runner is a workspace artifact, not a consumer dependency).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use kits_combinados::{CombineRequest, HISTORICO_VERSION, KIT_DOS, run_combination};

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Unique temp project directory, removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "kits-combinados-{tag}-{}-{n}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("temp project dir");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn example_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn combinacion_completa_task597() {
    let dir = TempDir::new("full");
    let request = CombineRequest::new(dir.path().to_path_buf(), example_root());
    let report = run_combination(&request).expect("combination must succeed in-process");

    // AC1 compatibles: the shared builtin recipe composes.
    assert_eq!(
        report.installed_pair,
        vec![
            "kit.combinados.dos".to_string(),
            "kit.combinados.uno".to_string()
        ],
        "both kits installed: {:?}",
        report.installed_pair
    );
    // AC1 incompatible: typed conflict, zero partial writes.
    assert!(
        report.clash_conflict.contains("combinados/uno/hero"),
        "clash must name the disputed asset: {}",
        report.clash_conflict
    );
    assert!(report.clash_store_unchanged);

    // AC2: historical version still reads; gallery names the gap.
    assert_eq!(report.historico_version_read, HISTORICO_VERSION);
    assert!(
        report.gallery_missing_dep_blocker.contains("kit.fantasma"),
        "gallery must name the missing dependency: {}",
        report.gallery_missing_dep_blocker
    );
    assert!(report.gallery_preview_wrote_nothing);

    // Both instances jumped and landed per tick. Continuous
    // theory apex is v^2 / (2g): 650^2/2800 = 150.9,
    // 900^2/2800 = 289.3; the 1/60 s discrete integrator lands
    // a few units below theory (measured 145.5 for A).
    for (label, inst, expected_apex) in [
        ("A", &report.instance_a, 150.9),
        ("B", &report.instance_b, 289.3),
    ] {
        assert!(
            inst.play.landed,
            "instance {label} must land: {:?}",
            inst.play
        );
        assert!(
            (inst.play.apex_height - expected_apex).abs() < 8.0,
            "instance {label} apex {} != theory {expected_apex} (discrete step)",
            inst.play.apex_height
        );
        assert!(inst.play.air_steps > 10, "instance {label} trace too short");
    }
    assert_ne!(report.instance_a.revision, report.instance_b.revision);
    assert_ne!(report.instance_a.scene_id, report.instance_b.scene_id);

    // Independence: mutating A grows A's apex and leaves B's
    // stored bytes and apex untouched.
    assert_eq!(report.mutated_a_jump_velocity, 1100.0);
    assert!(
        report.mutated_a_apex > report.instance_a.play.apex_height + 100.0,
        "mutated apex {} must clearly exceed original {}",
        report.mutated_a_apex,
        report.instance_a.play.apex_height
    );
    assert!(report.b_bytes_unchanged_by_mutation);
    assert!(report.b_apex_unchanged_by_mutation);

    // AC3: hand edit survives kit-uno removal; kit-dos remains;
    // removing a depended-upon kit is refused by name.
    assert!(report.manual_edit_preserved_on_uninstall);
    assert!(
        report.dependent_refusal.contains("kit.combinados.tres"),
        "refusal must name the dependent: {}",
        report.dependent_refusal
    );
    assert_eq!(report.final_kit_ids, vec![KIT_DOS.to_string()]);
}

#[test]
fn clash_install_writes_nothing() {
    use editor_application::design_lens::{ComposeError, install_kit_checked};
    use editor_application::extension::ExtensionRegistry;
    use editor_application::extension::kit::installed_kit_path;
    use editor_application::scene_service::SceneService;

    let dir = TempDir::new("clash");
    let service = SceneService::open_project(dir.path()).expect("open temp project");
    let store = service.store().clone();
    let mut registry = ExtensionRegistry::with_builtins();
    let uno =
        std::fs::read(example_root().join("kits/kit-uno/kit.json")).expect("uno fixture exists");
    install_kit_checked(store.as_ref(), &mut registry, &uno).expect("uno installs");
    let before = store
        .read(&installed_kit_path("kit.combinados.uno"))
        .expect("uno manifest stored");

    // Same asset logical_path as uno -> typed conflict, no writes.
    let clash = serde_json::json!({
        "format_version": 1,
        "id": "kit.combinados.clash2",
        "version": "1.0.0",
        "required_domain_version": "0.1",
        "dependencies": [{ "id": "builtin.logic-recipes", "min_version": "0.92.0" }],
        "capabilities": [{ "kind": "commands", "description": "clash probe" }],
        "permissions": [{ "area": "commands", "scope": "write" }],
        "content": {
            "functions": ["clash2Fn"],
            "recipes": ["platformer_jump"],
            "assets": [{ "logical_path": "combinados/uno/hero", "path": "assets/x.json" }]
        }
    });
    let clash_bytes = serde_json::to_vec(&clash).unwrap();
    let err = install_kit_checked(store.as_ref(), &mut registry, &clash_bytes)
        .expect_err("clash must be refused");
    assert!(
        matches!(err, ComposeError::Conflicts(_)),
        "expected typed conflicts, got {err:?}"
    );
    assert_eq!(
        store
            .read(&installed_kit_path("kit.combinados.uno"))
            .expect("uno manifest still stored"),
        before,
        "uno manifest must be byte-identical after refused clash"
    );
    assert!(
        !store
            .exists(&installed_kit_path("kit.combinados.clash2"))
            .expect("exists check"),
        "clash kit must not be persisted"
    );
}
