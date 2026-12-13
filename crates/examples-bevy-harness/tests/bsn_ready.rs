//! Integration test (TASK-64): the generated Rust BSN for the
//! `platformer-minimal` sample compiles against Bevy 0.20.1,
//! instantiates through `Commands::spawn_scene_list`, and the
//! `Ready` event fires for each spawned entity (including
//! descendants) on that instantiation path.
//!
//! The test is marked `#[ignore]` so the default `cargo test` run
//! does not pay the Bevy compile cost (same convention as the other
//! harness tests). To run explicitly:
//!
//! ```text
//! cargo test -p examples-bevy-harness --test bsn_ready -- --ignored
//! ```
//!
//! Scope notes:
//! - The sample sprites are color-only (empty asset path), so the
//!   immediate-instantiation case has no async dependencies. The
//!   queued case below adds a real async image dependency through a
//!   stub loader and verifies availability once `Ready` fires.
//! - `Ready` only certifies this scene-instantiation route; it does
//!   not certify unrelated loads or the editor preview cycle.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Arc, Mutex};

use bevy::app::TaskPoolPlugin;
use bevy::asset::io::memory::{Dir, MemoryAssetReader};
use bevy::asset::io::{AssetSourceBuilder, AssetSourceId, Reader};
use bevy::asset::{AssetLoader, AssetPlugin, AssetServer, Assets, LoadContext};
use bevy::image::ImagePlugin;
use bevy::prelude::*;
use bevy::scene::{Ready, ScenePlugin};
use bevy::sprite::Anchor;
use examples_bevy_harness::{
    EnemyPatrol, PlayerController, spawn_platformer_minimal_enemy, spawn_platformer_minimal_ground,
    spawn_platformer_minimal_pickup, spawn_platformer_minimal_player,
};

type ReadyTracker = Arc<Mutex<Vec<Entity>>>;

fn ready_observer(tracker: ReadyTracker) -> impl FnMut(On<Ready>) + Clone {
    move |ready: On<Ready>| {
        tracker.lock().unwrap().push(ready.entity);
    }
}

fn test_app() -> (App, ReadyTracker) {
    let mut app = App::new();
    app.add_plugins((
        TaskPoolPlugin::default(),
        AssetPlugin::default(),
        ScenePlugin,
    ));
    let tracker: ReadyTracker = Arc::new(Mutex::new(Vec::new()));
    app.add_observer(ready_observer(tracker.clone()));
    (app, tracker)
}

fn entities_by_name(world: &World) -> BTreeMap<String, Entity> {
    let mut map = BTreeMap::new();
    for e in world.iter_entities() {
        let e = e.id();
        if let Some(name) = world.get::<Name>(e) {
            map.insert(name.as_str().to_string(), e);
        }
    }
    map
}

fn spawn_all_generated(mut commands: Commands) {
    spawn_platformer_minimal_player(commands.reborrow());
    spawn_platformer_minimal_enemy(commands.reborrow());
    spawn_platformer_minimal_ground(commands.reborrow());
    spawn_platformer_minimal_pickup(commands);
}

/// Immediate instantiation: the exact generated spawn functions for
/// the platformer sample run through `Commands::spawn_scene_list`,
/// and `Ready` fires once per spawned root entity.
#[test]
#[ignore = "Run explicitly with: cargo test -p examples-bevy-harness --test bsn_ready -- --ignored"]
fn generated_bsn_instantiates_and_ready_fires() {
    let (mut app, tracker) = test_app();
    app.add_systems(Startup, spawn_all_generated);
    app.update();

    let world = app.world();
    let by_name = entities_by_name(world);
    let expected_names: BTreeSet<&str> = ["Player", "Enemy", "Ground", "Pickup"]
        .into_iter()
        .collect();
    let actual_names: BTreeSet<&str> = by_name.keys().map(String::as_str).collect();
    assert_eq!(actual_names, expected_names, "all 4 sample roots spawned");

    let player = by_name["Player"];
    let pc = world
        .get::<PlayerController>(player)
        .expect("Player must carry PlayerController from generated BSN");
    assert_eq!(pc.speed, 200.0);
    assert_eq!(pc.jump_force, 400.0);
    let sprite = world
        .get::<Sprite>(player)
        .expect("Player must carry Sprite");
    let c = sprite.color.to_srgba();
    assert!(
        (c.red - 0.2).abs() < 1e-6,
        "player sprite red tint, got {c:?}"
    );
    assert!(world.get::<Transform>(player).is_some());

    let enemy = by_name["Enemy"];
    let ep = world
        .get::<EnemyPatrol>(enemy)
        .expect("Enemy must carry EnemyPatrol from generated BSN");
    assert_eq!(ep.speed, 60.0);
    assert_eq!(ep.patrol_range, 150.0);

    let ground = by_name["Ground"];
    let anchor = world
        .get::<Anchor>(ground)
        .expect("Ground must carry Anchor from generated BSN");
    assert_eq!(anchor.x, 0.0);
    assert_eq!(anchor.y, -0.5);

    let ready = tracker.lock().unwrap().clone();
    let ready_set: BTreeSet<Entity> = ready.iter().copied().collect();
    let spawned_set: BTreeSet<Entity> = by_name.values().copied().collect();
    assert_eq!(
        ready_set, spawned_set,
        "Ready must fire exactly once per spawned entity"
    );
    assert_eq!(ready.len(), 4, "no duplicate Ready events");
}

