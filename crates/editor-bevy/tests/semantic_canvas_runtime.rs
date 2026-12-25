//! TASK-252 (AC1) Bevy-runtime witness, headless (no window/GPU):
//!
//! - A human pick + stroke on the canvas becomes a trajectory
//!   `PendingChangeSet`; proposing/previewing/applying it through
//!   the shared `ChangeSetService` with the production Bevy
//!   processor materializes the waypoint markers in the document
//!   (spawn witness: `preview_runtime` unit tests drive the real
//!   `spawn_entity` over the applied document).
//! - An IK goal dragged on the canvas becomes a changeset whose
//!   apply re-poses the rig: spawning the applied rig state
//!   through `rig_runtime` (the TASK-259 incremental runtime)
//!   places the effector bone at the drawn target, where before
//!   the apply it sat at its rest FK position. Hierarchy/transform
//!   equality is the witness — GPU pixels NOT_RUN, same boundary
//!   as `tests/rig_runtime.rs`.
//!
//! Run: `PKG_CONFIG_PATH=/tmp/alsa-shim.TD0FKx \
//!   CARGO_TARGET_DIR=$PWD/target bld rust cargo test \
//!   -p editor-bevy --test semantic_canvas_runtime`

use bevy::mesh::Mesh;
use bevy::prelude::*;
use bevy::sprite_render::ColorMaterial;
use bevy::transform::TransformPlugin;
use editor_application::ChangeSetService;
use editor_bevy::operation_log::ProcessorApply;
use editor_bevy::rig_runtime::{default_instance_transform, spawn_rig_studio};
use editor_model::SceneDocument;
use editor_model::component::ComponentInstance;
use editor_model::document::{Entity, Vec2};
use editor_model::ids::{LocalId, StableId};
use editor_model::rig_studio::RigStudioState;
use editor_model::rig_templates::{RigTemplateKind, RigTemplateParams};
use editor_model::semantic_canvas::{
    IkCanvasProposal, SemanticTrajectory, ViewportTransform, ik_goal_change_set, pick_ref_at,
    trajectory_change_set,
};
use editor_model::semantic_selection::SemanticRef;

