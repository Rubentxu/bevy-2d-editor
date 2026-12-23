//! TASK-219 (C13) Bevy witness: a generated character blueprint
//! executes in a real Bevy `App` — the C12 `SetRigStudioState`
//! commit lands it in a document (undoable, inverse captures the
//! previous state), the C04 rig spawns with native propagation,
//! the C06 appearance slots spawn under their bones, and the C07
//! skinned mesh deforms under the baked walk clip to exactly the
//! pure CPU deformation (`deform_mesh`), with bone world matrices
//! matching pure FK (`evaluate_fk`) at the same instant.
//!
//! Pixel rendering is **NOT_RUN** here (declared): no offscreen
//! pixel harness pattern exists in this repo to reuse without
//! disproportionate cost (same constraint C06/C07 document for
//! `ColorMaterial`); what this file proves with a real `App` is
//! structure, FK equality and attribute-exact deformation.
//!
//! Run: `bld rust cargo test -p editor-bevy --test character_blueprint_bevy`

use std::collections::BTreeMap;

use bevy::mesh::{Mesh, VertexAttributeValues};
use bevy::prelude::*;
use bevy::sprite_render::ColorMaterial;
use bevy::transform::TransformPlugin;
use editor_bevy::document::SceneDocument;
use editor_bevy::processor;
use editor_bevy::rig::{RigSpawn, apply_bone_clip, spawn_rig};
use editor_bevy::skinning::{apply_skinned_pose, spawn_skinned_mesh};
use editor_bevy::slots::{RigSlot, spawn_slots};
use editor_model::character_blueprint::{CharacterBlueprintParams, generate_character_blueprint};
use editor_model::command::Command;
use editor_model::geometry::Affine2D;
use editor_model::ids::StableId;
use editor_model::rig::evaluate_fk;
use editor_model::skinning::deform_mesh;

const TOL: f32 = 1e-3;

fn sid(s: &str) -> StableId {
    StableId::new(s)
}

fn empty_doc() -> SceneDocument {
    SceneDocument {
        version: "0.1".to_string(),
        scene_id: "blueprint-bevy".to_string(),
        name: "Blueprint Bevy".to_string(),
        entities: Vec::new(),
        instances: BTreeMap::new(),
        extension_data: BTreeMap::new(),
    }
}

fn build_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(TransformPlugin);
    app.insert_resource(Assets::<Mesh>::default());
    app.insert_resource(Assets::<ColorMaterial>::default());
    app
}

fn stored_positions(world: &World, entity: Entity) -> Vec<[f32; 3]> {
    let mesh2d = world.get::<Mesh2d>(entity).expect("Mesh2d component");
    let mesh = world
        .resource::<Assets<Mesh>>()
        .get(&mesh2d.0)
        .expect("mesh asset loaded");
    match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
        Some(VertexAttributeValues::Float32x3(v)) => v.clone(),
        other => panic!("expected Float32x3 positions, got {other:?}"),
    }
}

fn world_origin(world: &World, entity: Entity) -> (f32, f32) {
    let global = world
        .get::<GlobalTransform>(entity)
        .expect("GlobalTransform");
    let m = global.to_matrix();
    (m.w_axis.x, m.w_axis.y)
}

