//! TASK-217 (C11) real-input integration: a generated biped
//! driven by the shared `gameplay-runtime` systems
//! (TASK-190/203) with scripted `TickInput`s (L/R/J), while the
//! C11 walk/jump generators pose the rig from the root velocity.
//!
//! Assertions: root displacement matches analytic
//! `speed × dt × ticks`; the gait cycle stays phase-locked to
//! root speed (a stance foot is world-stationary tick to tick);
//! stance feet contact the declared terrain; a Space tick fires
//! the gameplay jump impulse and the generator's airborne arc
//! lifts both feet clear; at generator landing the feet contact
//! in rig space. Declared D1 limit (no gravity in
//! gameplay-runtime): the Bevy root y never returns after the
//! impulse — asserted explicitly below — so world-space
//! re-contact after a gameplay jump is NOT_RUN; the arc is
//! generator content, exactly as declared in `rig_motion`.
//!
//! Run: `bld rust cargo test -p editor-bevy --test motion_gameplay`

use std::time::Duration;

use bevy::input::InputPlugin;
use bevy::prelude::*;
use bevy::transform::TransformPlugin;
use editor_bevy::rig::{apply_rig_pose, spawn_rig};
use editor_model::document::Vec2;
use editor_model::ids::StableId;
use editor_model::rig::evaluate_fk;
use editor_model::rig_motion::{GaitParams, JumpParams, MotionGenerator, Terrain};
use editor_model::rig_templates::{RigTemplateKind, generate_rig_template};
use gameplay_runtime::{
    DEFAULT_TICK_DT_SECS, PlayerController, TickInput, add_gameplay_plugins, apply_tick_input,
    set_manual_clock,
};

const SPEED: f32 = 200.0;
const JUMP_FORCE: f32 = 400.0;
const CONTACT_TOL: f32 = 0.25;
const ANALYTIC_TOL: f32 = 0.5;

fn sid(s: &str) -> StableId {
    StableId::new(s)
}

fn foot_world(
    skeleton: &editor_model::rig::Skeleton,
    pose: &editor_model::rig::Pose,
    root_translation: Vec3,
    foot_id: &StableId,
) -> Vec2 {
    let world = evaluate_fk(skeleton, Some(pose)).unwrap();
    let p = world[foot_id].apply(Vec2::new(0.0, 0.0));
    Vec2::new(p.x + root_translation.x, p.y + root_translation.y)
}

