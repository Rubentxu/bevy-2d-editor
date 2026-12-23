//! TASK-224 (C18) — real Bevy offscreen lighting witness (GPU).
//!
//! Marked `#[ignore]` like the sibling harness render tests so the
//! default `cargo test` run does not pay the Bevy-render compile/GPU
//! cost. Run explicitly (the only supported way — with `bld`, never
//! bare):
//!
//! ```text
//! CARGO_TARGET_DIR=$PWD/target bld rust cargo test -p editor-application --test sprite_illuminator_light -- --ignored --nocapture
//! ```
//!
//! What this proves (AC "luz real Bevy offscreen"): a height ridge
//! is converted by the pure model to a normal map, bound together
//! with a white albedo and a black emissive map to a sprite in the
//! EXISTING `examples-bevy-harness` offscreen runner (render-target
//! image, no window, manual clock), lit by the C18
//! `IlluminatedSpriteMaterial` (C07 sprite-extension pattern), and
//! the captured PNG is probed at real pixels: the slope facing the
//! tangent-space light direction must render measurably brighter
//! than the opposite slope.
//!
//! If no usable wgpu backend exists, capture fails with the
//! runner's timeout error and this test FAILS with that message —
//! the honest NOT_RUN declaration for the run; no synthetic image
//! is ever substituted (same contract as `offscreen_render.rs`).

use std::collections::BTreeMap;
use std::path::PathBuf;

use bevy::image::Image;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureFormat};
use editor_bevy::sprite_illuminator::{IlluminatedSpriteMaterial, IlluminatorMaterialPlugin};
use editor_model::sprite_illuminator::{
    GradientMethod, HeightField, NormalConvention, NormalParams, height_to_normal_map,
};
use examples_bevy_harness::{OffscreenOptions, OffscreenRunner};

/// Build a Bevy `Image` from RGBA8 pixels with an explicit texture
/// format (linear maps MUST use `Rgba8Unorm`, never `...Srgb`).
fn bevy_image(width: u32, height: u32, pixels: &[[u8; 4]], format: TextureFormat) -> Image {
    let mut image = Image::default();
    image.data = Some(pixels.iter().flatten().copied().collect());
    image.texture_descriptor.size = Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    image.texture_descriptor.format = format;
    image.sampler = bevy::image::ImageSampler::nearest();
    image
}

fn temp_png(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "illuminator-light-test-{}-{tag}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(&dir).expect("temp dir creates");
    dir.join("capture.png")
}

