//! TASK-567 [LUMI-13, draft] — animar el molino y un guardián
//! articulado sobre la escena existente de Lumi, reutilizando el
//! sistema rig/clips persistido (`RigStudioState` en
//! `SceneDocument.extension_data`, TASK-210/214/217/237): sin motor
//! nuevo, sin componente nuevo.
//!
//! Dos rutas evaluadas (AC1, detalle en
//! `examples/lumi/animacion-567.md`):
//! - Ruta rig (elegida): molino — hueso `rotor` con clip Loop
//!   0→2π en 4 s (claves cada 90°: la interpolación es por arco
//!   más corto). Guardián — instancia del template biped con clip
//!   «patrulla» (7,333 s = ciclo completo de `EnemyPatrol`
//!   60 uds/s ±110): channel de traslación de la raíz entre los
//!   mismos límites de la patrulla + oscilación declarada de
//!   muslos/espinillas/brazos en oposición. La entidad `Enemy`
//!   conserva `game.EnemyPatrol` y su marcador de derrota; su
//!   sprite queda con alfa 0 (el guardián visible es la instancia
//!   rig). Hueco nombrado: la instancia rig no está enlazada a la
//!   entidad — la raíz se coloca por stagger del preview
//!   (`RIG_INSTANCE_STAGGER_X`) más el rest local autorado; la
//!   sincronía patrulla↔clip es por construcción de periodo/fase.
//! - Ruta raster clips (TASK-556): inviable para el molino (el
//!   atlas no tiene frames de aspas y `advance_animation_clips`
//!   solo cambia el rect, nunca la rotación) y débil para el
//!   guardián (la celda `enemigo` es una única pose).
//!
//! Run: `bld rust cargo test -p editor-bevy --test task567_lumi_animation`
//! Regenerar el payload rig de la escena GUI:
//! `bld rust cargo test -p editor-bevy --test task567_lumi_animation -- --ignored regenerate_task567_rig_payload`
//! (escribe `examples/lumi/rig-studio-567.json`; la inserción en la
//! escena se hace con el paso python documentado en
//! `examples/lumi/animacion-567.md`).

use std::collections::BTreeMap;
use std::f32::consts::{FRAC_PI_2, PI};
use std::path::PathBuf;

use bevy::mesh::Mesh;
use bevy::prelude::*;
use bevy::sprite_render::ColorMaterial;
use bevy::transform::TransformPlugin;
use editor_bevy::rig_runtime::{RigPreviewState, sync_rig_studio};
use editor_model::SceneDocument;
use editor_model::bone_clip::{
    BoneClip, BoneTrack, Easing, LoopMode, RotationKey, TranslationKey,
};
use editor_model::composition::{RigAttachment, RigPoint};
use editor_model::document::{Color, Vec2};
use editor_model::geometry::MeshGeometry;
use editor_model::ids::StableId;
use editor_model::rig::{
    Bone, BoneLocalTransform, BoneRoleKind, Pose, Side, Skeleton, evaluate_fk,
};
use editor_model::rig_studio::{RigDefinition, RigInstance, RigStudioState};
use editor_model::rig_templates::RigTemplateKind;
use editor_model::slots::{
    Attachment, AttachmentKind, Skin, SkinEntry, Slot, SlotRig,
};

fn sid(s: &str) -> StableId {
    StableId::new(s)
}

fn scene_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/lumi/gui/project/scenes/el-despertar.scene.json")
}

fn payload_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/lumi/rig-studio-567.json")
}

/// Ground top of the GUI scene (Suelo center y=-190, height 40).
const GROUND_Y: f32 = -170.0;
/// EnemyPatrol lane of the GUI scene: spawn x=200, range 110,
/// speed 60 → full cycle 4*110/60 s.
const LANE_ORIGIN_X: f32 = 200.0;
const LANE_RANGE: f32 = 110.0;
const PATROL_SPEED: f32 = 60.0;
const PATROL_CYCLE_MS: f32 = 4.0 * LANE_RANGE / PATROL_SPEED * 1000.0;
/// Molino world placement (instance index 1 → preview stagger 220).
const MOLINO_X: f32 = 250.0;
const MOLINO_STAGGER: f32 = 220.0;

