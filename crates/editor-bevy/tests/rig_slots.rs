//! TASK-212 (C06) Bevy witness: slots/skins materialize into a real
//! Bevy `App` — parented under their bone entities, native
//! propagation reproducing the pure composed affines (shear included),
//! paint order encoded as global `z` rank, tint as material color.
//!
//! Pixel probes (clipping fragments, overlap paint) are **NOT_RUN**
//! here, declared in `editor-model::slots`: Bevy 0.20's 2D
//! `ColorMaterial` pipeline has no stencil/scissor clip for arbitrary
//! polygons, and the offscreen harness crate deliberately does not
//! depend on `editor-bevy`. What this file proves with a real `App`
//! and real hierarchy propagation: structure, affines, order rank,
//! tint materials, and skin-swap preservation of bone entities.
//!
//! Run: `bld rust cargo test -p editor-bevy --test rig_slots`

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};

use bevy::mesh::{Mesh, VertexAttributeValues};
use bevy::prelude::*;
use bevy::sprite_render::ColorMaterial;
use bevy::transform::TransformPlugin;
use editor_bevy::rig::{apply_rig_pose, spawn_rig};
use editor_bevy::slots::{RigSlot, RigSlotBevyError, apply_slot_skin, spawn_slots};
use editor_model::composition::{RigAttachment, RigPoint};
use editor_model::document::{Color, Vec2};
use editor_model::geometry::{Affine2D, ColliderPolygon, MeshGeometry, Path2D};
use editor_model::ids::StableId;
use editor_model::rig::{Bone, BoneLocalTransform, Pose, Skeleton};
use editor_model::slots::{
    Attachment, AttachmentKind, Skin, SkinEntry, Slot, SlotError, SlotRig, evaluate_slots,
};

const TOL: f32 = 1e-4;

fn sid(s: &str) -> StableId {
    StableId::new(s)
}