#[test]
#[ignore = "GPU offscreen render (bld, explicit --ignored like offscreen_render)"]
fn lit_slope_facing_light_is_brighter_than_opposite_slope() {
    // Height ridge: rises toward the centre from the left, falls
    // away to the right (constant along y). Left slope: gx > 0 =>
    // OpenGL nx < 0. Light direction (tangent space, TO the light)
    // points left-and-out: (-0.8, 0, 0.6). Expected diffuse terms:
    // left ~0.88 vs right ~0.21 (strength 8 => |nx|~0.42 after norm).
    let (w, h) = (64u32, 32u32);
    let mut data = Vec::with_capacity((w * h) as usize);
    for _y in 0..h {
        for x in 0..w {
            data.push(-((x as f32 - 31.5).abs()) * 0.06);
        }
    }
    let field = HeightField::from_data(w, h, data, false).unwrap();
    let normal_map = height_to_normal_map(
        &field,
        &NormalParams {
            strength: 8.0,
            method: GradientMethod::Sobel,
            convention: NormalConvention::OpenGl,
        },
    )
    .unwrap();
    // Sanity on the generated texels being fed to the GPU: left of
    // the ridge R < 128 (nx<0), right of it R > 128.
    assert!(
        normal_map.pixels[(16 * w + 16) as usize][0] < 128,
        "left slope nx<0"
    );
    assert!(
        normal_map.pixels[(16 * w + 48) as usize][0] > 128,
        "right slope nx>0"
    );

    let normal_pixels = normal_map.pixels.clone();
    let albedo_pixels = vec![[255u8, 255, 255, 255]; (w * h) as usize];
    let emissive_pixels = vec![[0u8, 0, 0, 255]; (w * h) as usize];

    let capture_path = temp_png("ridge");
    let mut runner = OffscreenRunner::with_configurer(
        &BTreeMap::new(),
        OffscreenOptions {
            width: 480,
            height: 320,
            ..OffscreenOptions::default()
        },
        move |app: &mut App| {
            app.add_plugins(IlluminatorMaterialPlugin);
            app.add_systems(Startup, move |world: &mut World| {
                let albedo = world.resource_mut::<Assets<Image>>().add(bevy_image(
                    w,
                    h,
                    &albedo_pixels,
                    TextureFormat::Rgba8UnormSrgb,
                ));
                let normal = world.resource_mut::<Assets<Image>>().add(bevy_image(
                    w,
                    h,
                    &normal_pixels,
                    TextureFormat::Rgba8Unorm,
                ));
                let emissive = world.resource_mut::<Assets<Image>>().add(bevy_image(
                    w,
                    h,
                    &emissive_pixels,
                    TextureFormat::Rgba8Unorm,
                ));
                let material = world
                    .resource_mut::<Assets<IlluminatedSpriteMaterial>>()
                    .add(IlluminatedSpriteMaterial::new(
                        normal,
                        emissive,
                        Vec3::new(-0.8, 0.0, 0.6),
                        Vec3::ONE,
                        0.1,
                        1.0,
                    ));
                world.spawn((
                    Sprite {
                        image: albedo,
                        custom_size: Some(Vec2::new(200.0, 100.0)),
                        ..default()
                    },
                    SpriteMaterial(material),
                    Transform::from_xyz(0.0, 0.0, 999.0),
                ));
            });
        },
    );
    runner
        .capture(&capture_path)
        .expect("offscreen capture must produce a real frame (no wgpu backend => honest failure)");

    let img = image::open(&capture_path)
        .expect("capture decodes")
        .to_rgba8();
    assert_eq!(img.dimensions(), (480, 320));
    // Mean red byte over an inner-slope probe box (well away from
    // the ridge seam, the quad edges and the harness sprites,
    // which sit under our 200x100 quad at z=999 covering the
    // centre x140..340 / y110..210 screen region).
    let mean_red = |x0: u32, x1: u32| -> f64 {
        let mut sum = 0u64;
        let mut n = 0u64;
        for y in 145..175 {
            for x in x0..x1 {
                sum += img.get_pixel(x, y)[0] as u64;
                n += 1;
            }
        }
        sum as f64 / n as f64
    };
    let left = mean_red(170, 205);
    let right = mean_red(275, 310);
    assert!(
        left > right + 20.0,
        "slope facing the light must render brighter: left={left:.1} right={right:.1}"
    );
    assert!(
        left > 180.0,
        "facing slope should be near-full bright, got {left:.1}"
    );
    assert!(
        right < 170.0,
        "opposite slope should be ambient-dominated, got {right:.1}"
    );
    let _ = std::fs::remove_file(&capture_path);
}

// ── CPU mirror specification (runs without a GPU) ─────────────────────────
// The shader math in `sprite_illuminated.wesl` mirrors
// `editor_bevy::sprite_illuminator::shade_illuminated`; these tests
// pin that arithmetic so the GPU witness above derives its
// expectations from the same numbers. (Unit tests inside
// editor-bevy would pull its audio dev-dependencies / alsa-sys,
// unavailable on this machine; the mirror is exercised here, where
// the lib already builds without them.)

#[test]
fn cpu_mirror_facing_slope_beats_opposite_slope() {
    use editor_bevy::sprite_illuminator::shade_illuminated;
    let facing = [70u8, 128, 240];
    let away = [186u8, 128, 240];
    let light = [-0.6, 0.0, 0.8];
    let albedo = [0.5, 0.5, 0.5];
    let lit = shade_illuminated(albedo, facing, [0.0; 3], light, [1.0; 3], 0.15, 1.0);
    let dark = shade_illuminated(albedo, away, [0.0; 3], light, [1.0; 3], 0.15, 1.0);
    assert!(
        lit[0] > dark[0] + 0.1,
        "facing {lit:?} must beat away {dark:?}"
    );
    let flat = shade_illuminated(
        albedo,
        [128, 128, 255],
        [0.0; 3],
        light,
        [1.0; 3],
        0.15,
        1.0,
    );
    assert!(flat[0] > dark[0] && lit[0] > flat[0]);
    let glowing = shade_illuminated(albedo, away, [0.2, 0.0, 0.0], light, [1.0; 3], 0.15, 2.0);
    assert!((glowing[0] - (dark[0] + 0.4)).abs() < 1e-6);
}

#[test]
fn material_constructor_normalizes_and_falls_back() {
    use bevy::math::{Vec3, Vec4};
    let m = IlluminatedSpriteMaterial::new(
        Handle::default(),
        Handle::default(),
        Vec3::ZERO,
        Vec3::ONE,
        0.2,
        1.0,
    );
    assert_eq!(m.dir_params, Vec4::new(0.0, 0.0, 1.0, 0.2));
    let m2 = IlluminatedSpriteMaterial::new(
        Handle::default(),
        Handle::default(),
        Vec3::new(2.0, 0.0, 0.0),
        Vec3::ONE,
        0.2,
        1.0,
    );
    assert_eq!(m2.dir_params.x, 1.0);
}