fn quad_mesh(w: f32, h: f32, y0: f32) -> MeshGeometry {
    MeshGeometry {
        vertices: vec![
            Vec2::new(0.0, y0),
            Vec2::new(w, y0),
            Vec2::new(w, y0 + h),
            Vec2::new(0.0, y0 + h),
        ],
        indices: vec![0, 1, 2, 0, 2, 3],
    }
}

fn placement(offset: (f32, f32), rot: f32) -> RigAttachment {
    RigAttachment {
        offset: Vec2::new(offset.0, offset.1),
        rotation_rad: rot,
        scale: Vec2::new(1.0, 1.0),
    }
}

fn molino_definition() -> RigDefinition {
    // Root `torre` at the molino base (local coords; world =
    // stagger 220 + local). Rotor pivot 105 above the base.
    let base = BoneLocalTransform {
        translation: RigPoint::new(MOLINO_X - MOLINO_STAGGER, GROUND_Y),
        rotation_rad: 0.0,
        scale: Vec2::new(1.0, 1.0),
        pivot: RigPoint::new(0.0, 0.0),
    };
    let rotor_rest = BoneLocalTransform {
        translation: RigPoint::new(0.0, 105.0),
        rotation_rad: 0.0,
        scale: Vec2::new(1.0, 1.0),
        pivot: RigPoint::new(0.0, 0.0),
    };
    let mut skeleton = Skeleton::new("molino");
    skeleton
        .add_bone(Bone::root(sid("torre"), "torre", base))
        .unwrap();
    skeleton
        .add_bone(Bone::new(
            sid("rotor"),
            "rotor",
            Some(sid("torre")),
            rotor_rest,
        ))
        .unwrap();

    let mut slot_rig = SlotRig::new("molino_slots");
    let cream = Color {
        r: 0.93,
        g: 0.86,
        b: 0.62,
        a: 1.0,
    };
    let brown = Color {
        r: 0.45,
        g: 0.30,
        b: 0.18,
        a: 1.0,
    };
    slot_rig.slots.push(Slot::new(
        sid("slot_torre"),
        "torre",
        sid("torre"),
        0,
        brown,
    ));
    for i in 0..4 {
        slot_rig.slots.push(Slot::new(
            sid(&format!("slot_aspa_{i}")),
            format!("aspa_{i}"),
            sid("rotor"),
            1 + i,
            cream,
        ));
    }
    slot_rig.slots.push(Slot::new(
        sid("slot_bujec"),
        "bujec",
        sid("rotor"),
        5,
        brown,
    ));
    slot_rig.attachments.push(Attachment::new(
        sid("att_torre"),
        "torre",
        AttachmentKind::Region {
            mesh: quad_mesh(16.0, 112.0, 0.0),
        },
        placement((-8.0, 0.0), 0.0),
    ));
    for i in 0..4 {
        slot_rig.attachments.push(Attachment::new(
            sid(&format!("att_aspa_{i}")),
            format!("aspa_{i}"),
            AttachmentKind::Region {
                mesh: quad_mesh(56.0, 10.0, -5.0),
            },
            placement((0.0, 0.0), i as f32 * FRAC_PI_2),
        ));
    }
    slot_rig.attachments.push(Attachment::new(
        sid("att_bujec"),
        "bujec",
        AttachmentKind::Region {
            mesh: quad_mesh(14.0, 14.0, -7.0),
        },
        placement((-7.0, 0.0), 0.0),
    ));
    let mut skin = Skin::new(sid("skin_default"), "default");
    skin.entries.insert(
        sid("slot_torre"),
        SkinEntry::showing(sid("att_torre")),
    );
    for i in 0..4 {
        skin.entries.insert(
            sid(&format!("slot_aspa_{i}")),
            SkinEntry::showing(sid(&format!("att_aspa_{i}"))),
        );
    }
    skin.entries.insert(
        sid("slot_bujec"),
        SkinEntry::showing(sid("att_bujec")),
    );
    slot_rig.skins.push(skin);

    RigDefinition {
        id: sid("molino_def"),
        skeleton,
        slot_rig,
        joint_limits: BTreeMap::new(),
        skinned_mesh: None,
    }
}

