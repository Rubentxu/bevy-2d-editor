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
    AuthoredCollider, BakeOptions, ColliderRole, ColliderSource, CollisionFilter, ContactKind,
    LAYER_PLAYER, LAYER_SENSOR, PhysicsMaterial, contact_between,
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
