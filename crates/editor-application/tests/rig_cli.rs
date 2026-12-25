//! TASK-238 (R05): the native rig CLI dispatch (`rig-*`
//! subcommands over `scene_cli::execute`, the exact function the
//! `editor-scene-cli` binary and the SDK persistent server's
//! `args` transport both run).
//!
//! Covered: the full rig lifecycle persisted to the project store
//! (create, bone pose, IK, weights, skin, walk bake + key edit,
//! instances) proven by reopening the stored scene, and the
//! discriminated error equivalents of the shared service —
//! `no_rig_state`, `invalid_input`, `revision_conflict` (rig
//! revision, typed fields) and the FK codes — each with its CLI
//! exit code, and every rejection leaving the stored rig
//! revision untouched. Cross-adapter state/error equivalence is
//! `rig_parity.rs`; the service contract itself is TASK-236's
//! `rig_service` test.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use editor_application::scene_cli::{ExecResult, execute};
use editor_bevy::operation_log::ProcessorApply;
use editor_model::Principal;
use editor_model::SceneDocument;
use editor_model::ids::StableId;
use editor_model::rig_contract::{RigOp, current_rig_revision, rig_revision};
use serde_json::{Value, json};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "bevy2d-rigcli-{tag}-{}-{n}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).unwrap();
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

fn run(args: &[&str]) -> ExecResult {
    execute(args.iter().map(|s| s.to_string()).collect(), ProcessorApply)
}

fn ok(args: &[&str]) -> Value {
    let out = run(args);
    assert_eq!(
        out.exit_code, 0,
        "expected success for {args:?}, stderr: {}",
        out.stderr
    );
    serde_json::from_str(&out.stdout).expect("stdout is JSON")
}

fn err(args: &[&str]) -> (i32, Value) {
    let out = run(args);
    assert_ne!(out.exit_code, 0, "expected failure for {args:?}");
    assert!(out.stdout.is_empty(), "failure writes nothing to stdout");
    let envelope: Value = serde_json::from_str(&out.stderr).expect("stderr is JSON");
    assert_eq!(envelope["ok"], json!(false));
    (out.exit_code, envelope)
}

const SCENE: &str = "scenes/main.scene.json";

fn rig_get(dir: &Path) -> Value {
    ok(&[
        "rig-get",
        "--project-dir",
        dir.to_str().unwrap(),
        "--path",
        SCENE,
    ])["rig"]
        .clone()
}

fn rig_rev(dir: &Path) -> String {
    rig_get(dir)["rig_revision"]
        .as_str()
        .expect("rig present")
        .to_string()
}

/// Facts only the template builder knows (hand position, dominant
/// weight bone, walk-track bone), read off an in-memory service
/// run with the same deterministic inputs the CLI test drives.
fn template_facts() -> (f32, f32, StableId, StableId, f32) {
    use editor_application::RigService;
    let service = RigService::new(Principal::Agent("test-facts".to_string()));
    let mut doc = SceneDocument::default();
    let created = service
        .apply_op(
            &doc,
            Some(""),
            &RigOp::CreateFromTemplateSlug {
                slug: "biped".to_string(),
                size: 180.0,
                seed: 42,
            },
        )
        .expect("template facts rig");
    editor_bevy::processor::apply(&mut doc, &created.envelope.command).expect("facts apply");
    let state = doc.rig_studio().expect("facts rig state");
    let hand = state
        .world_positions(None)
        .unwrap()
        .get(&StableId::new("hand_left"))
        .copied()
        .expect("hand_left");
    let dominant = state.skinned_mesh.as_ref().unwrap().weights[0]
        .influences
        .iter()
        .max_by(|a, b| a.weight.total_cmp(&b.weight))
        .unwrap()
        .bone
        .clone();
    let walked = service
        .apply_op(
            &doc,
            None,
            &RigOp::GenerateWalkClip {
                clip_name: "walk".to_string(),
            },
        )
        .expect("facts walk");
    let clip = walked
        .state
        .clips
        .iter()
        .find(|c| c.name == "walk")
        .expect("walk clip");
    let track = clip
        .tracks
        .iter()
        .find(|t| !t.rotation.is_empty())
        .expect("rotation track");
    (
        hand.x,
        hand.y,
        dominant,
        track.bone.clone(),
        track.rotation[0].rotation_rad,
    )
}