fn rotor_clip() -> BoneClip {
    let keys = (0..=4)
        .map(|i| RotationKey {
            time_ms: i as f32 * 1000.0,
            rotation_rad: i as f32 * FRAC_PI_2,
            easing: Easing::Linear,
        })
        .collect();
    BoneClip {
        name: "rotor".to_string(),
        duration_ms: 4000.0,
        loop_mode: LoopMode::Loop,
        tracks: vec![BoneTrack {
            bone: sid("rotor"),
            rotation: keys,
            translation: Vec::new(),
            scale: Vec::new(),
        }],
        markers: Vec::new(),
        events: Vec::new(),
    }
}

/// Swing keys around the bone's rest rotation: `rest + amp*sin`.
fn swing_track(
    bone: &Bone,
    amp: f32,
    phase: f32,
    cycles: f32,
    segments: usize,
    duration_ms: f32,
) -> BoneTrack {
    let rest = bone.rest.rotation_rad;
    let rotation = (0..=segments)
        .map(|i| {
            let u = i as f32 / segments as f32;
            RotationKey {
                time_ms: u * duration_ms,
                rotation_rad: rest + amp * (2.0 * PI * cycles * u + phase).sin(),
                easing: Easing::Linear,
            }
        })
        .collect();
    BoneTrack {
        bone: bone.id.clone(),
        rotation,
        translation: Vec::new(),
        scale: Vec::new(),
    }
}

fn role_bone<'a>(skeleton: &'a Skeleton, role: BoneRoleKind, side: Side) -> &'a Bone {
    skeleton
        .bones_by_role_side_limb(role, side, 0)
        .first()
        .unwrap_or_else(|| panic!("template lacks {role:?}/{side:?}"))
}

/// Authored visible slots for the guardian over the template
/// skeleton: one Region quad per bone along bone-local +x (the
/// template convention: thigh rest rotation -90° maps +x to world
/// down). The template's own slot rig carries only Point
/// attachments, which spawn without any mesh — invisible in Play.
fn guardian_slot_rig(skeleton: &Skeleton) -> SlotRig {
    use editor_model::rig::BoneRoleKind as Role;
    let bone_length = |bone: &Bone| -> f32 {
        if let Some(child) = skeleton.bones.iter().find(|b| b.parent.as_ref() == Some(&bone.id)) {
            let t = child.rest.translation;
            (t.x * t.x + t.y * t.y).sqrt()
        } else {
            match bone.role {
                Role::Head | Role::Beak => 12.0,
                Role::Hand | Role::Foot => 8.0,
                _ => 10.0,
            }
        }
    };
    let width = |bone: &Bone| -> f32 {
        match bone.role {
            Role::Root | Role::Chest | Role::Spine => 15.0,
            Role::Head | Role::Neck | Role::Beak => 11.0,
            Role::Hand | Role::Foot => 6.0,
            _ => 7.5,
        }
    };
    let tint = |bone: &Bone| -> Color {
        let rgb = match bone.role {
            Role::Root | Role::Spine | Role::Chest => (0.58, 0.26, 0.66),
            Role::Head | Role::Neck | Role::Beak | Role::Hand => (0.93, 0.80, 0.62),
            Role::Thigh | Role::Shin | Role::UpperLeg | Role::LowerLeg => (0.36, 0.30, 0.48),
            Role::Foot => (0.45, 0.30, 0.18),
            _ => (0.62, 0.38, 0.26),
        };
        Color { r: rgb.0, g: rgb.1, b: rgb.2, a: 1.0 }
    };
    let draw_rank = |bone: &Bone| -> i32 {
        match bone.role {
            Role::Thigh | Role::Shin | Role::Foot => 0,
            Role::Root | Role::Spine | Role::Chest => 2,
            Role::UpperArm | Role::Forearm | Role::Hand => 3,
            Role::Neck | Role::Head | Role::Beak => 4,
            _ => 1,
        }
    };
    // Draw orders must be unique (C06 contract): rank by role
    // priority, then authoring order.
    let mut ordered: Vec<&Bone> = skeleton.bones.iter().collect();
    ordered.sort_by_key(|b| draw_rank(b));
    let mut slot_rig = SlotRig::new("guardian_slots");
    let mut skin = Skin::new(sid("skin_default"), "default");
    for (order, bone) in ordered.iter().enumerate() {
        let bone: &Bone = bone;
        let slot_id = sid(&format!("slot_{}", bone.id.as_str()));
        let att_id = sid(&format!("att_{}", bone.id.as_str()));
        let len = bone_length(bone).max(4.0);
        let w = width(bone);
        slot_rig.slots.push(Slot::new(
            slot_id.clone(),
            bone.name.clone(),
            bone.id.clone(),
            order as i32,
            tint(bone),
        ));
        slot_rig.attachments.push(Attachment::new(
            att_id.clone(),
            bone.name.clone(),
            AttachmentKind::Region {
                mesh: quad_mesh(len, w, -w / 2.0),
            },
            placement((0.0, 0.0), 0.0),
        ));
        skin.entries.insert(slot_id, SkinEntry::showing(att_id));
    }
    slot_rig.skins.push(skin);
    slot_rig
}

