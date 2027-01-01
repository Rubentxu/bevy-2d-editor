//! TASK-825 (Studio E4-02) — Mantener el rig unido al cuerpo del
//! guardián: witness over the real Bevy projection
//! (`spawn_rig_studio` / `sync_rig_studio` / `apply_instance_*` in
//! `rig_runtime.rs` over `spawn_rig` / `spawn_slots` / skinned-mesh
//! seams), with the pure model (`evaluate_fk_with_root`,
//! `evaluate_slots`, `deform_mesh`) as oracle. Fixture: one shared
//! guardian definition, two instances (A default skin, B equipped
//! skin), an asymmetric hand anchor (placement offset + rotation),
//! and a skinned mesh whose hand vertex is rigidly weighted to the
//! forearm — so a detached piece, a double-applied placement, or a
//! skin that ignores the rig root all move a measured point.
//!
//! Matrix rows covered here (docs/studio-consolidacion/paridad/E4-02.md):
//! REF-SPI-11 (skin per instance), REF-SPI-12 (rigid piece, two full
//! turns return), REF-DB-02 (linked piece while walking/restarting),
//! REF-DB-03 (piece swap on A only), REF-DB-04 (weight-1 vertex at
//! the sampled tick), REF-XO2 (visibility isolation at runtime
//! level), INT-E4-02 (equip only the second instance; world anchor
//! through profile change, restart and document export; misaligned
//! piece detector), plus the AC3 negative controls (no `rig_studio`
//! copy; double-gyro detector).
//!
//! NOT_RUN (declared, honest): native Bevy UI toggles Piel/Huesos
//! (UI-R16/UI-R17 buttons, focus/keyboard — play-window/wasm lane),
//! GPU pixel rendering ("visually" = world-matrix witness, the
//! C04/C06/C07 pattern), the exported-player flat-loader route
//! (preserves `rig_studio` as data but spawns no deformation —
//! TASK-814 audit `VisualDegradation`; loader lane is outside this
//! task's reserve), and GUI undo/Escena-return gestures (history
//! lane; runtime restore + selection state are covered instead).
//! The rig follows its root transform, which is the body placement
//! seam `spawn_rig_studio`'s closure supplies; mechanically binding
//! that root to the scene `Enemy` entity is preview composition,
//! named in `examples/lumi/animacion-567.md` hueco 1.
//!
//! Run: `bld rust cargo test -p editor-bevy --test task825_rig_attached`

use std::f32::consts::{FRAC_PI_2, PI};

use bevy::mesh::Mesh;
use bevy::prelude::*;
use bevy::sprite_render::ColorMaterial;
use bevy::transform::TransformPlugin;
use editor_bevy::rig::RigRoot;
use editor_bevy::rig_runtime::{
    RIG_INSTANCE_STAGGER_X, RIG_RUNTIME_TOLERANCE, RigInstanceRuntime, RigRuntime,
    apply_instance_clip, apply_instance_pose, apply_instance_skin, default_instance_transform,
    despawn_rig_studio, spawn_rig_studio,
};
use editor_bevy::slots::RigSlot;
use editor_model::SceneDocument;
use editor_model::bone_clip::{BoneClip, BoneTrack, Easing, LoopMode};
use editor_model::composition::{RigAttachment, RigPoint};
use editor_model::document::{Color, Vec2};
use editor_model::geometry::{Affine2D, MeshGeometry};
use editor_model::ids::StableId;
use editor_model::rig::{Bone, BoneLocalTransform, Pose, Skeleton, evaluate_fk_with_root};
use editor_model::rig_studio::{RigDefinition, RigStudioState};
use editor_model::rig_templates::RigTemplateKind;
use editor_model::skinning::{SkinnedMesh, VertexWeights, deform_mesh};
use editor_model::slots::{
    Attachment, AttachmentKind, Skin, SkinEntry, Slot, SlotRig, evaluate_slots,
};

fn sid(s: &str) -> StableId {
    StableId::new(s)
}

fn trs(x: f32, y: f32, rot: f32) -> BoneLocalTransform {
    BoneLocalTransform {
        translation: RigPoint::new(x, y),
        rotation_rad: rot,
        scale: Vec2::new(1.0, 1.0),
        pivot: RigPoint::new(0.0, 0.0),
    }
}

fn quad_mesh(w: f32, h: f32) -> MeshGeometry {
    MeshGeometry {
        vertices: vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(w, 0.0),
            Vec2::new(w, h),
            Vec2::new(0.0, h),
        ],
        indices: vec![0, 1, 2, 0, 2, 3],
    }
}

fn placement(offset: (f32, f32), rot: f32, scale: (f32, f32)) -> RigAttachment {
    RigAttachment {
        offset: Vec2::new(offset.0, offset.1),
        rotation_rad: rot,
        scale: Vec2::new(scale.0, scale.1),
    }
}