fn entity(id: &str, name: &str, x: f32, y: f32) -> Entity {
    Entity {
        id: StableId::new(id),
        local_id: LocalId::new(id),
        name: name.to_string(),
        parent: None,
        components: vec![
            ComponentInstance {
                type_id: editor_bevy::schema::ComponentTypeId::new("editor.Transform2D"),
                values: serde_json::json!({"translation": {"x": x, "y": y}, "rotation": 0.0, "scale": {"x": 4.0, "y": 1.0}}),
            },
            ComponentInstance {
                type_id: editor_bevy::schema::ComponentTypeId::new("editor.Sprite2D"),
                values: serde_json::json!({"asset": "", "color": {"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0}}),
            },
        ],
        extension_data: Default::default(),
    }
}

fn doc_with_platform_and_rig() -> (SceneDocument, StableId, StableId, StableId) {
    // (doc, rig instance, ik effector bone, ik middle bone)
    let state = RigStudioState::from_template(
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
    let instance = state.selected_instance.clone().expect("selected");
    let effector = state.ik_goals[0].effector.clone();
    let middle = state.ik_goals[0].middle.clone();
    let mut doc = SceneDocument::default();
    doc.entities
        .push(entity("platform", "Platform", 40.0, -110.0));
    doc.set_rig_studio(Some(state));
    (doc, instance, effector, middle)
}

fn build_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(TransformPlugin);
    app.insert_resource(Assets::<Mesh>::default());
    app.insert_resource(Assets::<ColorMaterial>::default());
    app
}

/// Live rig effector-bone world origin after spawning `state`
/// at the default (identity, index-0) root.
fn spawned_effector_position(state: &RigStudioState, instance: &StableId, bone: &StableId) -> Vec2 {
    let mut app = build_app();
    let runtime = spawn_rig_studio(app.world_mut(), state, &|_, index| {
        default_instance_transform(index)
    })
    .expect("spawn rig");
    app.update(); // TransformPlugin propagates GlobalTransform
    let live = &runtime.instances[instance];
    let entity = live.rig.bones[bone];
    let global = app.world().get::<GlobalTransform>(entity).expect("global");
    let m = global.to_matrix();
    Vec2::new(m.w_axis.x, m.w_axis.y)
}

#[test]
fn canvas_trajectory_and_ik_apply_and_pose_the_bevy_runtime() {
    let (mut doc, instance, effector, middle) = doc_with_platform_and_rig();
    let vp = ViewportTransform::new(0.0, 0.0, 800.0, 600.0, 0.0, 0.0, 1.0).unwrap();
    let service = ChangeSetService::new();
    let apply = ProcessorApply;

    // Humano señala la plataforma (pick por hit testing a píxeles).
    let platform_screen = vp.world_to_screen(Vec2::new(40.0, -110.0)).unwrap();
    let picked = pick_ref_at(&doc, &vp, platform_screen)
        .unwrap()
        .expect("platform picked");
    assert_eq!(picked.kind(), "entity");

    // Humano propone la trayectoria con un trazo.
    let stroke = [
        Vec2::new(40.0, -110.0),
        Vec2::new(120.0, -60.0),
        Vec2::new(200.0, -110.0),
    ]
    .iter()
    .map(|w| vp.world_to_screen(*w).unwrap())
    .collect::<Vec<_>>();
    let trajectory =
        SemanticTrajectory::from_screen_stroke(&doc, &vp, StableId::new("platform"), &stroke)
            .expect("trajectory");
    let cs = trajectory_change_set(&doc, &trajectory, "cs-canvas-rt", "wp_platform", 42)
        .expect("trajectory changeset");

    // Propose → preview (descartable) → apply atómico: el
    // documento original solo cambia en el apply.
    service.propose(&doc, None, &cs).expect("proposes");
    let preview = service
        .preview(&doc, None, "cs-canvas-rt", &apply)
        .expect("previews");
    assert_eq!(preview.diff.added_entities.len(), 3);
    assert_eq!(doc.entities.len(), 1, "preview touches nothing");
    let applied = service
        .apply(&mut doc, None, "cs-canvas-rt", &apply)
        .expect("applies");
    assert_eq!(applied.ops.len(), 3);
    assert_eq!(doc.entities.len(), 4, "platform + 3 waypoint markers");
    for (i, expected) in [(40.0f32, -110.0f32), (120.0, -60.0), (200.0, -110.0)]
        .iter()
        .enumerate()
    {
        let marker = doc
            .entities
            .iter()
            .find(|e| e.id.as_str() == format!("wp_platform_{i}"))
            .expect("marker exists");
        let t = marker.components[0].values.get("translation").unwrap();
        assert_eq!(t.get("x").unwrap().as_f64().unwrap() as f32, expected.0);
        assert_eq!(t.get("y").unwrap().as_f64().unwrap() as f32, expected.1);
    }

    // IK: hueso del canvas antes del apply, posición en el runtime.
    let state_before = doc.rig_studio().expect("rig state");
    let positions_before = state_before.world_positions(None).expect("fk");
    let effector_before = spawned_effector_position(&state_before, &instance, &effector);
    assert!(
        (effector_before.x - positions_before[&effector].x).abs() < 0.01
            && (effector_before.y - positions_before[&effector].y).abs() < 0.01,
        "identity-root spawn matches pure FK: {effector_before:?} vs {:?}",
        positions_before[&effector]
    );
    let target = positions_before[&middle];
    let effector_screen = vp.world_to_screen(positions_before[&effector]).unwrap();
    let bone_ref = pick_ref_at(&doc, &vp, effector_screen)
        .unwrap()
        .expect("bone picked");
    assert_eq!(bone_ref.kind(), "bone");
    let target_screen = vp.world_to_screen(target).unwrap();
    let proposal =
        IkCanvasProposal::from_screen_point(&vp, bone_ref, target_screen).expect("ik proposal");
    let ik_cs = ik_goal_change_set(&doc, &proposal, "cs-canvas-ik", 43).expect("ik changeset");
    service.propose(&doc, None, &ik_cs).expect("ik proposes");
    service
        .apply(&mut doc, None, "cs-canvas-ik", &apply)
        .expect("ik applies");

    // Tras aprobar: el runtime Bevy spawnea el efector en el
    // objetivo trazado, distinto de su posición previa.
    let state_after = doc.rig_studio().expect("rig state after");
    let effector_after = spawned_effector_position(&state_after, &instance, &effector);
    let dist =
        ((effector_after.x - target.x).powi(2) + (effector_after.y - target.y).powi(2)).sqrt();
    assert!(
        dist < 1.0,
        "effector should reach drawn target, dist {dist}"
    );
    let moved = ((effector_after.x - effector_before.x).powi(2)
        + (effector_after.y - effector_before.y).powi(2))
    .sqrt();
    assert!(
        moved > 1.0,
        "effector must have moved in the runtime, moved {moved}"
    );

    // Una propuesta stale (la doc se mueve tras proponerla de
    // nuevo) conflictúa tipado al aplicar y no toca el documento:
    // el apply atómico de TASK-248 no se reabre aquí.
    doc.entities[0].name = "MovedAfterGesture".to_string();
    let stale_ref = SemanticRef::for_bone(&doc, instance.clone(), effector.clone());
    let stale_proposal = IkCanvasProposal::new(stale_ref, target).unwrap();
    let stale_cs =
        ik_goal_change_set(&doc, &stale_proposal, "cs-stale-ik", 44).expect("fresh proposal");
    service
        .propose(&doc, None, &stale_cs)
        .expect("stale-capable proposes");
    doc.entities[0].name = "MovedAgain".to_string();
    let before = serde_json::to_vec(&doc).unwrap();
    let err = service
        .apply(&mut doc, None, "cs-stale-ik", &apply)
        .expect_err("stale proposal must conflict");
    assert_eq!(err.code().as_str(), "revision_conflict");
    assert_eq!(serde_json::to_vec(&doc).unwrap(), before);
}
