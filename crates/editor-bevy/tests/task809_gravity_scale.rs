//! TASK-809: gravity campaign scale/pivot contract across all eight
//! levels plus the legacy scale-1 sprite fixture.

use editor_bevy::actor_reading::SPRITE_QUAD_SIZE;
use editor_bevy::anchor_str_to_normalized_offset;
use editor_bevy::player_presentation::{COLOR_QUAD_SIZE_PX, resolve_sprite};
use editor_bevy::positional_sensors::{Aabb, aabb_from_parts};
use gameplay_runtime::components::parse_platform_collider;
use std::path::PathBuf;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn approx(a: f32, b: f32, context: &str) {
    assert!((a - b).abs() < 1e-3, "{context}: {a} != {b}");
}

fn values<'a>(entity: &'a serde_json::Value, type_id: &str) -> Option<&'a serde_json::Value> {
    entity["components"]
        .as_array()?
        .iter()
        .find(|c| c["type_id"] == type_id)
        .map(|c| &c["values"])
}

fn f32_at(value: &serde_json::Value, path: &[&str]) -> f32 {
    let mut v = value;
    for key in path {
        v = &v[*key];
    }
    v.as_f64().expect("number") as f32
}

fn visible_aabb(transform: &serde_json::Value, sprite: &serde_json::Value) -> (Aabb, [f32; 2]) {
    let translation = (
        f32_at(transform, &["translation", "x"]),
        f32_at(transform, &["translation", "y"]),
    );
    let scale = (
        f32_at(transform, &["scale", "x"]),
        f32_at(transform, &["scale", "y"]),
    );
    let anchor = anchor_str_to_normalized_offset(sprite["anchor"].as_str().unwrap_or("Center"));
    let size = [
        scale.0.abs() * SPRITE_QUAD_SIZE,
        scale.1.abs() * SPRITE_QUAD_SIZE,
    ];
    (
        aabb_from_parts(translation, (size[0], size[1]), anchor, 0.0),
        size,
    )
}

#[test]
fn gravity_levels_visible_boxes_match_their_platform_colliders() {
    let scenes = repo_root().join("examples/lumi/campana/gravedad/project/scenes");
    for level in 1..=8 {
        let path = scenes.join(format!("nivel-{level}.scene.json"));
        let text = std::fs::read_to_string(&path).expect("gravity scene committed");
        let scene: serde_json::Value = serde_json::from_str(&text).expect("valid JSON");
        let entities = scene["entities"].as_array().expect("entities array");
        let mut ground = 0usize;
        let mut platforms = 0usize;
        for entity in entities {
            let (Some(transform), Some(sprite), Some(collider_values)) = (
                values(entity, "editor.Transform2D"),
                values(entity, "editor.Sprite2D"),
                values(entity, "game.PlatformCollider"),
            ) else {
                continue;
            };
            let name = entity["name"].as_str().unwrap_or("");
            let collider = parse_platform_collider(collider_values);
            let box_ = collider.world_box([
                f32_at(transform, &["translation", "x"]),
                f32_at(transform, &["translation", "y"]),
                0.0,
            ]);
            // Asset sprites (Player/Goal) keep their natural image size; a
            // platformer actor's collider is explicit physics data and is
            // not expected to match the sprite quad. Record both bounds
            // explicitly instead of equating them.
            if !sprite
                .get("asset")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .is_empty()
            {
                if name == "Player" {
                    let resolved = resolve_sprite(sprite, &[], None, 0);
                    assert_eq!(resolved.asset, "lumi.png", "nivel-{level} player asset");
                    assert_eq!(
                        resolved.custom_size, None,
                        "nivel-{level} player visual keeps the natural asset size"
                    );
                    assert_eq!(
                        collider.half_size,
                        [16.0, 16.0],
                        "nivel-{level} player physical half extents"
                    );
                    assert!(!collider.one_way, "nivel-{level} player is solid");
                    approx(
                        box_[1] - box_[0],
                        32.0,
                        &format!("nivel-{level} player physical width"),
                    );
                }
                continue;
            }
            let (aabb, size) = visible_aabb(transform, sprite);
            let label = format!("nivel-{level} {name}");
            approx(aabb.min_x, box_[0], &format!("{label} left"));
            approx(aabb.max_x, box_[1], &format!("{label} right"));
            approx(aabb.max_y, box_[2], &format!("{label} top"));
            approx(aabb.min_y, box_[3], &format!("{label} bottom"));
            // The reference quad is 100x100: authored scale must be
            // world size / 100, never the world units written raw.
            approx(
                size[0],
                2.0 * collider.half_size[0],
                &format!("{label} visible width"),
            );
            approx(
                size[1],
                2.0 * collider.half_size[1],
                &format!("{label} visible height"),
            );
            if name == "Ground" {
                ground += 1;
                assert!(!collider.one_way, "{label} is solid");
                approx(aabb.max_y, -260.0, &format!("{label} top"));
                approx(aabb.min_y, -300.0, &format!("{label} bottom"));
                approx(
                    aabb.max_y + 16.0,
                    -244.0,
                    &format!("{label} standing origin"),
                );
            } else if name == "Platform" {
                platforms += 1;
                assert!(collider.one_way, "{label} is one-way");
                approx(aabb.max_y - aabb.min_y, 24.0, &format!("{label} height"));
            }
        }
        assert_eq!(ground, 1, "nivel-{level} authors exactly one solid Ground");
        if level != 7 {
            assert!(platforms >= 1, "nivel-{level} authors floating platforms");
        }
    }
}