/// Build the full two-instance studio: guardian biped (template,
/// instance 0 — selected) + molino (hand skeleton, instance 1).
fn build_state() -> RigStudioState {
    let kind = RigTemplateKind::Biped;
    let mut params = kind.default_params();
    params.size = 64.0;
    let mut state = RigStudioState::from_template(kind, &params, 567).unwrap();
    let guardian_def_id = state.definitions[0].id.clone();
    let guardian_inst_id = state.instances[0].id.clone();

    // Shift the biped root rest so the feet rest on the ground:
    // guardian instance 0 sits at preview stagger x=0, so local
    // rig space == world space; root rest x/y anchor the lane.
    let skeleton = &state.definitions[0].skeleton;
    let fk = evaluate_fk(skeleton, None).unwrap();
    let min_y = fk.values().map(|a| a.f).fold(f32::INFINITY, f32::min);
    let root_id = skeleton
        .bones
        .iter()
        .find(|b| b.parent.is_none())
        .expect("biped template has a root bone")
        .id
        .clone();
    let root_world_x = fk[&root_id].e;
    let root = state.definitions[0]
        .skeleton
        .bones
        .iter_mut()
        .find(|b| b.id == root_id)
        .unwrap();
    root.rest.translation.x += LANE_ORIGIN_X - root_world_x;
    root.rest.translation.y += GROUND_Y - min_y;
    let root_rest = root.rest;
    let skeleton = state.definitions[0].skeleton.clone();
    // Visible Region slots replace the template's Point-only rig;
    // the default skinned mesh is dropped for a predictable draw.
    state.definitions[0].slot_rig = guardian_slot_rig(&skeleton);
    state.definitions[0].skinned_mesh = None;
    state.instances[0].active_skin = sid("skin_default");

    // Guardian clip «patrulla»: root translation ping-pongs the
    // lane at EnemyPatrol speed; limbs swing in opposition.
    let cycles = 8.0;
    let segments = 64usize;
    let dur = PATROL_CYCLE_MS;
    let half = dur / 2.0;
    let root_track = BoneTrack {
        bone: root_id.clone(),
        rotation: Vec::new(),
        translation: vec![
            TranslationKey {
                time_ms: 0.0,
                translation: RigPoint::new(
                    LANE_ORIGIN_X - LANE_RANGE,
                    root_rest.translation.y,
                ),
                easing: Easing::Linear,
            },
            TranslationKey {
                time_ms: half,
                translation: RigPoint::new(
                    LANE_ORIGIN_X + LANE_RANGE,
                    root_rest.translation.y,
                ),
                easing: Easing::Linear,
            },
            TranslationKey {
                time_ms: dur,
                translation: RigPoint::new(
                    LANE_ORIGIN_X - LANE_RANGE,
                    root_rest.translation.y,
                ),
                easing: Easing::Linear,
            },
        ],
        scale: Vec::new(),
    };
    let mut tracks = vec![root_track];
    for (role, amp_l, amp_r) in [
        (BoneRoleKind::Thigh, 0.55f32, 0.55f32),
        (BoneRoleKind::Shin, 0.40, 0.40),
        (BoneRoleKind::UpperArm, 0.45, 0.45),
    ] {
        let left = role_bone(&skeleton, role, Side::Left);
        let right = role_bone(&skeleton, role, Side::Right);
        // Arms counter-swing the same-side leg; legs oppose.
        let (phase_l, phase_r) = if role == BoneRoleKind::UpperArm {
            (PI, 0.0)
        } else {
            (0.0, PI)
        };
        tracks.push(swing_track(left, amp_l, phase_l, cycles, segments, dur));
        tracks.push(swing_track(right, amp_r, phase_r, cycles, segments, dur));
    }
    if let Some(head) = skeleton.bones_by_role(BoneRoleKind::Head).first() {
        tracks.push(swing_track(head, 0.06, 0.0, cycles * 2.0, segments, dur));
    }
    let guardian_clip = BoneClip {
        name: "patrulla".to_string(),
        duration_ms: dur,
        loop_mode: LoopMode::Loop,
        tracks,
        markers: Vec::new(),
        events: Vec::new(),
    };
    let guard = state
        .instances
        .iter_mut()
        .find(|i| i.id == guardian_inst_id)
        .unwrap();
    guard.clips.push(guardian_clip);
    guard.active_clip = Some("patrulla".to_string());

    // Molino definition + instance (index 1).
    let molino = molino_definition();
    state.definitions.push(molino);
    state.instances.push(RigInstance {
        id: sid("molino_inst"),
        definition_id: sid("molino_def"),
        pose: Pose::new("molino_inst"),
        active_skin: sid("skin_default"),
        ik_goals: Vec::new(),
        clips: vec![rotor_clip()],
        active_clip: Some("rotor".to_string()),
        remix_provenance: None,
        character_origin: None,
    });
    let _ = guardian_def_id;
    state.refresh_compat_view();
    state.validate().unwrap();
    state
}