fn trs(x: f32, y: f32, rot: f32, sx: f32, sy: f32) -> BoneLocalTransform {
    BoneLocalTransform {
        translation: RigPoint::new(x, y),
        rotation_rad: rot,
        scale: Vec2::new(sx, sy),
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

/// Same character as the model fixture (editor-model slots tests):
/// hips origin; hand at (20,0) rotated 90°; leg at (−5,0). Two skins
/// swap sword A/B on `hand_tool`; `mask` clips `glow` in sword skins.
fn character() -> (Skeleton, SlotRig, Pose) {
    let mut sk = Skeleton::new("hero");
    sk.add_bone(Bone::root(
        sid("hips"),
        "Hips",
        trs(0.0, 0.0, 0.0, 1.0, 1.0),
    ))
    .unwrap();
    sk.add_bone(Bone::new(
        sid("hand"),
        "Hand",
        Some(sid("hips")),
        trs(20.0, 0.0, FRAC_PI_2, 1.0, 1.0),
    ))
    .unwrap();
    sk.add_bone(Bone::new(
        sid("leg"),
        "Leg",
        Some(sid("hips")),
        trs(-5.0, 0.0, 0.0, 1.0, 1.0),
    ))
    .unwrap();

    let white = Color::new(1.0, 1.0, 1.0, 1.0);
    let mut rig = SlotRig::new("hero-slots");
    for slot in [
        Slot::new(sid("body"), "Body", sid("hips"), 0, white),
        Slot::new(sid("mask"), "Mask", sid("hips"), 3, white),
        Slot::new(sid("glow"), "Glow", sid("hips"), 5, white),
        Slot::new(sid("boot"), "Boot", sid("leg"), 7, white),
        Slot::new(sid("hand_tool"), "HandTool", sid("hand"), 10, white),
        Slot::new(sid("grip"), "Grip", sid("hand"), 11, white),
        Slot::new(sid("trail"), "Trail", sid("hand"), 12, white),
        Slot::new(sid("hitbox"), "Hitbox", sid("hips"), 20, white),
    ] {
        rig.add_slot(slot).unwrap();
    }
    for attachment in [
        Attachment::new(
            sid("body_quad"),
            "BodyQuad",
            AttachmentKind::Region {
                mesh: quad_mesh(10.0, 10.0),
            },
            RigAttachment::default(),
        ),
        Attachment::new(
            sid("glow_quad"),
            "GlowQuad",
            AttachmentKind::Region {
                mesh: quad_mesh(40.0, 40.0),
            },
            RigAttachment::default(),
        ),
        Attachment::new(
            sid("clip_mask"),
            "ClipMask",
            AttachmentKind::Clipping {
                polygon: ColliderPolygon {
                    points: vec![
                        Vec2::new(0.0, 0.0),
                        Vec2::new(30.0, 0.0),
                        Vec2::new(30.0, 30.0),
                        Vec2::new(0.0, 30.0),
                    ],
                },
                clipped_slots: vec![sid("glow")],
            },
            RigAttachment::default(),
        ),
        Attachment::new(
            sid("sword_a"),
            "SwordA",
            AttachmentKind::Region {
                mesh: quad_mesh(10.0, 2.0),
            },
            placement((5.0, 0.0), 0.0, (1.0, 1.0)),
        ),
        Attachment::new(
            sid("sword_b"),
            "SwordB",
            AttachmentKind::Region {
                mesh: quad_mesh(6.0, 3.0),
            },
            placement((5.0, 0.0), FRAC_PI_2, (2.0, 1.0)),
        ),
        Attachment::new(
            sid("grip_point"),
            "GripPoint",
            AttachmentKind::Point {
                position: Vec2::new(2.0, 0.0),
            },
            placement((5.0, 0.0), 0.0, (1.0, 1.0)),
        ),
        Attachment::new(
            sid("boot_quad"),
            "BootQuad",
            AttachmentKind::Region {
                mesh: quad_mesh(4.0, 4.0),
            },
            RigAttachment::default(),
        ),
        Attachment::new(
            sid("trail_path"),
            "TrailPath",
            AttachmentKind::Path {
                path: Path2D::from_points(&[Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0)], false),
            },
            RigAttachment::default(),
        ),
        Attachment::new(
            sid("hit_box"),
            "HitBox",
            AttachmentKind::Bounding {
                polygon: ColliderPolygon {
                    points: vec![
                        Vec2::new(0.0, 0.0),
                        Vec2::new(10.0, 0.0),
                        Vec2::new(10.0, 5.0),
                        Vec2::new(0.0, 5.0),
                    ],
                },
            },
            RigAttachment::default(),
        ),
    ] {
        rig.add_attachment(attachment).unwrap();
    }

    let gold = Color::new(1.0, 0.84, 0.0, 1.0);
    let steel = Color::new(0.7, 0.75, 0.8, 1.0);
    let mut skin_a = Skin::new(sid("sword_a"), "Sword A");
    skin_a
        .set_entry(sid("body"), SkinEntry::showing(sid("body_quad")))
        .set_entry(sid("mask"), SkinEntry::showing(sid("clip_mask")))
        .set_entry(sid("glow"), SkinEntry::showing(sid("glow_quad")))
        .set_entry(sid("boot"), SkinEntry::showing(sid("boot_quad")))
        .set_entry(
            sid("hand_tool"),
            SkinEntry {
                attachment: Some(sid("sword_a")),
                tint: Some(gold),
                draw_order: None,
            },
        )
        .set_entry(sid("grip"), SkinEntry::showing(sid("grip_point")))
        .set_entry(sid("trail"), SkinEntry::showing(sid("trail_path")))
        .set_entry(sid("hitbox"), SkinEntry::showing(sid("hit_box")));
    let mut skin_b = Skin::new(sid("sword_b"), "Sword B");
    skin_b
        .set_entry(sid("body"), SkinEntry::showing(sid("body_quad")))
        .set_entry(sid("mask"), SkinEntry::showing(sid("clip_mask")))
        .set_entry(sid("glow"), SkinEntry::showing(sid("glow_quad")))
        .set_entry(sid("boot"), SkinEntry::showing(sid("boot_quad")))
        .set_entry(
            sid("hand_tool"),
            SkinEntry {
                attachment: Some(sid("sword_b")),
                tint: Some(steel),
                draw_order: Some(4),
            },
        )
        .set_entry(sid("grip"), SkinEntry::showing(sid("grip_point")))
        .set_entry(sid("hitbox"), SkinEntry::showing(sid("hit_box")));
    rig.add_skin(skin_a).unwrap();
    rig.add_skin(skin_b).unwrap();

    let mut pose = Pose::new("swing");
    pose.set_rotation(sid("hand"), FRAC_PI_4);
    (sk, rig, pose)
}

fn build_app(with_assets: bool) -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(TransformPlugin);
    if with_assets {
        app.insert_resource(Assets::<Mesh>::default());
        app.insert_resource(Assets::<ColorMaterial>::default());
    }
    app
}

