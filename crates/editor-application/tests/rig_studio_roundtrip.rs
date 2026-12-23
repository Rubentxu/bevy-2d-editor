//! TASK-218 (C12): SDK roundtrip of the persisted Rig Studio state.
//!
//! Builds a studio state through the same pure model ops the wasm
//! bridge commits (`RigStudioState::from_template`, IK re-solve,
//! weight edit, walk bake, key edit), saves the document through
//! `SceneService`, then reopens it through a fresh `SceneService`
//! (the SDK surface) and asserts the rig comes back identical:
//! skeleton, active skin, IK goal target, skin weights and the
//! baked clip. This is the "mismo documento abierto por SDK"
//! half of the C12 acceptance criteria; the GUI half is the
//! Playwright spec in `frontend/tests/rig-studio.spec.ts`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use editor_application::SceneService;
use editor_model::SceneDocument;
use editor_model::ids::StableId;
use editor_model::rig_studio::RigStudioState;
use editor_model::rig_templates::{RigTemplateKind, RigTemplateParams};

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
            "bevy2d-rig-studio-{tag}-{}-{n}-{nanos}",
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

#[test]
fn sdk_reopens_gui_saved_rig_studio_document_identically() {
    let dir = TempDir::new("roundtrip");
    let service = SceneService::open_project(dir.path()).expect("service over temp project");
    let created = service
        .create(
            "scenes/rig.scene.json",
            "rig-scene",
            Some("Rig Scene".to_string()),
        )
        .expect("create scene");

    // Same edits the Studio bridges commit, in the AC order:
    // create rig -> edit IK -> edit weights -> generate movement
    // -> edit a curve key.
    let mut state = RigStudioState::from_template(
        RigTemplateKind::Biped,
        &RigTemplateParams {
            size: 180.0,
            segments: 2,
            limb_pairs: 0,
            limb_segments: 0,
        },
        42,
    )
    .expect("template rig");
    let hand_before = state
        .world_positions(None)
        .expect("fk")
        .get(&StableId::new("hand_left"))
        .copied()
        .expect("hand_left bone");
    state
        .set_ik_target((hand_before.x + 20.0, hand_before.y - 15.0))
        .expect("ik edit");
    let dominant = state.skinned_mesh.as_ref().expect("mesh").weights[0]
        .influences
        .iter()
        .max_by(|a, b| a.weight.total_cmp(&b.weight))
        .expect("influence")
        .bone
        .clone();
    state
        .set_vertex_weight(0, &dominant, 3.0)
        .expect("weight edit");
    state.generate_walk_clip("walk").expect("walk bake");
    let (track_bone, before) = {
        let clip = state
            .clips
            .iter()
            .find(|c| c.name == "walk")
            .expect("walk clip");
        let track = clip
            .tracks
            .iter()
            .find(|t| !t.rotation.is_empty())
            .expect("rotation track");
        (track.bone.clone(), track.rotation[0].rotation_rad)
    };
    state
        .edit_clip_rotation_key("walk", &track_bone, 0, before + 0.25)
        .expect("key edit");

    let mut doc = SceneDocument::default();
    doc.scene_id = "rig-scene".to_string();
    doc.name = "Rig Scene".to_string();
    doc.set_rig_studio(Some(state.clone()));
    service
        .save("scenes/rig.scene.json", &doc, Some(&created.revision))
        .expect("guarded save");

    // Fresh service instance = the SDK opening the same document.
    let reopened_service = SceneService::open_project(dir.path()).expect("service reopened");
    let (_info, opened) = reopened_service
        .open("scenes/rig.scene.json")
        .expect("sdk open");
    let roundtripped = opened.rig_studio().expect("rig studio persisted");

    assert_eq!(roundtripped, state);
    assert_eq!(
        roundtripped.skeleton.bones.len(),
        state.skeleton.bones.len()
    );
    assert!(
        roundtripped
            .skeleton
            .bones
            .iter()
            .any(|b| b.id.as_str() == "hand_left")
    );
    assert_eq!(roundtripped.active_skin, state.active_skin);
    assert_eq!(roundtripped.ik_goals, state.ik_goals);
    assert_eq!(roundtripped.skinned_mesh, state.skinned_mesh);
    assert!(roundtripped.clips.iter().any(|c| c.name == "walk"));
    assert_eq!(roundtripped.active_clip.as_deref(), Some("walk"));
}
