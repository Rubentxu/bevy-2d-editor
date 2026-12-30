//! TASK-223 (C17) sensor witness: authored colliders agree with the
//! existing positional-sensor runtime at the bounds level.
//!
//! `positional_sensors` is the already-tested sensor runtime (AABB +
//! effective-name matching, TASK-161). This fixture derives each
//! authored collider's bounds into that runtime's `Aabb` shape and
//! asserts the two levels agree on detection: overlap fires both,
//! separation fires neither. Filter/role semantics live in the model
//! contact query (covered by `physics_authoring` in editor-model);
//! wiring filters into the positional producer itself is NOT_RUN
//! (see the `physics` module docs) — this witness proves the levels
//! are compatible, not that they are yet the same code path.

use editor_bevy::positional_sensors::{Aabb, SensorCandidate, compute_sensor_value};
use editor_model::document::Vec2;
use editor_model::geometry::ColliderPolygon;
use editor_model::ids::StableId;
use editor_model::physics::{
    AuthoredCollider, BakeOptions, BakedContactProbe, ColliderRole, ColliderSource,
    CollisionFilter, CompatibilityVerdict, ContactDestination, ContactKind, LAYER_PLAYER,
    LAYER_SENSOR, LAYER_WORLD, PhysicsMaterial, assess_contact_destination, contact_between,
    run_baked_contact_tape,
};

fn aabb_of(collider: &AuthoredCollider) -> Aabb {
    let b = collider.bounds().expect("baked collider has bounds");
    Aabb {
        min_x: b.min.x,
        min_y: b.min.y,
        max_x: b.max.x,
        max_y: b.max.y,
    }
}

fn zone_and_hero(hero_x: f32) -> (AuthoredCollider, AuthoredCollider) {
    let zone = AuthoredCollider::bake(
        StableId::new("zone-body"),
        Some(StableId::new("zone")),
        ColliderRole::Sensor,
        PhysicsMaterial::default(),
        CollisionFilter::new(LAYER_SENSOR, LAYER_PLAYER).unwrap(),
        ColliderSource::Polygon(ColliderPolygon {
            points: vec![
                Vec2::new(0.0, 0.0),
                Vec2::new(6.0, 0.0),
                Vec2::new(6.0, 6.0),
                Vec2::new(0.0, 6.0),
            ],
        }),
        BakeOptions::default(),
    )
    .unwrap();
    let hero = AuthoredCollider::bake(
        StableId::new("hero-body"),
        Some(StableId::new("hero")),
        ColliderRole::Solid,
        PhysicsMaterial::default(),
        CollisionFilter::new(LAYER_PLAYER, LAYER_SENSOR).unwrap(),
        ColliderSource::Polygon(ColliderPolygon {
            points: vec![
                Vec2::new(hero_x, 2.0),
                Vec2::new(hero_x + 1.0, 2.0),
                Vec2::new(hero_x + 1.0, 3.0),
                Vec2::new(hero_x, 3.0),
            ],
        }),
        BakeOptions::default(),
    )
    .unwrap();
    (zone, hero)
}

#[test]
fn positional_sensor_and_model_contact_agree_on_overlap() {
    // Hero inside the zone: positional collision sensor fires (1.0)
    // and the model contact query reports Sensing.
    let (zone, hero) = zone_and_hero(2.0);
    let candidates = vec![SensorCandidate {
        entity_bits: 7,
        effective_name: "Player".to_string(),
        aabb: aabb_of(&hero),
    }];
    let (value, has_target) = compute_sensor_value(true, 3, &aabb_of(&zone), "player", &candidates);
    assert_eq!((value, has_target), (1.0, true));

    let contact = contact_between(&zone, &hero).expect("model contact agrees");
    assert_eq!(contact.kind, ContactKind::Sensing);
}

#[test]
fn positional_sensor_and_model_contact_agree_on_separation() {
    // Hero far outside the zone: neither level reports anything.
    let (zone, hero) = zone_and_hero(20.0);
    let candidates = vec![SensorCandidate {
        entity_bits: 7,
        effective_name: "Player".to_string(),
        aabb: aabb_of(&hero),
    }];
    let (value, has_target) = compute_sensor_value(true, 3, &aabb_of(&zone), "player", &candidates);
    assert_eq!((value, has_target), (0.0, true));
    assert!(contact_between(&zone, &hero).is_none());
}