fn world_affine(world: &World, entity: Entity) -> Affine2D {
    let global = world
        .get::<GlobalTransform>(entity)
        .expect("GlobalTransform");
    let m = global.to_matrix();
    Affine2D {
        a: m.x_axis.x,
        b: m.x_axis.y,
        c: m.y_axis.x,
        d: m.y_axis.y,
        e: m.w_axis.x,
        f: m.w_axis.y,
    }
}

fn global_z(world: &World, entity: Entity) -> f32 {
    world
        .get::<GlobalTransform>(entity)
        .expect("GlobalTransform")
        .to_matrix()
        .w_axis
        .z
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
            (g - e).abs() <= TOL,
            "{ctx}: field {name}: bevy {g} vs pure {e}"
        );
    }
}

fn rig_slot_count(world: &mut World) -> usize {
    let mut q = world.query::<&RigSlot>();
    q.iter(world).count()
}

#[test]
fn slots_spawn_under_bones_with_pure_affines_order_and_tint() {
    let (sk, rig, _pose) = character();
    let mut app = build_app(true);
    let rig_spawn = spawn_rig(
        app.world_mut(),
        &sk,
        None,
        Transform::from_translation(Vec3::ZERO),
    )
    .unwrap();
    let spawn = spawn_slots(
        app.world_mut(),
        &rig_spawn,
        &sk,
        None,
        &rig,
        &sid("sword_a"),
    )
    .unwrap();
    app.update();

    let pure = evaluate_slots(&sk, None, &rig, &sid("sword_a")).unwrap();
    let world = app.world();
    // Parentage, affines and marker fields match the pure evaluation.
    for resolved in pure.paint_order() {
        let entity = spawn.slots[&resolved.slot_id];
        let parent = world.get::<ChildOf>(entity).expect("ChildOf").0;
        assert_eq!(
            parent, rig_spawn.bones[&resolved.bone_id],
            "slot {} must hang under its bone",
            resolved.slot_id
        );
        assert_affine_near(
            &world_affine(world, entity),
            &resolved.world_affine,
            &format!("slot {}", resolved.slot_id),
        );
        let marker = world.get::<RigSlot>(entity).expect("RigSlot");
        assert_eq!(marker.slot_id, resolved.slot_id);
        assert_eq!(marker.bone_id, resolved.bone_id);
        assert_eq!(marker.skin_id, sid("sword_a"));
        assert_eq!(marker.draw_order, resolved.draw_order);
        assert_eq!(marker.tint, resolved.tint);
        assert_eq!(marker.attachment, resolved.attachment.clone().unwrap());
    }
    // Paint order in Bevy = ascending global z = model paint order.
    let mut by_z: Vec<(f32, String)> = spawn
        .slots
        .iter()
        .map(|(id, e)| (global_z(world, *e), id.as_str().to_string()))
        .collect();
    by_z.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    let z_ids: Vec<String> = by_z.into_iter().map(|(_, id)| id).collect();
    let model_ids: Vec<String> = pure
        .paint_order()
        .iter()
        .map(|s| s.slot_id.as_str().to_string())
        .collect();
    assert_eq!(z_ids, model_ids);
    // Mesh presence by kind: region/path/point draw; clipping and
    // bounding spawn marker-only entities.
    for name in ["body", "glow", "boot", "hand_tool", "grip", "trail"] {
        assert!(
            world.get::<Mesh2d>(spawn.slots[&sid(name)]).is_some(),
            "{name} must carry Mesh2d"
        );
    }
    for name in ["mask", "hitbox"] {
        assert!(
            world.get::<Mesh2d>(spawn.slots[&sid(name)]).is_none(),
            "{name} must not carry Mesh2d"
        );
    }
    // Tint material on the sword: gold, component-wise.
    let sword = spawn.slots[&sid("hand_tool")];
    let material = world.get::<MeshMaterial2d<ColorMaterial>>(sword).unwrap();
    let color = world
        .resource::<Assets<ColorMaterial>>()
        .get(&material.0)
        .expect("material asset");
    let srgb = color.color.to_srgba();
    assert!((srgb.red - 1.0).abs() <= TOL, "tint r: {}", srgb.red);
    assert!((srgb.green - 0.84).abs() <= TOL, "tint g: {}", srgb.green);
    assert!((srgb.blue - 0.0).abs() <= TOL, "tint b: {}", srgb.blue);
    assert!((srgb.alpha - 1.0).abs() <= TOL, "tint a: {}", srgb.alpha);
    // Point marker quad is centered on the authored local position.
    let grip = spawn.slots[&sid("grip")];
    let mesh2d = world.get::<Mesh2d>(grip).unwrap();
    let mesh = world
        .resource::<Assets<Mesh>>()
        .get(&mesh2d.0)
        .expect("grip mesh");
    let positions = match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
        Some(VertexAttributeValues::Float32x3(v)) => v.clone(),
        other => panic!("expected Float32x3, got {other:?}"),
    };
    let center: Vec2 = positions.iter().fold(Vec2::new(0.0, 0.0), |acc, p| {
        Vec2::new(acc.x + p[0] / 4.0, acc.y + p[1] / 4.0)
    });
    assert!(
        (center.x - 2.0).abs() <= TOL && center.y.abs() <= TOL,
        "grip marker center {center:?} != (2, 0)"
    );
}