fn load_scene() -> SceneDocument {
    let raw = std::fs::read(scene_path()).unwrap();
    serde_json::from_slice(&raw).unwrap()
}

#[test]
fn authored_scene_has_rig_and_preserves_gameplay() {
    let doc = load_scene();
    let state = doc
        .rig_studio()
        .expect("authored GUI scene must carry rig_studio (run regenerate + python insertion)");
    state.validate().unwrap();
    // Guardian slots must be visible Region attachments (the
    // template Point rig spawns mesh-less entities).
    let guardian_def = &state.definitions[0];
    assert!(
        guardian_def
            .slot_rig
            .attachments
            .iter()
            .all(|a| matches!(a.kind, AttachmentKind::Region { .. })),
        "guardian attachments are Region quads"
    );
    assert_eq!(
        guardian_def.slot_rig.attachments.len(),
        guardian_def.skeleton.bones.len(),
        "one visible quad per guardian bone"
    );
    assert_eq!(state.instances.len(), 2, "guardian + molino instances");
    assert_eq!(state.definitions.len(), 2);

    // Gameplay preserved: Enemy keeps patrol + name marker, its
    // sprite is hidden (the rig instance is the visible guardian).
    let enemy = doc
        .entities
        .iter()
        .find(|e| e.name == "Enemy")
        .expect("Enemy entity present");
    let patrol = enemy
        .components
        .iter()
        .find(|c| c.type_id.as_str() == "game.EnemyPatrol")
        .expect("EnemyPatrol preserved");
    assert_eq!(patrol.values["speed"], 60.0);
    assert_eq!(patrol.values["patrol_range"], 110.0);
    let sprite = enemy
        .components
        .iter()
        .find(|c| c.type_id.as_str() == "editor.Sprite2D")
        .expect("Enemy sprite present");
    assert_eq!(
        sprite.values["color"]["a"], 0.0,
        "Enemy quad hidden; rig guardian replaces it visually"
    );
    // Player untouched.
    assert!(doc.entities.iter().any(|e| e.name == "Lumi"));
    assert_eq!(doc.entities.len(), 10, "no entity added or removed");
}

