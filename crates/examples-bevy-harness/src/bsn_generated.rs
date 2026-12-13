//! Generated Rust BSN for the `platformer-minimal` sample (TASK-64).
//!
//! These four functions are the exact output of
//! `editor_bevy::bsn_codegen::emit_bsn_source_from_document` for the
//! sample scene assets, as committed under
//! `examples/platformer-minimal/export/*.bsn` and pinned by
//! `crates/editor-bevy/tests/bsn_codegen_canonical_sample.rs`. They
//! prove the generated Rust BSN compiles against Bevy 0.20.1 and
//! instantiates through `Commands::spawn_scene_list`; the `Ready`
//! signal for each instantiation (and its descendants) is observed
//! in `tests/bsn_ready.rs`.
//!
//! Supported subset exercised here: `Name`, `Transform`, `Sprite`
//! (color-only; empty asset paths omit `image:`), `Anchor`, and the
//! harness `game.*` mirrors `PlayerController` / `EnemyPatrol`
//! (scalar fields only). Anything else is diagnosed at emission
//! time by `bsn_codegen` warnings (TASK-64 AC3).

use bevy::prelude::*;
use bevy::sprite::Anchor;

use crate::components::{EnemyPatrol, PlayerController};

pub fn spawn_platformer_minimal_player(mut commands: Commands) {
    commands.spawn_scene_list(bsn_list! {
        #ent_player_root
        Name("Player")
        Sprite { color: Color::srgba(0.2, 0.4, 0.9, 1.0) }
        Transform { translation: Vec3::new(0.0, 0.0, 0.0), rotation: Quat::from_rotation_z(0.0), scale: Vec3::new(1.0, 1.0, 1.0) }
        PlayerController { jump_force: 400.0, speed: 200.0 }
    });
}

pub fn spawn_platformer_minimal_enemy(mut commands: Commands) {
    commands.spawn_scene_list(bsn_list! {
        #ent_enemy_root
        Name("Enemy")
        Sprite { color: Color::srgba(0.9, 0.2, 0.2, 1.0) }
        Transform { translation: Vec3::new(0.0, 0.0, 0.0), rotation: Quat::from_rotation_z(0.0), scale: Vec3::new(1.0, 1.0, 1.0) }
        EnemyPatrol { patrol_range: 150.0, speed: 60.0 }
    });
}

pub fn spawn_platformer_minimal_ground(mut commands: Commands) {
    commands.spawn_scene_list(bsn_list! {
        #ent_ground_root
        Name("Ground")
        Sprite { color: Color::srgba(0.3, 0.6, 0.3, 1.0) }
        Anchor(Vec2::new(0.0, -0.5))
        Transform { translation: Vec3::new(0.0, 0.0, 0.0), rotation: Quat::from_rotation_z(0.0), scale: Vec3::new(1.0, 1.0, 1.0) }
    });
}

pub fn spawn_platformer_minimal_pickup(mut commands: Commands) {
    commands.spawn_scene_list(bsn_list! {
        #ent_pickup_root
        Name("Pickup")
        Sprite { color: Color::srgba(0.95, 0.85, 0.2, 1.0) }
        Transform { translation: Vec3::new(0.0, 0.0, 0.0), rotation: Quat::from_rotation_z(0.0), scale: Vec3::new(1.0, 1.0, 1.0) }
    });
}

// The `game.*` bodies above resolve `PlayerController` /
// `EnemyPatrol` by Rust type path at compile time, so the imports
// are load-bearing for the macro expansions (not unused).
#[allow(dead_code)]
fn _game_component_types_in_scope() {
    let _ = PlayerController::default();
    let _ = EnemyPatrol::default();
}