#[test]
fn skin_swap_preserves_bone_entities_and_transforms() {
    let (sk, rig, pose) = character();
    let mut app = build_app(true);
    let rig_spawn = spawn_rig(
        app.world_mut(),
        &sk,
        None,
        Transform::from_translation(Vec3::ZERO),
    )
    .unwrap();
    apply_rig_pose(app.world_mut(), &rig_spawn, &sk, Some(&pose)).unwrap();
    let spawn_a = spawn_slots(
        app.world_mut(),
        &rig_spawn,
        &sk,
        Some(&pose),
        &rig,
        &sid("sword_a"),
    )
    .unwrap();
    app.update();

    let bone_entities_before = rig_spawn.bones.clone();
    let bone_globals_before: Vec<(StableId, Affine2D)> = rig_spawn
        .bones
        .iter()
        .map(|(id, e)| (id.clone(), world_affine(app.world(), *e)))
        .collect();
    let old_sword_entity = spawn_a.slots[&sid("hand_tool")];

    let spawn_b = apply_slot_skin(
        app.world_mut(),
        &rig_spawn,
        &spawn_a,
        &sk,
        Some(&pose),
        &rig,
        &sid("sword_b"),
    )
    .unwrap();
    app.update();

    // Bone entities identical; their globals untouched by the swap.
    assert_eq!(rig_spawn.bones, bone_entities_before);
    for (id, expected) in &bone_globals_before {
        assert_affine_near(
            &world_affine(app.world(), bone_entities_before[id]),
            expected,
            &format!("bone {id} after swap"),
        );
    }
    // Old slot entities are gone; new set carries skin B possessions.
    assert!(
        app.world().get_entity(old_sword_entity).is_err(),
        "previous skin entities must be despawned"
    );
    let world = app.world();
    let sword_b_entity = spawn_b.slots[&sid("hand_tool")];
    assert_ne!(sword_b_entity, old_sword_entity);
    let marker = world.get::<RigSlot>(sword_b_entity).unwrap();
    assert_eq!(marker.attachment, sid("sword_b"));
    assert_eq!(marker.tint, Color::new(0.7, 0.75, 0.8, 1.0));
    assert_eq!(marker.draw_order, 4);
    // New slots match the pure skin-B evaluation affines.
    let pure_b = evaluate_slots(&sk, Some(&pose), &rig, &sid("sword_b")).unwrap();
    for resolved in pure_b.paint_order() {
        assert_affine_near(
            &world_affine(world, spawn_b.slots[&resolved.slot_id]),
            &resolved.world_affine,
            &format!("skin B slot {}", resolved.slot_id),
        );
    }
}