#[test]
fn rig_cli_lifecycle_persists_and_rejected_ops_write_nothing() {
    let dir = TempDir::new("lifecycle");
    let pd = dir.path().to_str().unwrap();
    ok(&[
        "create",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--scene-id",
        "main",
        "--name",
        "Main",
    ]);
    let (hand_x, hand_y, dominant, track_bone, track_value) = template_facts();

    // No rig yet: the read succeeds with a null revision; every
    // mutation fails `no_rig_state` (exit 3, the not-found family).
    let empty = rig_get(dir.path());
    assert_eq!(empty["rig_revision"], Value::Null);
    assert_eq!(empty["bone_count"], json!(0));
    let (code, envelope) = err(&[
        "rig-set-bone-rotation",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--bone",
        "forearm_left",
        "--rotation-rad",
        "0.3",
    ]);
    assert_eq!(code, 3);
    assert_eq!(envelope["error"]["code"], "no_rig_state");
    assert_eq!(envelope["command"], "rig-set-bone-rotation");

    // Unknown template slug: the service's invalid_input (exit 5).
    let (code, envelope) = err(&[
        "rig-create",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--slug",
        "no-such-template",
        "--size",
        "180",
    ]);
    assert_eq!(code, 5);
    assert_eq!(envelope["error"]["code"], "invalid_input");
    assert_eq!(rig_get(dir.path())["rig_revision"], Value::Null);

    // Create (expect-absent guard, bridge seed default 42).
    let created = ok(&[
        "rig-create",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--slug",
        "biped",
        "--size",
        "180",
        "--expected-revision",
        "",
    ]);
    assert_eq!(created["command"], "rig-create");
    assert_eq!(created["delta"]["changed"], json!(["rig_studio"]));
    assert_eq!(created["delta"]["before_revision"], Value::Null);
    let rev1 = created["rig_revision"].as_str().unwrap().to_string();
    assert_eq!(rev1.len(), 64);
    assert_eq!(rig_rev(dir.path()), rev1);

    // Create-over-existing under expect-absent conflicts (exit 4)
    // and changes nothing.
    let (code, envelope) = err(&[
        "rig-create",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--slug",
        "biped",
        "--size",
        "180",
        "--expected-revision",
        "",
    ]);
    assert_eq!(code, 4);
    assert_eq!(envelope["error"]["code"], "revision_conflict");
    assert_eq!(envelope["error"]["actual_revision"], rev1);
    assert_eq!(rig_rev(dir.path()), rev1);

    let rig = rig_get(dir.path());
    assert!(rig["bone_count"].as_u64().unwrap() > 10);
    assert_eq!(rig["definition_ids"].as_array().unwrap().len(), 1);
    assert_eq!(rig["instance_ids"].as_array().unwrap().len(), 1);
    let definition_id = rig["definition_ids"][0].as_str().unwrap().to_string();
    let first_instance = rig["instance_ids"][0].as_str().unwrap().to_string();

    // Bone pose + detected no-op (same value, current revision).
    let posed = ok(&[
        "rig-set-bone-rotation",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--bone",
        "forearm_left",
        "--rotation-rad",
        "0.3",
        "--expected-revision",
        &rev1,
    ]);
    // The flat pose is the selected instance's mirror, so the
    // `instances` section moves with it (service delta semantics).
    assert!(
        posed["delta"]["changed"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c == "pose")
    );
    let rev2 = posed["rig_revision"].as_str().unwrap().to_string();
    assert_ne!(rev2, rev1);
    let noop = ok(&[
        "rig-set-bone-rotation",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--bone",
        "forearm_left",
        "--rotation-rad",
        "0.3",
        "--expected-revision",
        &rev2,
    ]);
    assert_eq!(noop["delta"]["changed"], json!([]));
    assert_eq!(noop["rig_revision"], rev2);

    // Stale writer: explicit rig revision_conflict, stored rig is
    // byte-identical afterwards (revision unchanged).
    let (code, envelope) = err(&[
        "rig-set-bone-rotation",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--bone",
        "forearm_left",
        "--rotation-rad",
        "0.9",
        "--expected-revision",
        &rev1,
    ]);
    assert_eq!(code, 4);
    assert_eq!(envelope["error"]["code"], "revision_conflict");
    assert_eq!(envelope["error"]["expected_revision"], rev1);
    assert_eq!(envelope["error"]["actual_revision"], rev2);
    assert_eq!(rig_rev(dir.path()), rev2);

    // Unknown bone / skin are the model's invalid_input (exit 5).
    for bad in [
        vec!["rig-set-bone-rotation", "--bone", "no-such-bone"],
        vec!["rig-set-active-skin", "--skin", "no-such-skin"],
    ] {
        let mut args = vec![bad[0], "--project-dir", pd, "--path", SCENE];
        args.extend_from_slice(&bad[1..]);
        if bad[0] == "rig-set-bone-rotation" {
            args.extend(["--rotation-rad", "0.1"]);
        }
        args.extend(["--expected-revision", &rev2]);
        let (code, envelope) = err(&args);
        assert_eq!(code, 5, "{args:?}");
        assert_eq!(envelope["error"]["code"], "invalid_input", "{args:?}");
    }
    assert_eq!(rig_rev(dir.path()), rev2);

    // IK: solver report rides the envelope; error stays bounded.
    let ik = ok(&[
        "rig-set-ik-target",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--x",
        &(hand_x + 20.0).to_string(),
        "--y",
        &(hand_y - 15.0).to_string(),
        "--expected-revision",
        &rig_rev(dir.path()),
    ]);
    assert!(
        ik["delta"]["changed"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c == "ik_goals")
    );
    assert!(ik["ik"]["error"].as_f64().unwrap() < 30.0, "ik: {ik}");

    // Weights renormalise (dominant bone at vertex 0, raw 3.0).
    let weighted = ok(&[
        "rig-set-vertex-weight",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--vertex",
        "0",
        "--bone",
        dominant.as_str(),
        "--weight",
        "3.0",
        "--expected-revision",
        &rig_rev(dir.path()),
    ]);
    assert!(
        weighted["delta"]["changed"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c == "skinned_mesh")
    );

    // Walk bake + key edit + clear active clip.
    ok(&[
        "rig-generate-walk-clip",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--clip-name",
        "walk",
        "--expected-revision",
        &rig_rev(dir.path()),
    ]);
    let rig = rig_get(dir.path());
    assert_eq!(rig["clip_names"], json!(["walk"]));
    assert_eq!(rig["active_clip"], json!("walk"));
    ok(&[
        "rig-edit-clip-rotation-key",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--clip-name",
        "walk",
        "--bone",
        track_bone.as_str(),
        "--key-index",
        "0",
        "--rotation-rad",
        &(track_value + 0.25).to_string(),
        "--expected-revision",
        &rig_rev(dir.path()),
    ]);
    ok(&[
        "rig-set-active-clip",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--expected-revision",
        &rig_rev(dir.path()),
    ]);
    assert_eq!(rig_get(dir.path())["active_clip"], Value::Null);

    // Instances: add, pose B, select first again.
    let added = ok(&[
        "rig-add-instance",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--definition-id",
        &definition_id,
        "--instance-id",
        "hero_b",
        "--expected-revision",
        &rig_rev(dir.path()),
    ]);
    assert!(
        added["delta"]["changed"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c == "instances")
    );
    ok(&[
        "rig-set-instance-bone-rotation",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--instance-id",
        "hero_b",
        "--bone",
        "forearm_left",
        "--rotation-rad",
        "0.9",
        "--expected-revision",
        &rig_rev(dir.path()),
    ]);
    ok(&[
        "rig-select-instance",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--instance-id",
        &first_instance,
        "--expected-revision",
        &rig_rev(dir.path()),
    ]);
    let rig = rig_get(dir.path());
    assert_eq!(rig["selected_instance"], json!(first_instance));
    assert!(
        rig["instance_ids"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i == "hero_b")
    );

    // FK failures keep typedidentity fields (exit 3 family) and
    // mutate nothing.
    let rev_before = rig_rev(dir.path());
    let (code, envelope) = err(&[
        "rig-add-instance",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--definition-id",
        "no-such-def",
        "--instance-id",
        "x",
        "--expected-revision",
        &rev_before,
    ]);
    assert_eq!(code, 3);
    assert_eq!(envelope["error"]["code"], "unknown_definition");
    assert_eq!(envelope["error"]["definition"], "no-such-def");
    let (code, envelope) = err(&[
        "rig-select-instance",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--instance-id",
        "no-such-inst",
        "--expected-revision",
        &rev_before,
    ]);
    assert_eq!(code, 3);
    assert_eq!(envelope["error"]["code"], "unknown_instance");
    assert_eq!(envelope["error"]["instance"], "no-such-inst");
    assert_eq!(rig_rev(dir.path()), rev_before);

    // Persistence: reopening the stored scene yields the same rig
    // revision (the revision `rig-get` reports).
    let opened = ok(&["open", "--project-dir", pd, "--path", SCENE]);
    let doc: SceneDocument =
        serde_json::from_value(opened["scene"].clone()).expect("stored scene parses");
    let stored = doc.rig_studio().expect("stored rig");
    assert_eq!(rig_revision(&stored), rev_before);
    assert_eq!(
        current_rig_revision(&doc).as_deref(),
        Some(rev_before.as_str())
    );
}