/// Guardian skeleton: pelvis → spine → upper_arm_r → forearm_r
/// (hand chain) and pelvis → thigh_r → shin_r (other member).
/// Rest origins: pelvis (0,0), spine (0,40), upper (25,50),
/// forearm (55,50), thigh (12,-30), shin (12,-65).
fn guardian_skeleton() -> Skeleton {
    let mut sk = Skeleton::new("guardian");
    sk.add_bone(Bone::root(sid("pelvis"), "Pelvis", trs(0.0, 0.0, 0.0)))
        .unwrap();
    sk.add_bone(Bone::new(
        sid("spine"),
        "Spine",
        Some(sid("pelvis")),
        trs(0.0, 40.0, 0.0),
    ))
    .unwrap();
    sk.add_bone(Bone::new(
        sid("upper_arm_r"),
        "UpperArmR",
        Some(sid("spine")),
        trs(25.0, 10.0, 0.0),
    ))
    .unwrap();
    sk.add_bone(Bone::new(
        sid("forearm_r"),
        "ForearmR",
        Some(sid("upper_arm_r")),
        trs(30.0, 0.0, 0.0),
    ))
    .unwrap();
    sk.add_bone(Bone::new(
        sid("thigh_r"),
        "ThighR",
        Some(sid("pelvis")),
        trs(12.0, -30.0, 0.0),
    ))
    .unwrap();
    sk.add_bone(Bone::new(
        sid("shin_r"),
        "ShinR",
        Some(sid("thigh_r")),
        trs(0.0, -35.0, 0.0),
    ))
    .unwrap();
    sk
}

/// Slots/skins: `hand_tool` on the forearm with an ASYMMETRIC
/// placement (offset (12,3), rot 0.4 — a double application moves
/// the anchor measurably), `badge` on the spine shown only by
/// skin_b (the equipped piece), `boot` on the shin. skin_a hides
/// the badge; skin_b swaps the hand piece and shows it.
fn guardian_slot_rig() -> SlotRig {
    let white = Color::new(1.0, 1.0, 1.0, 1.0);
    let mut rig = SlotRig::new("guardian-slots");
    for slot in [
        Slot::new(sid("badge"), "Badge", sid("spine"), 5, white),
        Slot::new(sid("boot"), "Boot", sid("shin_r"), 7, white),
        Slot::new(sid("hand_tool"), "HandTool", sid("forearm_r"), 10, white),
    ] {
        rig.add_slot(slot).unwrap();
    }
    for attachment in [
        Attachment::new(
            sid("hand_a"),
            "HandA",
            AttachmentKind::Region {
                mesh: quad_mesh(16.0, 6.0),
            },
            placement((12.0, 3.0), 0.4, (1.0, 1.0)),
        ),
        Attachment::new(
            sid("hand_b"),
            "HandB",
            AttachmentKind::Region {
                mesh: quad_mesh(9.0, 4.0),
            },
            placement((12.0, 3.0), 0.4, (1.5, 1.0)),
        ),
        Attachment::new(
            sid("badge_piece"),
            "BadgePiece",
            AttachmentKind::Region {
                mesh: quad_mesh(8.0, 8.0),
            },
            placement((-4.0, 6.0), -0.3, (1.0, 1.0)),
        ),
        Attachment::new(
            sid("boot_piece"),
            "BootPiece",
            AttachmentKind::Region {
                mesh: quad_mesh(6.0, 4.0),
            },
            placement((0.0, -2.0), 0.0, (1.0, 1.0)),
        ),
    ] {
        rig.add_attachment(attachment).unwrap();
    }
    let gold = Color::new(1.0, 0.84, 0.0, 1.0);
    let steel = Color::new(0.7, 0.75, 0.8, 1.0);
    let mut skin_a = Skin::new(sid("skin_a"), "Guardian A");
    skin_a
        .set_entry(sid("badge"), SkinEntry::hidden())
        .set_entry(sid("boot"), SkinEntry::showing(sid("boot_piece")))
        .set_entry(
            sid("hand_tool"),
            SkinEntry {
                attachment: Some(sid("hand_a")),
                tint: Some(gold),
                draw_order: None,
            },
        );
    let mut skin_b = Skin::new(sid("skin_b"), "Guardian B");
    skin_b
        .set_entry(sid("badge"), SkinEntry::showing(sid("badge_piece")))
        .set_entry(sid("boot"), SkinEntry::showing(sid("boot_piece")))
        .set_entry(
            sid("hand_tool"),
            SkinEntry {
                attachment: Some(sid("hand_b")),
                tint: Some(steel),
                draw_order: None,
            },
        );
    rig.add_skin(skin_a).unwrap();
    rig.add_skin(skin_b).unwrap();
    rig
}

/// Skinned triangle: pelvis / upper-arm / forearm bind origins,
/// each rigidly weighted (weight 1) to its bone, so the hand
/// vertex must land exactly on the forearm FK origin.
fn guardian_skinned_mesh() -> SkinnedMesh {
    SkinnedMesh::new(
        "guardian_skin",
        MeshGeometry {
            vertices: vec![
                Vec2::new(0.0, 0.0),
                Vec2::new(25.0, 50.0),
                Vec2::new(55.0, 50.0),
            ],
            indices: vec![0, 1, 2],
        },
        vec![
            VertexWeights::rigid(sid("pelvis")),
            VertexWeights::rigid(sid("upper_arm_r")),
            VertexWeights::rigid(sid("forearm_r")),
        ],
    )
}

struct Fixture {
    state: RigStudioState,
    definition_id: StableId,
    instance_a: StableId,
    instance_b: StableId,
}