#[test]
fn repose_moves_slots_through_hierarchy() {
    let (sk, rig, _pose) = character();
    let mut app = build_app(true);
    let rig_spawn = spawn_rig(
        app.world_mut(),
        &sk,
        None,
        Transform::from_translation(Vec3::ZERO),
    )
    .unwrap();
    let spawn = spawn_slots(
        app.world_mut(),
        &rig_spawn,
        &sk,
        None,
        &rig,
        &sid("sword_a"),
    )
    .unwrap();
    app.update();
    let tool = spawn.slots[&sid("hand_tool")];
    let before = world_affine(app.world(), tool).apply(Vec2::new(0.0, 0.0));
    assert!(
        (before.x - 20.0).abs() <= TOL && (before.y - 5.0).abs() <= TOL,
        "rest sword origin {before:?} != (20, 5)"
    );

    // Straighten the hand (rotation 90° → 0): the sword swings with
    // native propagation alone, landing on the pure posed affine.
    let mut pose = Pose::new("straighten");
    pose.set_rotation(sid("hand"), 0.0);
    apply_rig_pose(app.world_mut(), &rig_spawn, &sk, Some(&pose)).unwrap();
    let pure = evaluate_slots(&sk, Some(&pose), &rig, &sid("sword_a")).unwrap();
    app.update();
    assert_affine_near(
        &world_affine(app.world(), tool),
        &pure.slot(&sid("hand_tool")).unwrap().world_affine,
        "posed sword",
    );
    let after = world_affine(app.world(), tool).apply(Vec2::new(0.0, 0.0));
    assert!(
        (after.x - 25.0).abs() <= TOL && after.y.abs() <= TOL,
        "posed sword origin {after:?} != (25, 0)"
    );
}