#[test]
fn molino_rotor_clip_rotates_full_circle() {
    let state = build_state();
    let inst = state
        .instances
        .iter()
        .find(|i| i.id == sid("molino_inst"))
        .unwrap();
    let clip = &inst.clips[0];
    assert_eq!(clip.loop_mode, LoopMode::Loop);
    let sample_rot = |t: f32| {
        clip.sample(t)
            .unwrap()
            .overrides[&sid("rotor")]
            .rotation_rad
            .unwrap()
    };
    for (t, expected) in [(0.0, 0.0), (1000.0, FRAC_PI_2), (2000.0, PI), (3000.0, 3.0 * FRAC_PI_2)] {
        let got = sample_rot(t);
        assert!(
            (got - expected).abs() < 1e-4,
            "rotor at {t} ms: {got} != {expected}"
        );
    }
    // Seamless loop: sample(duration) wraps to sample(0).
    let at_end = clip.sample(4000.0).unwrap();
    let at_start = clip.sample(0.0).unwrap();
    assert_eq!(
        at_end.overrides[&sid("rotor")].rotation_rad,
        at_start.overrides[&sid("rotor")].rotation_rad
    );
    assert!(clip.is_seamless(), "rotor clip must loop without a jump");
}

#[test]
fn guardian_clip_articulates_and_patrols_the_lane() {
    let state = build_state();
    let def = &state.definitions[0];
    let inst = &state.instances[0];
    let clip = inst.clips.iter().find(|c| c.name == "patrulla").unwrap();
    assert_eq!(clip.duration_ms, PATROL_CYCLE_MS);

    let root_id = def
        .skeleton
        .bones
        .iter()
        .find(|b| b.parent.is_none())
        .unwrap()
        .id
        .clone();
    let root_at = |t: f32| {
        clip.sample(t).unwrap().overrides[&root_id]
            .translation
            .unwrap()
    };
    let start = root_at(0.0);
    assert!((start.x - (LANE_ORIGIN_X - LANE_RANGE)).abs() < 0.01, "lane start {start:?}");
    let mid = root_at(PATROL_CYCLE_MS / 2.0);
    assert!((mid.x - (LANE_ORIGIN_X + LANE_RANGE)).abs() < 0.01, "lane end {mid:?}");
    assert!((mid.y - start.y).abs() < 1e-6, "lane is horizontal");
    // Constant speed matching EnemyPatrol: quarter cycle = origin.
    let quarter = root_at(PATROL_CYCLE_MS / 4.0);
    assert!((quarter.x - LANE_ORIGIN_X).abs() < 0.5, "quarter {quarter:?}");

    // Opposite leg swing at the first swing peak: with 8 gait
    // cycles over 64 segments the sine peaks at segment 2/64.
    let t_peak = PATROL_CYCLE_MS * 2.0 / 64.0;
    let pose = clip.sample(t_peak).unwrap();
    let thigh_l = role_bone(&def.skeleton, BoneRoleKind::Thigh, Side::Left);
    let thigh_r = role_bone(&def.skeleton, BoneRoleKind::Thigh, Side::Right);
    let rest_l = thigh_l.rest.rotation_rad;
    let rest_r = thigh_r.rest.rotation_rad;
    let rot_l = pose.overrides[&thigh_l.id].rotation_rad.unwrap();
    let rot_r = pose.overrides[&thigh_r.id].rotation_rad.unwrap();
    assert!((rot_l - rest_l - 0.55).abs() < 0.05, "left thigh swings fwd: {rot_l} vs rest {rest_l}");
    assert!((rot_r - rest_r + 0.55).abs() < 0.05, "right thigh swings back: {rot_r} vs rest {rest_r}");
    // Arm counter-swing: left arm opposite to left leg.
    let arm_l = role_bone(&def.skeleton, BoneRoleKind::UpperArm, Side::Left);
    let rot_arm = pose.overrides[&arm_l.id].rotation_rad.unwrap();
    assert!(
        (rot_arm - arm_l.rest.rotation_rad + 0.45).abs() < 0.05,
        "left arm counter-swings: {rot_arm}"
    );
}