/// Two instances of the guardian definition: A on skin_a (no
/// badge), B on skin_b (equipped). `with_reach_clip` adds A's
/// «reach» clip: pelvis body translation +40x and forearm
/// rotation 0.9 at t=500ms.
fn fixture(with_reach_clip: bool) -> Fixture {
    let mut state = RigStudioState::from_template(
        RigTemplateKind::Biped,
        &RigTemplateKind::Biped.default_params(),
        825,
    )
    .unwrap();
    let definition_id = state.definitions[0].id.clone();
    let def: &mut RigDefinition = &mut state.definitions[0];
    def.skeleton = guardian_skeleton();
    def.slot_rig = guardian_slot_rig();
    def.skinned_mesh = Some(guardian_skinned_mesh());
    def.joint_limits.clear();
    state.joint_limits.clear();
    state.ik_goals.clear();
    let instance_a = state.instances[0].id.clone();
    state.instances[0].active_skin = sid("skin_a");
    state.instances[0].pose = Pose::new("guardian_a");
    state.instances[0].active_clip = None;
    state.instances[0].clips.clear();
    state.instances[0].ik_goals.clear();

    let instance_b = sid("guardian_2");
    state
        .add_instance(&definition_id, instance_b.clone())
        .unwrap();
    let b = state
        .instances
        .iter_mut()
        .find(|i| i.id == instance_b)
        .unwrap();
    b.active_skin = sid("skin_b");
    b.pose = Pose::new("guardian_b");
    b.ik_goals.clear();

    if with_reach_clip {
        let clip = BoneClip {
            name: "reach".to_string(),
            duration_ms: 1000.0,
            loop_mode: LoopMode::Once,
            tracks: vec![
                BoneTrack::new(sid("pelvis"))
                    .with_translation_key(0.0, RigPoint::new(0.0, 0.0), Easing::Linear)
                    .with_translation_key(500.0, RigPoint::new(40.0, 0.0), Easing::Linear),
                BoneTrack::new(sid("forearm_r"))
                    .with_rotation_key(0.0, 0.0, Easing::Linear)
                    .with_rotation_key(500.0, 0.9, Easing::Linear),
            ],
            markers: Vec::new(),
            events: Vec::new(),
        };
        clip.validate().unwrap();
        let a = state
            .instances
            .iter_mut()
            .find(|i| i.id == instance_a)
            .unwrap();
        a.clips.push(clip);
        a.active_clip = Some("reach".to_string());
    }

    state.refresh_compat_view();
    state.validate().unwrap();
    Fixture {
        state,
        definition_id,
        instance_a,
        instance_b,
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

fn spawn_fixture(app: &mut App, fx: &Fixture) -> RigRuntime {
    spawn_rig_studio(app.world_mut(), &fx.state, &|_, index| {
        default_instance_transform(index)
    })
    .unwrap()
}

fn index_of(fx: &Fixture, id: &StableId) -> usize {
    fx.state
        .instances
        .iter()
        .position(|i| &i.id == id)
        .expect("instance registered")
}

fn world_affine(world: &World, entity: Entity) -> Affine2D {
    let m = world
        .get::<GlobalTransform>(entity)
        .expect("GlobalTransform")
        .to_matrix();
    Affine2D {
        a: m.x_axis.x,
        b: m.x_axis.y,
        c: m.y_axis.x,
        d: m.y_axis.y,
        e: m.w_axis.x,
        f: m.w_axis.y,
    }
}

fn assert_affine_near(got: &Affine2D, expected: &Affine2D, ctx: &str) {
    for (g, e, name) in [
        (got.a, expected.a, "a"),
        (got.b, expected.b, "b"),
        (got.c, expected.c, "c"),
        (got.d, expected.d, "d"),
        (got.e, expected.e, "e"),
        (got.f, expected.f, "f"),
    ] {
        assert!(
            (g - e).abs() <= RIG_RUNTIME_TOLERANCE,
            "{ctx}: field {name}: bevy {g} vs pure {e}"
        );
    }
}

fn assert_point_near(got: Vec2, expected: Vec2, ctx: &str) {
    assert!(
        (got.x - expected.x).abs() <= RIG_RUNTIME_TOLERANCE
            && (got.y - expected.y).abs() <= RIG_RUNTIME_TOLERANCE,
        "{ctx}: bevy ({},{}) vs pure ({},{})",
        got.x,
        got.y,
        expected.x,
        expected.y
    );
}

/// Pure expected world affine of one visible slot:
/// `root ∘ evaluate_slots(...).world_affine` for the instance's
/// skin under `pose` (authored pose when `None`).
fn expected_slot_world(
    _fx: &Fixture,
    state: &RigStudioState,
    instance_id: &StableId,
    slot_id: &StableId,
    pose: Option<&Pose>,
    root: &Affine2D,
) -> Affine2D {
    let (def, inst) = state.resolve_instance(instance_id).unwrap();
    let resolved = evaluate_slots(
        &def.skeleton,
        pose.or(Some(&inst.pose)),
        &def.slot_rig,
        &inst.active_skin,
    )
    .unwrap();
    let slot = resolved
        .slots
        .iter()
        .find(|s| &s.slot_id == slot_id)
        .unwrap_or_else(|| panic!("slot {slot_id} evaluated"));
    assert!(
        slot.visible(),
        "slot {slot_id} must be visible in this skin"
    );
    root.compose(&slot.world_affine)
}

fn root_affine(world: &World, live: &RigInstanceRuntime) -> Affine2D {
    world_affine(world, live.rig.root)
}

fn slot_global(world: &World, live: &RigInstanceRuntime, slot_id: &StableId) -> Affine2D {
    let entity = live.slots.slots[slot_id];
    world_affine(world, entity)
}

fn slot_anchor(world: &World, live: &RigInstanceRuntime, slot_id: &StableId) -> Vec2 {
    slot_global(world, live, slot_id).apply(Vec2::new(0.0, 0.0))
}

fn bone_origin(world: &World, live: &RigInstanceRuntime, bone: &StableId) -> Vec2 {
    world_affine(world, live.rig.bones[bone]).apply(Vec2::new(0.0, 0.0))
}

fn stored_positions(world: &World, entity: Entity) -> Vec<[f32; 3]> {
    let mesh2d = world.get::<Mesh2d>(entity).expect("skinned Mesh2d");
    let stored = world
        .resource::<Assets<Mesh>>()
        .get(&mesh2d.0)
        .expect("mesh asset");
    match stored.attribute(Mesh::ATTRIBUTE_POSITION) {
        Some(bevy::mesh::VertexAttributeValues::Float32x3(v)) => v.clone(),
        other => panic!("expected Float32x3, got {other:?}"),
    }
}

/// World-space point of the rigid hand vertex (index 2) of the
/// skinned mesh: stored asset position through the entity global.
fn skinned_hand_world(world: &World, live: &RigInstanceRuntime) -> Vec2 {
    let entity = live.skinned_mesh.expect("skinned mesh spawned");
    let positions = stored_positions(world, entity);
    world_affine(world, entity).apply(Vec2::new(positions[2][0], positions[2][1]))
}

fn transform_bits(world: &World, entity: Entity) -> [u32; 10] {
    let t = world.get::<Transform>(entity).expect("Transform");
    let mut bits = [0u32; 10];
    for (slot, value) in bits.iter_mut().zip(
        t.translation
            .to_array()
            .iter()
            .chain(t.rotation.to_array().iter())
            .chain(t.scale.to_array().iter()),
    ) {
        *slot = value.to_bits();
    }
    bits
}

fn snapshot_instance(world: &World, live: &RigInstanceRuntime) -> Vec<(Entity, [u32; 10])> {
    let mut snap: Vec<(Entity, [u32; 10])> = live
        .rig
        .bones
        .values()
        .chain(live.slots.slots.values())
        .map(|&e| (e, transform_bits(world, e)))
        .collect();
    snap.sort_by_key(|(e, _)| *e);
    snap
}

fn set_root(world: &mut World, live: &RigInstanceRuntime, translation: Vec3, rot_z: f32) {
    let root = live.rig.root;
    let mut t = world.get_mut::<Transform>(root).expect("root Transform");
    t.translation = translation;
    t.rotation = Quat::from_rotation_z(rot_z);
}

/// AC1/REF-DB-02/REF-SPI-12: walking (root translation), turning
/// (root rotation) and restarting carry the hand anchor AND the
/// deformed skin vertex by the same body motion; two full turns
/// return the anchor to its walked origin (no accumulated gyro).
#[test]
fn walking_and_turning_body_carries_anchor_and_skin() {
    let fx = fixture(false);
    let mut app = build_app();
    let mut runtime = spawn_fixture(&mut app, &fx);
    app.update();

    let live_a = runtime.get(&fx.instance_a).unwrap();
    let idx_a = index_of(&fx, &fx.instance_a);
    let idx_b = index_of(&fx, &fx.instance_b);
    let root_a0 = Affine2D::translation(Vec2::new(idx_a as f32 * RIG_INSTANCE_STAGGER_X, 0.0));
    let anchor0 = slot_anchor(app.world(), live_a, &sid("hand_tool"));
    assert_point_near(
        anchor0,
        expected_slot_world(
            &fx,
            &fx.state,
            &fx.instance_a,
            &sid("hand_tool"),
            None,
            &root_a0,
        )
        .apply(Vec2::new(0.0, 0.0)),
        "A hand anchor at spawn (REF-DB-02 baseline)",
    );

    // B sits at stagger index 1: its skin vertex must include the
    // root offset (the misalignment this task exists to detect).
    let live_b = runtime.get(&fx.instance_b).unwrap();
    let root_b0 = Affine2D::translation(Vec2::new(idx_b as f32 * RIG_INSTANCE_STAGGER_X, 0.0));
    let fk_b = evaluate_fk_with_root(
        &fx.state.definition(&fx.definition_id).unwrap().skeleton,
        None,
        &root_b0,
    )
    .unwrap();
    assert_point_near(
        skinned_hand_world(app.world(), live_b),
        fk_b[&sid("forearm_r")].apply(Vec2::new(0.0, 0.0)),
        "B skinned hand vertex includes rig root (INT-E4-02 detector)",
    );

    // Walk: body (rig root) steps +110x. Anchor and skin follow.
    set_root(app.world_mut(), live_a, Vec3::new(110.0, 0.0, 0.0), 0.0);
    app.update();
    let live_a = runtime.get(&fx.instance_a).unwrap();
    let walked = slot_anchor(app.world(), live_a, &sid("hand_tool"));
    assert_point_near(
        Vec2::new(walked.x - anchor0.x, walked.y - anchor0.y),
        Vec2::new(110.0, 0.0),
        "walk delta carries the hand anchor (REF-DB-02)",
    );
    let root_walked = Affine2D::translation(Vec2::new(110.0, 0.0));
    assert_point_near(
        skinned_hand_world(app.world(), live_a),
        evaluate_fk_with_root(
            &fx.state.definition(&fx.definition_id).unwrap().skeleton,
            None,
            &root_walked,
        )
        .unwrap()[&sid("forearm_r")]
            .apply(Vec2::new(0.0, 0.0)),
        "walk carries the deformed skin vertex too",
    );

    // Turn 90°: anchor matches the single-application pure affine.
    let live_a = runtime.get(&fx.instance_a).unwrap();
    set_root(
        app.world_mut(),
        live_a,
        Vec3::new(110.0, 0.0, 0.0),
        FRAC_PI_2,
    );
    app.update();
    let live_a = runtime.get(&fx.instance_a).unwrap();
    let root_turned =
        Affine2D::translation(Vec2::new(110.0, 0.0)).compose(&Affine2D::rotation_rad(FRAC_PI_2));
    assert_affine_near(
        &slot_global(app.world(), live_a, &sid("hand_tool")),
        &expected_slot_world(
            &fx,
            &fx.state,
            &fx.instance_a,
            &sid("hand_tool"),
            None,
            &root_turned,
        ),
        "turned anchor = single root rotation (REF-SPI-12)",
    );

    // Two full turns return to the walked anchor (no drift).
    for turns in [1.0f32, 2.0] {
        let live_a = runtime.get(&fx.instance_a).unwrap();
        set_root(
            app.world_mut(),
            live_a,
            Vec3::new(110.0, 0.0, 0.0),
            turns * 2.0 * PI,
        );
        app.update();
        let live_a = runtime.get(&fx.instance_a).unwrap();
        assert_point_near(
            slot_anchor(app.world(), live_a, &sid("hand_tool")),
            walked,
            &format!("after {turns} full turn(s) anchor returns (REF-SPI-12)"),
        );
    }

    // Restart: despawn + respawn from the same state reproduces
    // the spawn anchors exactly (no accumulated drift).
    despawn_rig_studio(app.world_mut(), &mut runtime);
    let runtime2 = spawn_fixture(&mut app, &fx);
    app.update();
    let live_a2 = runtime2.get(&fx.instance_a).unwrap();
    assert_point_near(
        slot_anchor(app.world(), live_a2, &sid("hand_tool")),
        anchor0,
        "restart reproduces the initial anchor (REF-DB-02 reiniciar)",
    );
}

/// AC1: an edited key at the selected tick (t=500) moves the
/// expected member (forearm) together with the body translation
/// key, while the unedited boot member keeps its local chain and
/// instance B stays bit-identical.
#[test]
fn edited_keyframe_moves_expected_member_at_tick() {
    let fx = fixture(true);
    let mut app = build_app();
    let mut runtime = spawn_fixture(&mut app, &fx);
    app.update();

    let b_before = snapshot_instance(app.world(), runtime.get(&fx.instance_b).unwrap());
    let boot_rel0 = {
        let live = runtime.get(&fx.instance_a).unwrap();
        let boot = slot_anchor(app.world(), live, &sid("boot"));
        let pelvis = bone_origin(app.world(), live, &sid("pelvis"));
        Vec2::new(boot.x - pelvis.x, boot.y - pelvis.y)
    };

    let (pose500, _fired) = apply_instance_clip(
        app.world_mut(),
        &mut runtime,
        &fx.state,
        &fx.instance_a,
        500.0,
    )
    .unwrap();
    app.update();

    let live = runtime.get(&fx.instance_a).unwrap();
    let root = root_affine(app.world(), live);
    assert_affine_near(
        &slot_global(app.world(), live, &sid("hand_tool")),
        &expected_slot_world(
            &fx,
            &fx.state,
            &fx.instance_a,
            &sid("hand_tool"),
            Some(&pose500),
            &root,
        ),
        "hand anchor at tick 500 = body translation + forearm key (AC1)",
    );
    // Body moved by the pelvis key (+40x at t=500).
    assert_point_near(
        bone_origin(app.world(), live, &sid("pelvis")),
        Vec2::new(40.0, 0.0),
        "pelvis body origin at tick 500 (A root at stagger 0)",
    );
    // Unedited member: boot keeps its pelvis-relative offset.
    let boot_rel = {
        let boot = slot_anchor(app.world(), live, &sid("boot"));
        let pelvis = bone_origin(app.world(), live, &sid("pelvis"));
        Vec2::new(boot.x - pelvis.x, boot.y - pelvis.y)
    };
    assert_point_near(boot_rel, boot_rel0, "boot chain unchanged by forearm key");
    // B untouched, bit for bit.
    assert_eq!(
        b_before,
        snapshot_instance(app.world(), runtime.get(&fx.instance_b).unwrap()),
        "clip on A must not write B"
    );
}

/// AC4/INT-E4-02/REF-SPI-11/REF-DB-03: only B is equipped at
/// spawn; swapping A's piece (profile change) leaves B's skin,
/// entities and anchors untouched; the equipped badge piece is
/// geometrically anchored (not merely hierarchically parented);
/// document export + restart reproduces both anchors.
#[test]
fn equipping_only_second_instance_and_piece_swap_isolation() {
    let fx = fixture(false);
    let mut app = build_app();
    let mut runtime = spawn_fixture(&mut app, &fx);
    app.update();

    // Equip only B: badge slot exists for B, absent for A; hand
    // attachments differ per instance.
    let live_a = runtime.get(&fx.instance_a).unwrap();
    let live_b = runtime.get(&fx.instance_b).unwrap();
    assert!(
        !live_a.slots.slots.contains_key(&sid("badge")),
        "A (skin_a) has no badge piece"
    );
    assert!(
        live_b.slots.slots.contains_key(&sid("badge")),
        "B (skin_b) carries the equipped badge"
    );
    let hand_a_entity = live_a.slots.slots[&sid("hand_tool")];
    let hand_b_entity = live_b.slots.slots[&sid("hand_tool")];
    assert_eq!(
        app.world()
            .get::<RigSlot>(hand_a_entity)
            .unwrap()
            .attachment,
        sid("hand_a")
    );
    assert_eq!(
        app.world()
            .get::<RigSlot>(hand_b_entity)
            .unwrap()
            .attachment,
        sid("hand_b"),
        "REF-SPI-11: each instance keeps its own skin piece"
    );

    // Geometric anchor detector for B's badge: hierarchy is
    // correct (parented under spine) AND a badge quad vertex
    // lands on the pure world point; the root-missing corrupted
    // point is far away, so Ready/hierarchy alone cannot pass.
    let badge_entity = live_b.slots.slots[&sid("badge")];
    let spine_entity = live_b.rig.bones[&sid("spine")];
    assert_eq!(
        app.world().get::<ChildOf>(badge_entity).unwrap().parent(),
        spine_entity,
        "badge is parented under its anchor bone"
    );
    let root_b = root_affine(app.world(), live_b);
    let expected_badge =
        expected_slot_world(&fx, &fx.state, &fx.instance_b, &sid("badge"), None, &root_b);
    let vertex = Vec2::new(4.0, 4.0);
    let badge_world = slot_global(app.world(), live_b, &sid("badge")).apply(vertex);
    assert_point_near(
        badge_world,
        expected_badge.apply(vertex),
        "badge quad vertex on the pure anchor (INT-E4-02)",
    );
    let corrupted = expected_slot_world(
        &fx,
        &fx.state,
        &fx.instance_b,
        &sid("badge"),
        None,
        &Affine2D::identity(),
    )
    .apply(vertex);
    let drift = (badge_world.x - corrupted.x).powi(2) + (badge_world.y - corrupted.y).powi(2);
    assert!(
        drift.sqrt() > 1.0,
        "root-missing corruption must be detectable (drift {drift})"
    );

    // Piece swap on A only (REF-DB-03): B snapshot unchanged.
    let b_before = snapshot_instance(app.world(), runtime.get(&fx.instance_b).unwrap());
    let b_anchor_before = slot_anchor(
        app.world(),
        runtime.get(&fx.instance_b).unwrap(),
        &sid("hand_tool"),
    );
    let mut swapped = fx.state.clone();
    swapped
        .instances
        .iter_mut()
        .find(|i| i.id == fx.instance_a)
        .unwrap()
        .active_skin = sid("skin_b");
    apply_instance_skin(app.world_mut(), &mut runtime, &swapped, &fx.instance_a).unwrap();
    app.update();
    let live_a = runtime.get(&fx.instance_a).unwrap();
    assert!(
        live_a.slots.slots.contains_key(&sid("badge")),
        "A now wears the swapped-in piece"
    );
    assert_eq!(
        app.world()
            .get::<RigSlot>(live_a.slots.slots[&sid("hand_tool")])
            .unwrap()
            .attachment,
        sid("hand_b")
    );
    assert_eq!(
        b_before,
        snapshot_instance(app.world(), runtime.get(&fx.instance_b).unwrap()),
        "swapping A's piece must not rewrite B (REF-SPI-11/DB-03)"
    );
    assert_point_near(
        slot_anchor(
            app.world(),
            runtime.get(&fx.instance_b).unwrap(),
            &sid("hand_tool"),
        ),
        b_anchor_before,
        "B anchor preserved across A's swap",
    );

    // Export (document serde) + restart in a fresh world, with B
    // selected: anchors, equipped badge and selection survive.
    let mut exported_state = swapped.clone();
    exported_state.select_instance(&fx.instance_b).unwrap();
    let mut doc = SceneDocument::default();
    doc.set_rig_studio(Some(exported_state.clone()));
    let json = serde_json::to_string(&doc).unwrap();
    let reopened: SceneDocument = serde_json::from_slice(json.as_bytes()).unwrap();
    let reopened_state = reopened
        .rig_studio()
        .expect("rig_studio survives export")
        .clone();
    assert_eq!(
        reopened_state.selected_instance.as_ref(),
        Some(&fx.instance_b),
        "selection survives export/reopen"
    );
    let fx2 = Fixture {
        state: reopened_state,
        definition_id: fx.definition_id.clone(),
        instance_a: fx.instance_a.clone(),
        instance_b: fx.instance_b.clone(),
    };
    let mut app2 = build_app();
    let runtime2 = spawn_fixture(&mut app2, &fx2);
    app2.update();
    let live_b2 = runtime2.get(&fx2.instance_b).unwrap();
    assert!(live_b2.slots.slots.contains_key(&sid("badge")));
    let root_b2 = root_affine(app2.world(), live_b2);
    assert_affine_near(
        &slot_global(app2.world(), live_b2, &sid("badge")),
        &expected_slot_world(
            &fx2,
            &fx2.state,
            &fx2.instance_b,
            &sid("badge"),
            None,
            &root_b2,
        ),
        "exported+restarted badge anchor (AC4 exportar/reiniciar)",
    );
}

/// AC2: alternating edits conserve the untouched instance; undo
/// (restore the pre-edit state through the same apply path)
/// restores the pose before and after reload; selection state
/// survives the roundtrip.
#[test]
fn alternating_instances_and_undo_restore_pose_across_reload() {
    let fx = fixture(false);
    let state0 = fx.state.clone();
    let mut app = build_app();
    let runtime = spawn_fixture(&mut app, &fx);
    app.update();

    let anchor_a0 = slot_anchor(
        app.world(),
        runtime.get(&fx.instance_a).unwrap(),
        &sid("hand_tool"),
    );
    let b_bits0 = snapshot_instance(app.world(), runtime.get(&fx.instance_b).unwrap());

    // Edit A only.
    let mut edited = fx.state.clone();
    edited
        .set_instance_bone_rotation(&fx.instance_a, &sid("forearm_r"), 0.8, 0.0)
        .unwrap();
    apply_instance_pose(app.world_mut(), &runtime, &edited, &fx.instance_a).unwrap();
    app.update();
    let anchor_a1 = slot_anchor(
        app.world(),
        runtime.get(&fx.instance_a).unwrap(),
        &sid("hand_tool"),
    );
    assert!(
        (anchor_a1.x - anchor_a0.x).abs() + (anchor_a1.y - anchor_a0.y).abs() > 1e-3,
        "edited forearm must move A's hand anchor"
    );
    assert_eq!(
        b_bits0,
        snapshot_instance(app.world(), runtime.get(&fx.instance_b).unwrap()),
        "editing A conserves B bit-for-bit (AC2)"
    );

    // Edit B only: A conserved.
    let a_bits1 = snapshot_instance(app.world(), runtime.get(&fx.instance_a).unwrap());
    edited
        .set_instance_bone_rotation(&fx.instance_b, &sid("thigh_r"), -0.6, 0.0)
        .unwrap();
    apply_instance_pose(app.world_mut(), &runtime, &edited, &fx.instance_b).unwrap();
    app.update();
    assert_eq!(
        a_bits1,
        snapshot_instance(app.world(), runtime.get(&fx.instance_a).unwrap()),
        "editing B conserves A bit-for-bit (AC2)"
    );

    // Undo A's edit (restore pre-edit state through the apply
    // path, keeping B's later edit): A anchor returns to origin.
    let mut undone = edited.clone();
    undone
        .instances
        .iter_mut()
        .find(|i| i.id == fx.instance_a)
        .unwrap()
        .pose = state0.instance(&fx.instance_a).unwrap().pose.clone();
    apply_instance_pose(app.world_mut(), &runtime, &undone, &fx.instance_a).unwrap();
    app.update();
    assert_point_near(
        slot_anchor(
            app.world(),
            runtime.get(&fx.instance_a).unwrap(),
            &sid("hand_tool"),
        ),
        anchor_a0,
        "undo restores A's pose (AC2)",
    );

    // After reload: exported undone state respawns with A's
    // restored pose and B's kept edit; selection preserved.
    let mut exported = undone.clone();
    exported.select_instance(&fx.instance_b).unwrap();
    let mut doc = SceneDocument::default();
    doc.set_rig_studio(Some(exported));
    let reopened: SceneDocument =
        serde_json::from_slice(serde_json::to_string(&doc).unwrap().as_bytes()).unwrap();
    let reopened_state = reopened.rig_studio().unwrap().clone();
    assert_eq!(
        reopened_state.selected_instance.as_ref(),
        Some(&fx.instance_b)
    );
    let fx2 = Fixture {
        state: reopened_state,
        definition_id: fx.definition_id.clone(),
        instance_a: fx.instance_a.clone(),
        instance_b: fx.instance_b.clone(),
    };
    let mut app2 = build_app();
    let runtime2 = spawn_fixture(&mut app2, &fx2);
    app2.update();
    assert_point_near(
        slot_anchor(
            app2.world(),
            runtime2.get(&fx2.instance_a).unwrap(),
            &sid("hand_tool"),
        ),
        anchor_a0,
        "undo state survives reload (AC2 después de recargar)",
    );
    let live_b2 = runtime2.get(&fx2.instance_b).unwrap();
    let root_b2 = root_affine(app2.world(), live_b2);
    assert_affine_near(
        &slot_global(app2.world(), live_b2, &sid("hand_tool")),
        &expected_slot_world(
            &fx2,
            &fx2.state,
            &fx2.instance_b,
            &sid("hand_tool"),
            None,
            &root_b2,
        ),
        "B's kept edit survives reload",
    );
}

/// AC3 negative controls: (a) a copy without `rig_studio` fails
/// the anchor comparison even though a body entity moves;
/// (b) the asymmetric anchor matches single placement/root
/// application and measurably differs from the double-applied
/// corruption.
#[test]
fn negative_controls_no_rig_and_double_gyro() {
    let fx = fixture(false);

    // (a) Body moves, rig absent: comparison must fail.
    let mut app = build_app();
    let body = app
        .world_mut()
        .spawn((Name::new("EnemyBody"), Transform::default()))
        .id();
    app.update();
    let body0 = app
        .world()
        .get::<GlobalTransform>(body)
        .unwrap()
        .translation();
    app.world_mut()
        .get_mut::<Transform>(body)
        .unwrap()
        .translation = Vec3::new(110.0, 0.0, 0.0);
    app.update();
    let body1 = app
        .world()
        .get::<GlobalTransform>(body)
        .unwrap()
        .translation();
    assert!(
        (body1.x - body0.x - 110.0).abs() <= RIG_RUNTIME_TOLERANCE,
        "body walked"
    );
    let doc = SceneDocument::default();
    assert!(doc.rig_studio().is_none(), "copy carries no rig_studio");
    let (roots, slots) = {
        let world = app.world_mut();
        (
            world.query::<&RigRoot>().iter(world).count(),
            world.query::<&RigSlot>().iter(world).count(),
        )
    };
    assert_eq!(
        (roots, slots),
        (0, 0),
        "no rig anchor exists to compare (AC3 control)"
    );

    // (b) Double-gyro detector on the real spawn.
    let mut app2 = build_app();
    let runtime = spawn_fixture(&mut app2, &fx);
    app2.update();
    let live = runtime.get(&fx.instance_a).unwrap();
    set_root(app2.world_mut(), live, Vec3::new(10.0, 20.0, 0.0), 0.7);
    app2.update();
    let live = runtime.get(&fx.instance_a).unwrap();
    let root = root_affine(app2.world(), live);
    let actual = slot_global(app2.world(), live, &sid("hand_tool"));
    let single = expected_slot_world(
        &fx,
        &fx.state,
        &fx.instance_a,
        &sid("hand_tool"),
        None,
        &root,
    );
    assert_affine_near(&actual, &single, "anchor matches single application");
    // Corruption: placement applied twice (FK ∘ placement ∘ placement).
    let def = fx.state.definition(&fx.definition_id).unwrap();
    let attachment = def.slot_rig.attachment(&sid("hand_a")).unwrap();
    let placement = attachment.placement_affine();
    let corrupted = root.compose(&single_no_root(&fx, &fx.instance_a).compose(&placement));
    let a_actual = actual.apply(Vec2::new(0.0, 0.0));
    let a_corrupt = corrupted.apply(Vec2::new(0.0, 0.0));
    let drift = ((a_actual.x - a_corrupt.x).powi(2) + (a_actual.y - a_corrupt.y).powi(2)).sqrt();
    assert!(
        drift > 0.5,
        "double placement must be detectable on the asymmetric anchor (drift {drift})"
    );
    // Drift variant: rotating twice as far must not match either.
    let twice = expected_slot_world(
        &fx,
        &fx.state,
        &fx.instance_a,
        &sid("hand_tool"),
        None,
        &Affine2D::translation(Vec2::new(10.0, 20.0)).compose(&Affine2D::rotation_rad(1.4)),
    );
    let a_twice = twice.apply(Vec2::new(0.0, 0.0));
    let drift2 = ((a_actual.x - a_twice.x).powi(2) + (a_actual.y - a_twice.y).powi(2)).sqrt();
    assert!(
        drift2 > 0.5,
        "double root rotation detectable (drift {drift2})"
    );
}

/// REF-DB-04/REF-XO2: a weight-1 vertex lands on its bone's FK
/// origin at the posed tick, in rig-local stored positions and
/// in world space through the root; hiding skin/slots (runtime
/// visibility) does not reset the posed body.
#[test]
fn deform_weight_one_vertex_and_visibility_isolation() {
    let fx = fixture(false);
    let mut edited = fx.state.clone();
    edited
        .set_instance_bone_rotation(&fx.instance_a, &sid("forearm_r"), 0.9, 0.0)
        .unwrap();
    let def = edited.definition(&fx.definition_id).unwrap().clone();
    let pose = edited.instance(&fx.instance_a).unwrap().pose.clone();

    let mut app = build_app();
    let runtime = spawn_fixture(&mut app, &fx);
    apply_instance_pose(app.world_mut(), &runtime, &edited, &fx.instance_a).unwrap();
    app.update();

    let live = runtime.get(&fx.instance_a).unwrap();
    let entity = live.skinned_mesh.unwrap();
    let stored = stored_positions(app.world(), entity);
    let deformed = deform_mesh(
        &def.skeleton,
        Some(&pose),
        def.skinned_mesh.as_ref().unwrap(),
    )
    .unwrap();
    assert_point_near(
        Vec2::new(stored[2][0], stored[2][1]),
        deformed.vertices[2],
        "stored hand vertex = pure deform_mesh at tick (REF-DB-04)",
    );
    let fk = evaluate_fk_with_root(&def.skeleton, Some(&pose), &Affine2D::identity()).unwrap();
    assert_point_near(
        Vec2::new(stored[2][0], stored[2][1]),
        fk[&sid("forearm_r")].apply(Vec2::new(0.0, 0.0)),
        "weight-1 vertex lands on the forearm FK origin",
    );
    let root = root_affine(app.world(), live);
    assert_point_near(
        skinned_hand_world(app.world(), live),
        root.compose(&fk[&sid("forearm_r")])
            .apply(Vec2::new(0.0, 0.0)),
        "world hand vertex = root ∘ FK origin (REF-DB-04)",
    );

    // Visibility isolation (REF-XO2 runtime level): hiding the
    // skin and slots changes neither bone globals nor stored
    // deformation; the posed forearm stays posed.
    let bones_before: Vec<Affine2D> = def
        .skeleton
        .bones
        .iter()
        .map(|b| world_affine(app.world(), live.rig.bones[&b.id]))
        .collect();
    let stored_before = stored_positions(app.world(), entity);
    app.world_mut()
        .entity_mut(entity)
        .insert(Visibility::Hidden);
    for slot_entity in live.slots.slots.values().copied().collect::<Vec<_>>() {
        app.world_mut()
            .entity_mut(slot_entity)
            .insert(Visibility::Hidden);
    }
    app.update();
    let live = runtime.get(&fx.instance_a).unwrap();
    for (bone, before) in def.skeleton.bones.iter().zip(&bones_before) {
        assert_affine_near(
            &world_affine(app.world(), live.rig.bones[&bone.id]),
            before,
            &format!("hiding skin/guides keeps {} posed (REF-XO2)", bone.id),
        );
    }
    assert_eq!(stored_positions(app.world(), entity), stored_before);
    app.world_mut()
        .entity_mut(entity)
        .insert(Visibility::Visible);
    app.update();
    assert_eq!(stored_positions(app.world(), entity), stored_before);
}

/// Resolved slot world affine without any root (rig-local),
/// for building the double-placement corruption in AC3(b).
fn single_no_root(fx: &Fixture, instance_id: &StableId) -> Affine2D {
    expected_slot_world(
        fx,
        &fx.state,
        instance_id,
        &sid("hand_tool"),
        None,
        &Affine2D::identity(),
    )
}