#[test]
fn shear_absorbed_in_bevy_global_transform() {
    // Root scale (2,1) + child rotation 45°: the composed affine
    // shears (column dot −1.5). Bevy propagation must reproduce the
    // pure sheared product — the absorbed-shear decision, witnessed.
    let mut sk = Skeleton::new("shear");
    sk.add_bone(Bone::root(
        sid("root"),
        "Root",
        trs(0.0, 0.0, 0.0, 2.0, 1.0),
    ))
    .unwrap();
    sk.add_bone(Bone::new(
        sid("child"),
        "Child",
        Some(sid("root")),
        trs(0.0, 0.0, FRAC_PI_4, 1.0, 1.0),
    ))
    .unwrap();
    let mut rig = SlotRig::new("shear-slots");
    rig.add_slot(Slot::new(
        sid("tri"),
        "Tri",
        sid("child"),
        0,
        Color::new(1.0, 1.0, 1.0, 1.0),
    ))
    .unwrap();
    rig.add_attachment(Attachment::new(
        sid("tri_mesh"),
        "TriMesh",
        AttachmentKind::Region {
            mesh: MeshGeometry {
                vertices: vec![
                    Vec2::new(0.0, 0.0),
                    Vec2::new(1.0, 0.0),
                    Vec2::new(1.0, 1.0),
                ],
                indices: vec![0, 1, 2],
            },
        },
        RigAttachment::default(),
    ))
    .unwrap();
    let mut skin = Skin::new(sid("s"), "S");
    skin.set_entry(sid("tri"), SkinEntry::showing(sid("tri_mesh")));
    rig.add_skin(skin).unwrap();

    let mut app = build_app(true);
    let rig_spawn = spawn_rig(
        app.world_mut(),
        &sk,
        None,
        Transform::from_translation(Vec3::ZERO),
    )
    .unwrap();
    let spawn = spawn_slots(app.world_mut(), &rig_spawn, &sk, None, &rig, &sid("s")).unwrap();
    app.update();

    let pure = evaluate_slots(&sk, None, &rig, &sid("s")).unwrap();
    let got = world_affine(app.world(), spawn.slots[&sid("tri")]);
    assert_affine_near(&got, &pure.slot(&sid("tri")).unwrap().world_affine, "shear");
    let dot = got.a * got.c + got.b * got.d;
    assert!(
        (dot + 1.5).abs() <= TOL,
        "bevy global must shear like the pure affine (dot {dot} != -1.5)"
    );
}

#[test]
fn rejected_spawns_leave_world_untouched() {
    let (sk, rig, _pose) = character();
    // Missing asset resources: loud error, nothing spawned.
    let mut app = build_app(false);
    let rig_spawn = spawn_rig(
        app.world_mut(),
        &sk,
        None,
        Transform::from_translation(Vec3::ZERO),
    )
    .unwrap();
    let err = spawn_slots(
        app.world_mut(),
        &rig_spawn,
        &sk,
        None,
        &rig,
        &sid("sword_a"),
    )
    .unwrap_err();
    assert!(
        matches!(err, RigSlotBevyError::MissingAssets(_)),
        "got {err:?}"
    );
    assert_eq!(rig_slot_count(app.world_mut()), 0);

    // Unknown skin with assets present: model error, nothing spawned.
    let mut app = build_app(true);
    let rig_spawn = spawn_rig(
        app.world_mut(),
        &sk,
        None,
        Transform::from_translation(Vec3::ZERO),
    )
    .unwrap();
    let err = spawn_slots(
        app.world_mut(),
        &rig_spawn,
        &sk,
        None,
        &rig,
        &sid("no_such_skin"),
    )
    .unwrap_err();
    assert!(
        matches!(err, RigSlotBevyError::Model(SlotError::UnknownSkin(_))),
        "got {err:?}"
    );
    assert_eq!(rig_slot_count(app.world_mut()), 0);

    // A rejected swap leaves the current skin's entities intact.
    let spawn_a = spawn_slots(
        app.world_mut(),
        &rig_spawn,
        &sk,
        None,
        &rig,
        &sid("sword_a"),
    )
    .unwrap();
    let count_a = rig_slot_count(app.world_mut());
    let err = apply_slot_skin(
        app.world_mut(),
        &rig_spawn,
        &spawn_a,
        &sk,
        None,
        &rig,
        &sid("no_such_skin"),
    )
    .unwrap_err();
    assert!(matches!(
        err,
        RigSlotBevyError::Model(SlotError::UnknownSkin(_))
    ));
    assert_eq!(rig_slot_count(app.world_mut()), count_a);
    let marker = app
        .world()
        .get::<RigSlot>(spawn_a.slots[&sid("hand_tool")])
        .expect("current skin must survive a rejected swap");
    assert_eq!(marker.attachment, sid("sword_a"));
}