#[test]
fn legacy_scale_one_sprites_keep_the_reference_quad() {
    // Edition/Play (preview quad) and Player presentation share the
    // same 100-unit reference quad: one factor, never applied twice.
    assert_eq!(
        COLOR_QUAD_SIZE_PX, SPRITE_QUAD_SIZE,
        "preview and Player reference quads agree"
    );
    // Historical TASK-569 campaign fixtures are untouched (same "do not
    // reopen" marker): a scale-1 colour-only sprite resolves to the
    // 100x100 reference quad and a scale-1 asset sprite keeps its
    // natural size (no double scaling introduced by TASK-809).
    let path = repo_root().join("examples/lumi/campana/scenes/nivel-1.scene.json");
    let scene: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("legacy fixture")).unwrap();
    let mut color_scale_one = 0usize;
    let mut asset_scale_one = 0usize;
    for entity in scene["entities"].as_array().expect("entities array") {
        let (Some(transform), Some(sprite)) = (
            values(entity, "editor.Transform2D"),
            values(entity, "editor.Sprite2D"),
        ) else {
            continue;
        };
        let scale = (
            f32_at(transform, &["scale", "x"]),
            f32_at(transform, &["scale", "y"]),
        );
        if scale != (1.0, 1.0) {
            continue;
        }
        let (_aabb, size) = visible_aabb(transform, sprite);
        let resolved = resolve_sprite(sprite, &[], None, 0);
        if resolved.asset.is_empty() {
            color_scale_one += 1;
            assert_eq!(
                size,
                [SPRITE_QUAD_SIZE, SPRITE_QUAD_SIZE],
                "colour scale-1 quad"
            );
            assert_eq!(
                resolved.custom_size,
                Some([SPRITE_QUAD_SIZE, SPRITE_QUAD_SIZE])
            );
        } else {
            asset_scale_one += 1;
            assert_eq!(resolved.custom_size, None, "asset keeps natural size");
            assert_eq!(
                size,
                [SPRITE_QUAD_SIZE, SPRITE_QUAD_SIZE],
                "asset scale-1 fallback quad"
            );
        }
    }
    assert!(
        color_scale_one >= 1,
        "legacy fixture has colour scale-1 sprites"
    );
    assert!(
        asset_scale_one >= 1,
        "legacy fixture has asset scale-1 sprites"
    );
}