#[test]
fn generated_biped_walks_and_jumps_under_real_gameplay_inputs() {
    let bundle = generate_rig_template(
        RigTemplateKind::Biped,
        &RigTemplateKind::Biped.default_params(),
        7,
    )
    .unwrap();
    let sk = bundle.skeleton.clone();
    let rest = evaluate_fk(&sk, None).unwrap();
    let terrain_y = rest[&sid("foot_left")].apply(Vec2::new(0.0, 0.0)).y;
    let terrain = Terrain::flat(terrain_y);
    let walk = MotionGenerator::walk(
        &sk,
        Some(&bundle.joint_limits),
        GaitParams {
            speed: SPEED,
            ..GaitParams::default()
        },
        terrain.clone(),
    )
    .unwrap();
    let jump = MotionGenerator::jump(
        &sk,
        Some(&bundle.joint_limits),
        JumpParams::default(),
        terrain.clone(),
    )
    .unwrap();

    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(InputPlugin);
    app.add_plugins(TransformPlugin);
    add_gameplay_plugins(&mut app, true);
    let tick_dt = Duration::from_secs_f32(DEFAULT_TICK_DT_SECS);
    set_manual_clock(app.world_mut(), tick_dt);
    app.update(); // warm-up on the empty world (shared-test pattern)
    let spawn = spawn_rig(
        app.world_mut(),
        &sk,
        None,
        Transform::default(),
    )
    .unwrap();
    app.world_mut().entity_mut(spawn.root).insert(PlayerController {
        speed: SPEED,
        jump_force: JUMP_FORCE,
    });
    app.update();

    let root_pos = |app: &App| app.world().get::<Transform>(spawn.root).unwrap().translation;

    // Driver: signed gait clock (phase integrates the actual
    // root velocity sign, as a gameplay driver would); jump
    // window switches posing to the jump generator.
    let mut gen_t_ms: f32 = 0.0;
    let mut jump_elapsed_ms: Option<f32> = None;
    let mut net_right_ticks: i32 = 0;
    let mut prev_stance: Vec<(StableId, Vec2)> = Vec::new();
    let mut saw_airborne = false;

    let script: Vec<TickInput> = {
        let mut v = vec![TickInput::LEFT, TickInput::LEFT];
        v.extend([TickInput::RIGHT; 6]);
        v.push(TickInput::JUMP);
        v.extend([TickInput::NONE; 10]);
        v
    };

    for (tick, input) in script.iter().enumerate() {
        let dir = if input.right {
            1.0
        } else if input.left {
            -1.0
        } else {
            0.0
        };
        net_right_ticks += if input.right {
            1
        } else if input.left {
            -1
        } else {
            0
        };
        apply_tick_input(app.world_mut(), input);
        set_manual_clock(app.world_mut(), tick_dt);
        app.update();
        let root = root_pos(&app);

        // Jump impulse evidence: exactly one tick of Space raises
        // the root by jump_force × dt and it never comes back (D1).
        if input.jump {
            assert!(
                (root.y - JUMP_FORCE * DEFAULT_TICK_DT_SECS).abs() < ANALYTIC_TOL,
                "jump impulse root y={}",
                root.y
            );
            jump_elapsed_ms = Some(100.0);
        }

        let pose = if let Some(elapsed) = jump_elapsed_ms {
            let pose = jump.sample(elapsed).unwrap();
            if (300.0..=500.0).contains(&elapsed) {
                // Airborne window: both feet world-clear.
                saw_airborne = true;
                for foot in [sid("foot_left"), sid("foot_right")] {
                    let p = foot_world(&sk, &pose, root, &foot);
                    assert!(
                        p.y > terrain_y + 20.0,
                        "airborne t={elapsed} foot {foot} world y={} (terrain {terrain_y})",
                        p.y
                    );
                }
            }
            jump_elapsed_ms = if elapsed >= jump.duration_ms() {
                None
            } else {
                Some(elapsed + 100.0)
            };
            pose
        } else {
            gen_t_ms += dir * DEFAULT_TICK_DT_SECS * 1000.0;
            walk.sample(gen_t_ms).unwrap()
        };
        apply_rig_pose(app.world_mut(), &spawn, &sk, Some(&pose)).unwrap();

        if jump_elapsed_ms.is_none() && !input.jump {
            // Walking phase assertions (root y is 0 before the
            // jump impulse, +40 after it per D1 — contact is
            // asserted pre-jump only).
            if root.y.abs() < 1.0 {
                let expected_x = net_right_ticks as f32 * SPEED * DEFAULT_TICK_DT_SECS;
                assert!(
                    (root.x - expected_x).abs() < ANALYTIC_TOL,
                    "tick {tick}: root x={} expected {expected_x}",
                    root.x
                );
                let gen_t = gen_t_ms;
                let support = walk.support_effectors_at(gen_t);
                assert!(!support.is_empty(), "tick {tick}: a stance foot exists");
                let mut now_stance: Vec<(StableId, Vec2)> = Vec::new();
                for foot in &support {
                    let p = foot_world(&sk, &pose, root, foot);
                    assert!(
                        (p.y - terrain_y).abs() <= CONTACT_TOL,
                        "tick {tick}: stance foot {foot} world y={} terrain {terrain_y}",
                        p.y
                    );
                    now_stance.push((foot.clone(), p));
                }
                // Phase lock: a foot in stance on consecutive
                // ticks does not skate in world space.
                for (foot, prev) in &prev_stance {
                    if let Some((_, now)) = now_stance.iter().find(|(f, _)| f == foot) {
                        assert!(
                            (now.x - prev.x).abs() <= 0.6,
                            "tick {tick}: stance foot {foot} skated {} -> {}",
                            prev.x,
                            now.x
                        );
                    }
                }
                prev_stance = now_stance;
            }
        }
        let _ = tick;
    }

    assert!(saw_airborne, "airborne window was sampled");
    // D1 evidence: the gameplay root never descends (no gravity),
    // so world-space landing re-contact is NOT_RUN by design.
    let root_end = root_pos(&app);
    assert!(
        (root_end.y - JUMP_FORCE * DEFAULT_TICK_DT_SECS).abs() < ANALYTIC_TOL,
        "D1: root y stays elevated (no gravity), y={}",
        root_end.y
    );
    // Rig-space landing: the jump generator's end pose plants
    // both feet on the declared terrain exactly.
    let land = jump.sample(jump.duration_ms()).unwrap();
    for foot in [sid("foot_left"), sid("foot_right")] {
        let p = foot_world(&sk, &land, Vec3::ZERO, &foot);
        assert!(
            (p.y - terrain_y).abs() <= CONTACT_TOL,
            "rig-space landing foot {foot} y={} terrain {terrain_y}",
            p.y
        );
    }

    // Final propagation: Bevy GlobalTransform of a foot matches
    // the analytic root + pure-FK composition.
    apply_tick_input(app.world_mut(), &TickInput::NONE);
    set_manual_clock(app.world_mut(), tick_dt);
    let pose = walk.sample(gen_t_ms).unwrap();
    apply_rig_pose(app.world_mut(), &spawn, &sk, Some(&pose)).unwrap();
    app.update();
    let root = root_pos(&app);
    let foot_entity = spawn.bones[&sid("foot_left")];
    let global = app
        .world()
        .get::<GlobalTransform>(foot_entity)
        .unwrap()
        .translation();
    let analytic = foot_world(&sk, &pose, root, &sid("foot_left"));
    assert!(
        (global.x - analytic.x).abs() <= 1e-3 && (global.y - analytic.y).abs() <= 1e-3,
        "foot global ({},{}) vs analytic ({},{})",
        global.x,
        global.y,
        analytic.x,
        analytic.y
    );
}