/// Descendants: `Ready` fires for a nested child (the `Children`
/// shape `bsn_codegen` emits) before its parent.
#[test]
#[ignore = "Run explicitly with: cargo test -p examples-bevy-harness --test bsn_ready -- --ignored"]
fn ready_fires_for_descendants_before_root() {
    let (mut app, tracker) = test_app();
    let world = app.world_mut();

    let root = world
        .spawn_scene(bsn! {
            #ReadyParent
            Name("ReadyParent")
            Children [
                #ReadyChild
                Name("ReadyChild")
            ]
        })
        .expect("nested generated-shape BSN must resolve")
        .id();

    let children = world
        .get::<Children>(root)
        .expect("root must carry Children")
        .clone();
    assert_eq!(children.len(), 1);
    let child = children[0];
    assert_eq!(
        world.get::<Name>(child).map(|n| n.as_str()),
        Some("ReadyChild")
    );

    let ready = tracker.lock().unwrap().clone();
    assert_eq!(ready.len(), 2, "Ready for child and root, got {ready:?}");
    assert_eq!(ready[0], child, "child Ready must precede root Ready");
    assert_eq!(ready[1], root, "root Ready fires last");
}

/// Stub loader producing an `Image` for `.stubimg` files, so the
/// queued case exercises a genuine async asset dependency without
/// needing an image-format feature in this build.
#[derive(TypePath, Default)]
struct StubImageLoader;

impl AssetLoader for StubImageLoader {
    type Asset = Image;
    type Error = std::io::Error;
    type Settings = ();

    async fn load(
        &self,
        _reader: &mut dyn Reader,
        _settings: &Self::Settings,
        _load_context: &mut LoadContext<'_>,
    ) -> Result<Self::Asset, Self::Error> {
        Ok(Image::default())
    }

    fn extensions(&self) -> &[&str] {
        &["stubimg"]
    }
}

/// Queued spawn with an async dependency: the scene goes through
/// the queued route (`queue_spawn_scene_list`), `Ready` fires for
/// the spawned entity, and the sprite image handle is verified to
/// resolve to an available `Image` (driving the app until the
/// async load lands; handle fields do not block spawn in 0.20.1,
/// so availability is checked explicitly instead of assumed).
#[test]
#[ignore = "Run explicitly with: cargo test -p examples-bevy-harness --test bsn_ready -- --ignored"]
fn queued_spawn_ready_after_async_image_loads() {
    let dir = Dir::default();
    let dir_clone = dir.clone();

    let mut app = App::new();
    app.register_asset_source(
        AssetSourceId::Default,
        AssetSourceBuilder::new(move || {
            Box::new(MemoryAssetReader {
                root: dir_clone.clone(),
            })
        }),
    );
    app.add_plugins((
        TaskPoolPlugin::default(),
        AssetPlugin::default(),
        ImagePlugin::default(),
        ScenePlugin,
    ));
    let tracker: ReadyTracker = Arc::new(Mutex::new(Vec::new()));
    app.add_observer(ready_observer(tracker.clone()));
    app.finish();
    app.cleanup();

    app.register_asset_loader(StubImageLoader);
    dir.insert_asset_text(Path::new("icon.stubimg"), "stub-image-bytes");

    app.world_mut().queue_spawn_scene_list(bsn_list! {
        #QueuedSprite
        Name("QueuedSprite")
        Sprite { image: "icon.stubimg", color: Color::srgba(1.0, 0.0, 0.0, 1.0) }
    });

    // Drive the app until the queued scene spawns, Ready fires,
    // and the async image load has landed in `Assets<Image>`.
    let mut available = false;
    for _ in 0..1000 {
        app.update();
        if tracker.lock().unwrap().len() != 1 {
            continue;
        }
        let world = app.world();
        let Some(entity) = entities_by_name(world).get("QueuedSprite").copied() else {
            continue;
        };
        let Some(sprite) = world.get::<Sprite>(entity) else {
            continue;
        };
        if world
            .resource::<Assets<Image>>()
            .get(&sprite.image)
            .is_some()
        {
            available = true;
            break;
        }
    }
    assert!(
        available,
        "queued sprite image must become available after async load"
    );

    let ready = tracker.lock().unwrap().clone();
    assert_eq!(ready.len(), 1, "queued scene must become Ready once");

    let world = app.world();
    let by_name = entities_by_name(world);
    let entity = by_name["QueuedSprite"];
    assert_eq!(ready[0], entity, "Ready must target the queued entity");

    let sprite = world
        .get::<Sprite>(entity)
        .expect("queued entity must carry Sprite");
    let server = world.resource::<AssetServer>();
    assert!(
        server.is_loaded(&sprite.image),
        "sprite image must be loaded once available"
    );
    let images = world.resource::<Assets<Image>>();
    assert!(
        images.get(&sprite.image).is_some(),
        "sprite image handle must resolve to an available Image"
    );
}