#[test]
fn blueprint_commits_spawns_and_deforms_in_bevy() {
    let outcome = generate_character_blueprint(&CharacterBlueprintParams::biped(42)).unwrap();
    let state = &outcome.state;
    state.validate().unwrap();

    // Apply = Command::SetRigStudioState (undoable seam, C12).
    let mut doc = empty_doc();
    let inverse = processor::apply(
        &mut doc,
        &Command::SetRigStudioState {
            state: Some(state.clone()),
        },
    )
    .expect("blueprint commit");
    assert_eq!(inverse, Command::SetRigStudioState { state: None });
    assert_eq!(doc.rig_studio().as_ref(), Some(state));

    let skinned = state.skinned_mesh.as_ref().expect("appearance mesh");
    let walk = state
        .clips
        .iter()
        .find(|c| c.name == "walk")
        .expect("baked walk clip");
    assert!(walk.duration_ms > 0.0);

    let mut app = build_app();
    let spawn: RigSpawn = spawn_rig(
        app.world_mut(),
        &state.skeleton,
        None,
        Transform::from_translation(Vec3::ZERO),
    )
    .unwrap();
    assert_eq!(spawn.bones.len(), state.skeleton.bones.len());

    let slot_spawn = spawn_slots(
        app.world_mut(),
        &spawn,
        &state.skeleton,
        None,
        &state.slot_rig,
        &state.active_skin,
    )
    .unwrap();
    let visible = state
        .slot_rig
        .skin(&state.active_skin)
        .unwrap()
        .entries
        .values()
        .filter(|e| e.attachment.is_some())
        .count();
    assert_eq!(
        slot_spawn.slots.len(),
        visible,
        "one entity per visible slot"
    );
    assert!(
        visible > 10,
        "character should show many pieces, got {visible}"
    );

    let mesh_entity = spawn_skinned_mesh(app.world_mut(), &state.skeleton, None, skinned).unwrap();
    app.update();

    // Entities present: bones, slots, skinned mesh.
    for (id, entity) in &spawn.bones {
        assert!(app.world().get_entity(*entity).is_ok(), "bone {id} entity");
    }
    for (slot_id, entity) in &slot_spawn.slots {
        let marker = app
            .world()
            .get::<RigSlot>(*entity)
            .unwrap_or_else(|| panic!("slot {slot_id} marker"));
        assert_eq!(&marker.slot_id, slot_id);
    }
    assert!(app.world().get::<Mesh2d>(mesh_entity).is_some());
    let bind_positions = stored_positions(app.world(), mesh_entity);
    assert_eq!(bind_positions.len(), skinned.mesh.vertices.len());

    // Pose at a quarter of the walk cycle through the BEVY seam,
    // then compare against the pure definitions at the same t.
    let t = walk.duration_ms * 0.25;
    let pose = apply_bone_clip(app.world_mut(), &spawn, &state.skeleton, walk, t).unwrap();
    apply_skinned_pose(
        app.world_mut(),
        mesh_entity,
        &state.skeleton,
        Some(&pose),
        skinned,
    )
    .unwrap();
    app.update();

    // FK: every bone's propagated GlobalTransform origin matches
    // pure evaluate_fk at the sampled pose.
    let pure_fk = evaluate_fk(&state.skeleton, Some(&pose)).unwrap();
    for bone in &state.skeleton.bones {
        let (gx, gy) = world_origin(app.world(), spawn.bones[&bone.id]);
        let expected = pure_fk[&bone.id];
        assert!(
            (gx - expected.e).abs() <= TOL && (gy - expected.f).abs() <= TOL,
            "bone {} FK origin bevy ({gx:.3},{gy:.3}) vs pure ({:.3},{:.3})",
            bone.id,
            expected.e,
            expected.f
        );
    }

    // Deformation: stored Bevy mesh attributes equal the pure
    // deform_mesh output at the same pose, and vertices visibly
    // moved from bind between the two instants.
    let pure_deformed = deform_mesh(&state.skeleton, Some(&pose), skinned).unwrap();
    let posed_positions = stored_positions(app.world(), mesh_entity);
    assert_eq!(posed_positions.len(), pure_deformed.vertices.len());
    let mut max_displacement = 0.0f32;
    for (i, (got, want)) in posed_positions
        .iter()
        .zip(&pure_deformed.vertices)
        .enumerate()
    {
        assert!(
            (got[0] - want.x).abs() <= TOL && (got[1] - want.y).abs() <= TOL && got[2].abs() <= TOL,
            "vertex {i}: bevy {:?} vs pure ({:.3},{:.3})",
            got,
            want.x,
            want.y
        );
        let bind = bind_positions[i];
        let d = ((got[0] - bind[0]).powi(2) + (got[1] - bind[1]).powi(2)).sqrt();
        max_displacement = max_displacement.max(d);
    }
    assert!(
        max_displacement > 2.0,
        "walk pose must deform vertices from bind (max displacement {max_displacement})"
    );

    // A second instant differs from the first (cycle animates).
    let t2 = walk.duration_ms * 0.75;
    let pose2 = apply_bone_clip(app.world_mut(), &spawn, &state.skeleton, walk, t2).unwrap();
    apply_skinned_pose(
        app.world_mut(),
        mesh_entity,
        &state.skeleton,
        Some(&pose2),
        skinned,
    )
    .unwrap();
    app.update();
    let later = stored_positions(app.world(), mesh_entity);
    let moved = posed_positions
        .iter()
        .zip(&later)
        .map(|(a, b)| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt())
        .fold(0.0f32, f32::max);
    assert!(
        moved > 1.0,
        "vertices must move between cycle instants (max {moved})"
    );
}