// ── TASK-773: same tape through the Player positional producer ──────────

#[test]
fn player_tape_agrees_on_piece_and_outside_but_not_in_notch() {
    // AC2/AC3 at Player level: one tape, two runners. Runner A is
    // the exact baked-geometry tape; runner B is the Player's
    // positional producer core (`compute_sensor_value`, the same
    // function the per-step system feeds) over the same per-tick
    // bounds. The fixture maps them explicitly: sensor owner bits 3
    // stand for the world collider, candidate bits 7 / effective
    // name "Player" stand for the probe (owner entity `Player`,
    // collider id `player-body`).
    let world = AuthoredCollider::bake(
        StableId::new("l-world"),
        Some(StableId::new("level")),
        ColliderRole::Solid,
        PhysicsMaterial::default(),
        CollisionFilter::permissive(LAYER_WORLD).unwrap(),
        ColliderSource::Polygon(editor_model::geometry::ColliderPolygon {
            points: vec![
                Vec2::new(0.0, 0.0),
                Vec2::new(6.0, 0.0),
                Vec2::new(6.0, 2.0),
                Vec2::new(2.0, 2.0),
                Vec2::new(2.0, 6.0),
                Vec2::new(0.0, 6.0),
            ],
        }),
        BakeOptions {
            decompose_convex: true,
            ..BakeOptions::default()
        },
    )
    .unwrap();
    let probe = BakedContactProbe::new(
        StableId::new("player-body"),
        Some(StableId::new("Player")),
        ColliderRole::Solid,
        PhysicsMaterial::default(),
        CollisionFilter::permissive(LAYER_PLAYER).unwrap(),
        Vec2::new(0.5, 0.5),
    )
    .unwrap();
    // tick 0 outside / tick 1 notch / tick 2 on the piece.
    let centres = [
        Vec2::new(10.0, 10.0),
        Vec2::new(4.0, 4.0),
        Vec2::new(1.5, 1.0),
    ];
    let reports = run_baked_contact_tape(&world, &probe, &centres).unwrap();
    let owner = aabb_of(&world);

    let player_values: Vec<f32> = centres
        .iter()
        .map(|centre| {
            let b = probe.bounds_at(*centre);
            let candidates = vec![SensorCandidate {
                entity_bits: 7,
                effective_name: "Player".to_string(),
                aabb: Aabb {
                    min_x: b.min.x,
                    min_y: b.min.y,
                    max_x: b.max.x,
                    max_y: b.max.y,
                },
            }];
            let (value, has_target) = compute_sensor_value(true, 3, &owner, "player", &candidates);
            assert!(has_target, "Player candidate must match at every tick");
            value
        })
        .collect();

    // Outside: both runners silent. Piece: both fire on tick 2 with
    // the exact contact naming world/probe ids (AC2 agreement).
    assert_eq!(player_values, vec![0.0, 1.0, 1.0]);
    assert!(reports[0].contact.is_none());
    let contact = reports[2].contact.as_ref().expect("piece contact");
    assert_eq!(contact.a, world.id);
    assert_eq!(contact.b, probe.id);
    assert!(reports[2].filters_collide);
    assert_eq!(player_values[2], 1.0);

    // Notch: the Player producer fires (bounds overlap) while the
    // baked geometry denies contact — the Player path does not
    // consume the contour, so compatibility is blocked with the
    // divergent tick named (AC3 negative destination, real Player).
    assert!(reports[1].contact.is_none());
    assert_eq!(
        player_values[1], 1.0,
        "bounds producer over-claims the notch"
    );
    match assess_contact_destination(ContactDestination::BoundsOnly, &world, &probe, &reports) {
        CompatibilityVerdict::Blocked { tick, reason, .. } => {
            assert_eq!(tick, Some(1), "{reason}");
        }
        other => panic!("Player bounds destination must be blocked, got {other:?}"),
    }
}