#[test]
fn reopen_roundtrip_preserves_rig_state() {
    let state = build_state();
    let mut doc = load_scene();
    doc.set_rig_studio(Some(state.clone()));
    let raw = serde_json::to_string(&doc).unwrap();
    let reopened: SceneDocument = serde_json::from_str(&raw).unwrap();
    let again = reopened.rig_studio().expect("rig survives reopen");
    assert_eq!(again.instances, state.instances);
    assert_eq!(again.definitions, state.definitions);
    assert_eq!(again.active_clip, state.active_clip);
}

fn build_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(TransformPlugin);
    app.insert_resource(Assets::<Mesh>::default());
    app.insert_resource(Assets::<ColorMaterial>::default());
    app
}

fn bone_world(world: &World, entity: Entity) -> (f32, f32, f32) {
    let g = world.get::<GlobalTransform>(entity).expect("GlobalTransform");
    let m = g.to_matrix();
    (
        m.w_axis.x,
        m.w_axis.y,
        m.x_axis.y.atan2(m.x_axis.x),
    )
}

#[test]
fn play_advance_rotates_molino_and_moves_guardian() {
    let state = build_state();
    let mut app = build_app();
    let mut preview = RigPreviewState::default();
    sync_rig_studio(app.world_mut(), &mut preview, Some(&state), false, 0.0).unwrap();
    app.update();

    let runtime = preview.runtime.as_ref().unwrap();
    let molino = runtime.get(&sid("molino_inst")).unwrap();
    let guardian = runtime.get(&state.instances[0].id).unwrap();
    let rotor_entity = molino.rig.bones[&sid("rotor")];
    let root_id = state.definitions[0]
        .skeleton
        .bones
        .iter()
        .find(|b| b.parent.is_none())
        .unwrap()
        .id
        .clone();
    let guardian_root_entity = guardian.rig.bones[&root_id];

    let (_, _, rot0) = bone_world(app.world(), rotor_entity);
    let (gx0, _, _) = bone_world(app.world(), guardian_root_entity);
    // Spawn poses the authored instance pose (rest), not the clip:
    // the guardian root sits at its rest lane origin until Play
    // playback lands the clip pose.
    assert!((gx0 - LANE_ORIGIN_X).abs() < 1.0, "guardian spawns at rest lane origin: {gx0}");

    // Four 1-second Play advances.
    let mut angles = vec![rot0];
    let mut xs = vec![gx0];
    for _ in 0..5 {
        sync_rig_studio(app.world_mut(), &mut preview, Some(&state), true, 1000.0).unwrap();
        app.update();
        let (_, _, r) = bone_world(app.world(), rotor_entity);
        let (x, _, _) = bone_world(app.world(), guardian_root_entity);
        angles.push(r);
        xs.push(x);
    }
    for w in angles.windows(2) {
        let mut d = w[1] - w[0];
        while d > PI {
            d -= 2.0 * PI;
        }
        while d < -PI {
            d += 2.0 * PI;
        }
        assert!((d - FRAC_PI_2).abs() < 0.15, "rotor turns ~90°/s, got delta {d}");
    }
    // Guardian advances 60 uds/s toward lane end (x=310 at 3.67 s).
    assert!((xs[1] - 150.0).abs() < 15.0, "guardian x after 1 s: {}", xs[1]);
    assert!((xs[2] - 210.0).abs() < 15.0, "guardian x after 2 s: {}", xs[2]);
    assert!(xs[3] > xs[2] && xs[3] <= 315.0, "guardian nears lane end: {}", xs[3]);
    // Lane bound (310) is crossed at 3.67 s: at 4 s the guardian
    // is already heading back (290), and by 5 s it is at ~230.
    assert!(xs[4] < 310.0 && xs[4] > xs[3], "guardian reflected past bound: {}", xs[4]);
    assert!((xs[5] - 230.0).abs() < 15.0, "guardian x after 5 s: {}", xs[5]);
}

#[test]
#[ignore = "regenerate examples/lumi/rig-studio-567.json"]
fn regenerate_task567_rig_payload() {
    let state = build_state();
    let json = serde_json::to_string_pretty(&state).unwrap();
    std::fs::write(payload_path(), json + "\n").unwrap();
}
