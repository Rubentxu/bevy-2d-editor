//! TASK-225 (composable-studio C19) acceptance tests: World Studio and
//! procedural biomes.
//!
//! Covers the AC literally: determinism (hash ×2 + seed sensitivity),
//! Wang derivation with zero incompatible edges, cave guarantee,
//! Poisson minimum distance on valid cells, spline carving, overrides
//! surviving regeneration with the rest of the world deterministic,
//! stable terrain colliders with sensor-level contact (solid vs cave
//! hollow), portal A→B with asserted destination, Tiled/LDtk subset
//! roundtrips and typed errors. GUI surfaces are NOT_RUN in this slice
//! (see the `world_studio` module docs) — the exercised surfaces are
//! the pure core, the document state and the C02 recipe.
//!
//! Run: `CARGO_TARGET_DIR=$PWD/target bld rust cargo test -p editor-model --test world_studio`

use std::collections::BTreeSet;

use editor_model::document::{SceneDocument, Vec2};
use editor_model::geometry::ColliderPolygon;
use editor_model::ids::{AssetId, StableId};
use editor_model::physics::{
    AuthoredCollider, BakeOptions, ColliderRole, ColliderSource, CollisionFilter, LAYER_PLAYER,
    PhysicsMaterial, contact_between,
};
use editor_model::principal::Principal;
use editor_model::recipes::{DerivativeBinding, DerivativeId, RecipeRegistry};
use editor_model::tileset::{TileCoord, TileRef};
use editor_model::time::Timestamp;
use editor_model::world_studio::{
    BIOME_EMPTY, BIOME_WATER, LSystemParams, PlacementSource, Portal, SplineCarve, WorldGenParams,
    WorldRecipeExecutor, WorldRegion, WorldStudioError, WorldStudioState, adopt_regeneration,
    apply_portal_transition, diff_world_region, export_ldtk, export_tiled, generate, import_ldtk,
    import_tiled, is_solid_biome, lsystem_expand, poisson_disc, preview_regeneration,
    regenerate_from_state, terrain_colliders, wang_mask, world_recipe_definition,
};

fn params(seed: u64, width: u32, height: u32) -> WorldGenParams {
    WorldGenParams::new(seed, width, height)
}

/// AC: same seed + version + params ⇒ identical world and hash;
/// a different seed changes the world.
#[test]
fn determinism_hash_twice_and_seed_sensitivity() {
    let p = params(42, 48, 32);
    let a = generate(&p).unwrap();
    let b = generate(&p).unwrap();
    assert_eq!(a, b, "same seed/params must generate equal worlds");
    assert_eq!(a.world_hash(), b.world_hash());
    assert_eq!(a.manifest.world_hash, a.world_hash());
    assert_eq!(a.manifest.seed, Some(42));
    assert_eq!(a.manifest.generator_version, 1);
    assert_eq!(a.to_canonical_json(), b.to_canonical_json());

    let other = generate(&params(43, 48, 32)).unwrap();
    assert_ne!(
        a.world_hash(),
        other.world_hash(),
        "seed sensitivity: a different seed must change the world"
    );
}

/// AC: Wang derivation has zero incompatible shared edges, on several
/// seeds. Edge bits come from the tile indices themselves
/// (`local_index % 16`): east of a cell must equal west of its right
/// neighbour, north must equal south of the cell above.
#[test]
fn wang_zero_incompatible_edges_several_seeds() {
    for seed in [1u64, 2, 3, 7, 42] {
        let world = generate(&params(seed, 40, 28)).unwrap();
        let at = |x: i32, y: i32| world.value_at(x, y);
        let mask_of = |x: i32, y: i32| -> Option<u32> {
            let tile = world
                .tile_layer
                .get_tile(&editor_model::tileset::TileCoord::new(x, y))?;
            Some(tile.local_index % 16)
        };
        // Derivation agrees with wang_mask over the effective grid.
        for y in 0..28i32 {
            for x in 0..40i32 {
                if world.value_at(x, y) == BIOME_EMPTY {
                    continue;
                }
                assert_eq!(
                    mask_of(x, y),
                    Some(wang_mask(&at, x, y)),
                    "seed {seed} cell ({x},{y})"
                );
            }
        }
        let mut checked = 0u32;
        for y in 0..28i32 {
            for x in 0..40i32 {
                if let (Some(m), Some(east)) = (mask_of(x, y), mask_of(x + 1, y)) {
                    assert_eq!(
                        m & 2 != 0,
                        east & 8 != 0,
                        "seed {seed}: horizontal edge ({x},{y})-({},{y})",
                        x + 1
                    );
                    checked += 1;
                }
                if let (Some(m), Some(south)) = (mask_of(x, y), mask_of(x, y + 1)) {
                    assert_eq!(
                        m & 4 != 0,
                        south & 1 != 0,
                        "seed {seed}: vertical edge ({x},{y})-({x},{})",
                        y + 1
                    );
                    checked += 1;
                }
            }
        }
        assert!(
            checked > 100,
            "seed {seed}: too few edges checked ({checked})"
        );
    }
}

/// AC/declarados: caves carve interior pockets while solid ground
/// survives; with cave steps disabled there are no interior pockets.
fn interior_empty(world: &editor_model::world_studio::GeneratedWorld) -> Option<(i32, i32)> {
    let (w, h) = (world.manifest.width as i32, world.manifest.height as i32);
    for y in 0..h {
        for x in 0..w {
            if world.value_at(x, y) == BIOME_EMPTY
                && (0..y).any(|yy| is_solid_biome(world.value_at(x, yy)))
            {
                return Some((x, y));
            }
        }
    }
    None
}

#[test]
fn caves_carve_interior_pockets_and_keep_solid() {
    for seed in [3u64, 7, 11] {
        let world = generate(&params(seed, 64, 40)).unwrap();
        let solid = world
            .int_grid
            .values
            .values()
            .filter(|c| is_solid_biome(c.value))
            .count();
        assert!(
            solid > 100,
            "seed {seed}: solid ground must survive ({solid})"
        );
        assert!(
            interior_empty(&world).is_some(),
            "seed {seed}: caves must carve at least one interior pocket"
        );
    }
    // Steps disabled: pure heightmap has no interior empties.
    let mut p = params(7, 64, 40);
    p.cave_steps = 0;
    let world = generate(&p).unwrap();
    assert!(
        interior_empty(&world).is_none(),
        "without cave steps no cell may be empty below solid ground"
    );
}

/// AC: Poisson scatter honours the minimum distance (on the emitted
/// cells) and lands only on valid surface cells.
#[test]
fn poisson_min_distance_and_valid_area() {
    let world = generate(&params(9, 64, 40)).unwrap();
    let props: Vec<&editor_model::world_studio::PrefabPlacement> = world
        .objects
        .iter()
        .filter(|o| o.source == PlacementSource::Poisson)
        .collect();
    assert!(
        props.len() >= 3,
        "scatter must place several props, got {}",
        props.len()
    );
    let centre = |c: (i32, i32)| (c.0 as f64 + 0.5, c.1 as f64 + 0.5);
    for o in &props {
        let (x, y) = o.cell;
        assert!(
            is_solid_biome(world.value_at(x, y)),
            "prop on solid surface"
        );
        assert!(
            !is_solid_biome(world.value_at(x, y - 1)),
            "prop cell must be a surface cell"
        );
    }
    for i in 0..props.len() {
        for j in (i + 1)..props.len() {
            let a = centre(props[i].cell);
            let b = centre(props[j].cell);
            let d = ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
            assert!(d >= 2.5 - 1e-6, "props {i}/{j} too close: {d} < 2.5");
        }
    }

    // Direct generator contract on a synthetic valid set.
    let valid: BTreeSet<(i32, i32)> = (0..20).map(|x| (x, 5)).collect();
    let cells = poisson_disc(&valid, 20.0, 10.0, 3.0, 50, 5);
    assert!(
        cells.len() >= 3,
        "line scatter should fit several points: {cells:?}"
    );
    for &c in &cells {
        assert!(valid.contains(&c), "point {c:?} must be valid");
    }
    for i in 0..cells.len() {
        for j in (i + 1)..cells.len() {
            let a = centre(cells[i]);
            let b = centre(cells[j]);
            let d = ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
            assert!(d >= 3.0 - 1e-6, "direct points too close: {d}");
        }
    }
}

/// AC: the carved spline cells exist (control points land on the
/// carved value, and the centreline between them is carved too).
#[test]
fn spline_carve_cells_exist() {
    let mut p = params(5, 48, 32);
    p.cave_steps = 0;
    p.max_props = 0;
    let control = [
        Vec2::new(4.5, 20.5),
        Vec2::new(16.5, 14.5),
        Vec2::new(30.5, 22.5),
        Vec2::new(44.5, 16.5),
    ];
    p.spline_carves = vec![SplineCarve {
        points: control.to_vec(),
        radius: 1,
        value: BIOME_WATER,
        closed: false,
    }];
    let world = generate(&p).unwrap();
    for point in &control {
        let cell = (point.x.floor() as i32, point.y.floor() as i32);
        assert_eq!(
            world.value_at(cell.0, cell.1),
            BIOME_WATER,
            "control cell {cell:?} must be carved to water"
        );
    }
    // Midpoint of the first straight-ish run is on the centreline.
    let mid = (
        (control[0].x + control[1].x) * 0.5,
        (control[0].y + control[1].y) * 0.5,
    );
    let near = (mid.0.floor() as i32, mid.1.floor() as i32);
    let stamped = [(0i32, 0i32), (1, 0), (-1, 0), (0, 1), (0, -1)]
        .iter()
        .any(|&(dx, dy)| world.value_at(near.0 + dx, near.1 + dy) == BIOME_WATER);
    assert!(stamped, "centreline near {near:?} must be carved");
}

/// AC: an override survives regeneration; the rest of the world stays
/// exactly the deterministic generation; clearing restores the cell.
#[test]
fn overrides_survive_regeneration() {
    let mut state = WorldStudioState {
        params: Some(params(42, 40, 24)),
        ..Default::default()
    };
    let base = regenerate_from_state(&state).unwrap();

    let cell = (10, 20);
    let original = base.value_at(cell.0, cell.1);
    let hand_value = if original == BIOME_WATER {
        BIOME_EMPTY
    } else {
        BIOME_WATER
    };
    state
        .paint_override(
            cell,
            hand_value,
            Principal::User,
            Timestamp(1234),
            "hand-dug pond".to_string(),
        )
        .unwrap();
    // Provenance is recorded with the edit.
    let ov = state.override_at(cell).unwrap();
    assert_eq!(ov.author, Principal::User);
    assert_eq!(ov.at, Timestamp(1234));
    assert_eq!(ov.reason, "hand-dug pond");

    let regenerated = regenerate_from_state(&state).unwrap();
    assert_eq!(
        regenerated.value_at(cell.0, cell.1),
        hand_value,
        "the hand edit must survive regeneration"
    );
    // Every other cell is exactly the fresh deterministic generation...
    for y in 0..24i32 {
        for x in 0..40i32 {
            if (x, y) == cell {
                continue;
            }
            assert_eq!(
                regenerated.value_at(x, y),
                base.value_at(x, y),
                "cell ({x},{y}) must stay deterministic"
            );
        }
    }
    // ...and so are objects and portals (overrides move cells only).
    assert_eq!(regenerated.objects, base.objects);
    assert_eq!(regenerated.portals, base.portals);

    // The declared policy's other half: clearing is explicit.
    let removed = state.clear_override(cell).unwrap();
    assert_eq!(removed.author, Principal::User);
    let restored = regenerate_from_state(&state).unwrap();
    assert_eq!(restored.value_at(cell.0, cell.1), original);
    assert_eq!(restored, base);
}

/// AC: terrain colliders are stable across bakes (ids + hashes), their
/// total area equals the solid cell count, and sensor-level contact
/// registers on solid ground but not inside a cave hollow.
#[test]
fn terrain_colliders_stable_and_sensor_contact() {
    let world = generate(&params(7, 48, 32)).unwrap();
    let a = terrain_colliders(&world, 1.0).unwrap();
    let b = terrain_colliders(&world, 1.0).unwrap();
    assert!(!a.is_empty(), "terrain must bake colliders");
    assert_eq!(a.len(), b.len());
    for (x, y) in a.iter().zip(b.iter()) {
        assert_eq!(x.id, y.id);
        assert_eq!(x.bake_hash, y.bake_hash, "bake must be stable");
        x.validate().unwrap();
    }
    let solid_cells = world
        .int_grid
        .values
        .values()
        .filter(|c| is_solid_biome(c.value))
        .count() as f32;
    let area: f32 = a.iter().map(|c| c.area()).sum();
    assert!(
        (area - solid_cells).abs() < 1e-3,
        "collider area {area} must equal solid cells {solid_cells}"
    );

    let height = world.manifest.height as f32;
    let body_at = |cell: (i32, i32), id: &str| {
        // Cell centre in y-up collider space (cell_size = 1).
        let cx = cell.0 as f32 + 0.5;
        let cy = (height - 1.0 - cell.1 as f32) + 0.5;
        let half = 0.2;
        AuthoredCollider::bake(
            StableId::new(id),
            None,
            ColliderRole::Solid,
            PhysicsMaterial::default(),
            CollisionFilter::permissive(LAYER_PLAYER).unwrap(),
            ColliderSource::Polygon(ColliderPolygon {
                points: vec![
                    Vec2::new(cx - half, cy - half),
                    Vec2::new(cx + half, cy - half),
                    Vec2::new(cx + half, cy + half),
                    Vec2::new(cx - half, cy + half),
                ],
            }),
            BakeOptions::default(),
        )
        .unwrap()
    };

    // A solid ground cell: contact registers.
    let solid_cell = world
        .int_grid
        .values
        .values()
        .find(|c| is_solid_biome(c.value))
        .map(|c| (c.x, c.y))
        .unwrap();
    let body = body_at(solid_cell, "probe-solid");
    assert!(
        a.iter().any(|t| contact_between(&body, t).is_some()),
        "a body on solid ground must register contact"
    );

    // A cave hollow (interior empty): no contact anywhere.
    let hollow = interior_empty(&world).expect("seed 7 world has a cave hollow");
    let ghost = body_at(hollow, "probe-hollow");
    assert!(
        a.iter().all(|t| contact_between(&ghost, t).is_none()),
        "a body inside a cave hollow must not touch terrain"
    );
}

/// AC: entering portal A lands the actor at the typed destination in
/// region B (and back, when bidirectional).
#[test]
fn portal_transition_lands_at_destination() {
    let mut p = params(11, 32, 24);
    p.portals = vec![Portal {
        id: "gate_a".to_string(),
        source_region: "overworld".to_string(),
        target_region: "cave".to_string(),
        source_cell: (5, 10),
        target_cell: (20, 3),
        bidirectional: true,
    }];
    let world = generate(&p).unwrap();

    let hop = apply_portal_transition(&world.portals, "overworld", (5, 10))
        .expect("standing on the source must hop");
    assert_eq!(hop.portal_id, "gate_a");
    assert_eq!(hop.region, "cave");
    assert_eq!(
        hop.cell,
        (20, 3),
        "destination cell must be the typed target"
    );

    let back = apply_portal_transition(&world.portals, "cave", (20, 3))
        .expect("bidirectional target must hop back");
    assert_eq!(back.region, "overworld");
    assert_eq!(back.cell, (5, 10));

    assert!(apply_portal_transition(&world.portals, "overworld", (0, 0)).is_none());
    assert!(apply_portal_transition(&world.portals, "cave", (5, 10)).is_none());
}

/// L-system minimum viable: exact one-step expansion, and vegetation
/// endpoints become placements inside the world on non-solid cells.
#[test]
fn lsystem_grows_vegetation() {
    assert_eq!(lsystem_expand(0), "F");
    assert_eq!(lsystem_expand(1), "FF+[+F-F-F]-[-F+F+F]");

    let mut p = params(13, 32, 32);
    p.max_props = 0;
    p.cave_steps = 0;
    p.lsystem = Some(LSystemParams {
        iterations: 3,
        angle_deg: 25.0,
        step: 1.0,
        base: (16, 28),
    });
    let world = generate(&p).unwrap();
    let trees: Vec<_> = world
        .objects
        .iter()
        .filter(|o| o.source == PlacementSource::LSystem)
        .collect();
    assert!(!trees.is_empty(), "the tree must grow placements");
    for t in &trees {
        assert_eq!(t.prefab_id, "vegetation.tree");
        assert!(!is_solid_biome(world.value_at(t.cell.0, t.cell.1)));
    }
}

/// AC: Tiled subset roundtrip — import → export → import is equal.
#[test]
fn roundtrip_tiled_subset() {
    let fixture = r#"{
        "type": "map", "tiledversion": "1.10.0",
        "width": 6, "height": 4, "tilewidth": 16, "tileheight": 16,
        "infinite": false,
        "layers": [
            {"type": "tilelayer", "name": "Ground", "width": 6, "height": 4,
             "data": [1,1,2,0,3,3, 1,0,2,2,0,3, 4,4,0,2,2,3, 0,4,4,4,0,1]},
            {"type": "objectgroup", "name": "Objects", "objects": [
                {"id": 1, "type": "tree", "x": 32, "y": 16, "width": 16, "height": 16},
                {"id": 2, "type": "portal", "x": 80, "y": 48, "width": 16, "height": 16,
                 "properties": [
                    {"name": "region", "type": "string", "value": "main"},
                    {"name": "target_region", "type": "string", "value": "cave"},
                    {"name": "target_x", "type": "int", "value": 3},
                    {"name": "target_y", "type": "int", "value": 2},
                    {"name": "bidirectional", "type": "bool", "value": true}
                 ]}
            ]}
        ],
        "tilesets": [{"firstgid": 1, "name": "world_tileset"}]
    }"#;
    let first = import_tiled(fixture).unwrap();
    assert_eq!(first.objects.len(), 1);
    assert_eq!(first.objects[0].prefab_id, "tree");
    assert_eq!(first.objects[0].cell, (2, 1));
    assert_eq!(first.portals.len(), 1);
    assert_eq!(first.portals[0].target_region, "cave");
    assert_eq!(first.portals[0].target_cell, (3, 2));
    assert_eq!(first.tile_layer.tile_count(), 18);

    let exported = export_tiled(&first).unwrap();
    let second = import_tiled(&exported).unwrap();
    assert_eq!(first, second, "Tiled roundtrip must preserve the model");
    assert_eq!(first.world_hash(), second.world_hash());
}

/// TASK-696 helpers: a 4x2 Tiled map whose layers are `tilelayer`s
/// only (row-major gids, firstgid 1 ⇒ local index = gid - 1).
fn tiled_map_with_tile_layers(layers: &[(&str, [u32; 8])]) -> String {
    let layer_values: Vec<serde_json::Value> = layers
        .iter()
        .map(|(name, data)| {
            serde_json::json!({
                "type": "tilelayer", "name": name,
                "width": 4, "height": 2, "data": data,
            })
        })
        .collect();
    serde_json::json!({
        "type": "map", "width": 4, "height": 2,
        "tilewidth": 16, "tileheight": 16, "infinite": false,
        "layers": layer_values,
        "tilesets": [{"firstgid": 1, "name": "world_tileset"}],
    })
    .to_string()
}

fn tile_local(world: &editor_model::world_studio::GeneratedWorld, x: i32, y: i32) -> Option<u32> {
    world
        .tile_layer
        .get_tile(&editor_model::tileset::TileCoord::new(x, y))
        .map(|t| t.local_index)
}

/// TASK-696 AC1/AC2: a second tile layer painting a *different*
/// tile over an occupied cell is not representable in the single
/// tile layer of the model. Import must fail with an explicit
/// `UnsupportedFormat` naming the offending layer and cell — in
/// either order — instead of silently keeping whichever layer
/// happened to be painted last.
#[test]
fn overlapping_tile_layers_rejected_in_both_orders() {
    let ground = [1, 0, 0, 0, 0, 0, 0, 0];
    let overlay = [2, 0, 0, 0, 0, 0, 0, 0];

    let ab = import_tiled(&tiled_map_with_tile_layers(&[
        ("Ground", ground),
        ("Overlay", overlay),
    ]));
    match ab {
        Err(WorldStudioError::UnsupportedFormat(msg)) => {
            assert!(msg.contains("Overlay"), "msg must name the layer: {msg}");
            assert!(msg.contains("(0, 0)"), "msg must name the cell: {msg}");
        }
        other => panic!("Ground→Overlay overlap must be UnsupportedFormat, got {other:?}"),
    }

    let ba = import_tiled(&tiled_map_with_tile_layers(&[
        ("Overlay", overlay),
        ("Ground", ground),
    ]));
    match ba {
        Err(WorldStudioError::UnsupportedFormat(msg)) => {
            assert!(msg.contains("Ground"), "msg must name the layer: {msg}");
            assert!(msg.contains("(0, 0)"), "msg must name the cell: {msg}");
        }
        other => panic!("Overlay→Ground overlap must be UnsupportedFormat, got {other:?}"),
    }

    // A conflict with any earlier layer (not only the first) fails,
    // even when the preceding pair is disjoint and representable.
    let deco = [0, 2, 0, 0, 0, 0, 0, 0];
    let top = [3, 0, 0, 0, 0, 0, 0, 0];
    let abc = import_tiled(&tiled_map_with_tile_layers(&[
        ("Ground", ground),
        ("Deco", deco),
        ("Top", top),
    ]));
    match abc {
        Err(WorldStudioError::UnsupportedFormat(msg)) => {
            assert!(msg.contains("Top"), "msg must name the layer: {msg}");
        }
        other => panic!("third-layer conflict must be UnsupportedFormat, got {other:?}"),
    }
}

/// TASK-696 AC2: disjoint tile layers carry no competing cells, so
/// they flatten into the single tile layer without loss — in
/// either order, with every cell of both layers preserved.
#[test]
fn disjoint_tile_layers_merge_losslessly_in_both_orders() {
    let ground = [1, 0, 0, 0, 0, 0, 3, 0];
    let deco = [0, 2, 0, 0, 0, 0, 0, 4];

    let ab = import_tiled(&tiled_map_with_tile_layers(&[
        ("Ground", ground),
        ("Deco", deco),
    ]))
    .unwrap();
    assert_eq!(ab.tile_layer.tile_count(), 4);
    assert_eq!(tile_local(&ab, 0, 0), Some(0));
    assert_eq!(tile_local(&ab, 1, 0), Some(1));
    assert_eq!(tile_local(&ab, 2, 1), Some(2));
    assert_eq!(tile_local(&ab, 3, 1), Some(3));
    assert_eq!(tile_local(&ab, 3, 0), None);
    assert_eq!(tile_local(&ab, 0, 1), None);

    let ba = import_tiled(&tiled_map_with_tile_layers(&[
        ("Deco", deco),
        ("Ground", ground),
    ]))
    .unwrap();
    assert_eq!(ab, ba, "disjoint layers must not depend on order");
    assert_eq!(ab.world_hash(), ba.world_hash());
}

/// TASK-696 AC2/AC3: the single-valid-layer map keeps importing
/// with its cells untouched, and representable extra layers (an
/// all-empty layer, or an overlap painting the identical tile)
/// flatten without changing any cell. No multi-layer model is
/// introduced for this.
#[test]
fn single_tile_layer_and_representable_overlaps_preserved() {
    let ground = [1, 0, 0, 0, 0, 0, 3, 0];
    let single = import_tiled(&tiled_map_with_tile_layers(&[("Ground", ground)])).unwrap();
    assert_eq!(single.tile_layer.tile_count(), 2);
    assert_eq!(tile_local(&single, 0, 0), Some(0));
    assert_eq!(tile_local(&single, 2, 1), Some(2));

    let empty = [0, 0, 0, 0, 0, 0, 0, 0];
    let with_empty = import_tiled(&tiled_map_with_tile_layers(&[
        ("Ground", ground),
        ("Empty", empty),
    ]))
    .unwrap();
    assert_eq!(
        with_empty, single,
        "an all-empty second layer must change nothing"
    );

    let same_tile = [1, 0, 0, 0, 0, 0, 3, 0];
    let with_same = import_tiled(&tiled_map_with_tile_layers(&[
        ("Ground", ground),
        ("SameTiles", same_tile),
    ]))
    .unwrap();
    assert_eq!(with_same.tile_layer.tile_count(), 2);
    assert_eq!(tile_local(&with_same, 0, 0), Some(0));
    assert_eq!(tile_local(&with_same, 2, 1), Some(2));
}

/// TASK-719 helper: a 4x2 Tiled map with a caller-chosen `firstgid`
/// and raw `u64` cell values, so out-of-`u32` gids (which a `u32`
/// fixture array cannot even spell) reach the importer verbatim.
fn tiled_map_raw_gids(firstgid: u64, data: [u64; 8]) -> String {
    serde_json::json!({
        "type": "map", "width": 4, "height": 2,
        "tilewidth": 16, "tileheight": 16, "infinite": false,
        "layers": [{
            "type": "tilelayer", "name": "Ground",
            "width": 4, "height": 2, "data": data,
        }],
        "tilesets": [{"firstgid": firstgid, "name": "world_tileset"}],
    })
    .to_string()
}

/// TASK-719 AC1/AC3 (invalid corpus): a raw gid outside the `u32`
/// range must be rejected by range validation *before* the
/// flipped-flag mask or the `firstgid` subtraction ever see it.
/// The old `(gid as u32)` cast truncated 4_294_967_297 to 1 and
/// silently imported it as local index 0.
#[test]
fn tiled_gid_out_of_u32_range_rejected_before_flags_and_firstgid() {
    // 2^32 + 1: truncates to gid 1 (local 0) under the old cast.
    let wrapped = import_tiled(&tiled_map_raw_gids(1, [4_294_967_297, 0, 0, 0, 0, 0, 0, 0]));
    match wrapped {
        Err(WorldStudioError::Parse(msg)) => {
            assert!(msg.contains("4294967297"), "must name the raw gid: {msg}");
            assert!(msg.contains("u32"), "must name the u32 range: {msg}");
        }
        other => panic!("out-of-u32 gid must be a Parse range error, got {other:?}"),
    }

    // Exactly 2^32: truncates to gid 0 (the empty cell) under the
    // old cast, losing a painted cell without any error.
    let at_limit = import_tiled(&tiled_map_raw_gids(1, [4_294_967_296, 0, 0, 0, 0, 0, 0, 0]));
    match at_limit {
        Err(WorldStudioError::Parse(msg)) => {
            assert!(msg.contains("4294967296"), "must name the raw gid: {msg}");
            assert!(msg.contains("u32"), "must name the u32 range: {msg}");
        }
        other => panic!("2^32 gid must be a Parse range error, got {other:?}"),
    }

    // A flipped flag bit *and* an out-of-range bit (0x1_8000_0000):
    // range validation runs first, so this is the Parse range
    // error, not the UnsupportedFormat flipped-flags error.
    let flipped_and_wide =
        import_tiled(&tiled_map_raw_gids(1, [0x1_8000_0000, 0, 0, 0, 0, 0, 0, 0]));
    match flipped_and_wide {
        Err(WorldStudioError::Parse(msg)) => {
            assert!(
                msg.contains("u32"),
                "range must be checked before flags: {msg}"
            );
        }
        other => panic!("wide flipped gid must fail on range first, got {other:?}"),
    }

    // u64::MAX is out of range too, never a wrap to a valid tile.
    let max = import_tiled(&tiled_map_raw_gids(1, [u64::MAX, 0, 0, 0, 0, 0, 0, 0]));
    assert!(
        matches!(max, Err(WorldStudioError::Parse(_))),
        "u64::MAX gid must be a Parse range error, got {max:?}"
    );
}

/// TASK-719 AC1/AC3 (representable corpus): gid 0 is the empty
/// cell, `gid == firstgid` is local index 0, larger in-range gids
/// shift by `firstgid`, and the largest flag-free in-range gid
/// still imports. Existing error semantics for in-range values
/// (below-firstgid Parse, flipped-flag UnsupportedFormat) are
/// preserved verbatim.
#[test]
fn tiled_gid_representable_corpus_and_preserved_errors() {
    // Empty cells paint nothing; firstgid 1 ⇒ gid 1 is local 0.
    let basic = import_tiled(&tiled_map_raw_gids(1, [0, 1, 2, 0, 0, 0, 0, 0])).unwrap();
    assert_eq!(basic.tile_layer.tile_count(), 2);
    assert_eq!(tile_local(&basic, 0, 0), None, "gid 0 must stay empty");
    assert_eq!(tile_local(&basic, 1, 0), Some(0));
    assert_eq!(tile_local(&basic, 2, 0), Some(1));

    // A non-1 firstgid shifts the local index: gid == firstgid is
    // local 0, gid == firstgid + 2 is local 2.
    let shifted = import_tiled(&tiled_map_raw_gids(5, [5, 7, 0, 0, 0, 0, 0, 0])).unwrap();
    assert_eq!(tile_local(&shifted, 0, 0), Some(0));
    assert_eq!(tile_local(&shifted, 1, 0), Some(2));

    // The largest flag-free gid (0x1FFF_FFFF) maps to the largest
    // representable local index under firstgid 1.
    let top = import_tiled(&tiled_map_raw_gids(1, [0x1FFF_FFFF, 0, 0, 0, 0, 0, 0, 0])).unwrap();
    assert_eq!(tile_local(&top, 0, 0), Some(0x1FFF_FFFE));

    // Below firstgid (but nonzero) keeps the existing Parse error.
    let below = import_tiled(&tiled_map_raw_gids(5, [4, 0, 0, 0, 0, 0, 0, 0]));
    match below {
        Err(WorldStudioError::Parse(msg)) => {
            assert!(msg.contains("gid 4 below tileset firstgid 5"), "got: {msg}");
        }
        other => panic!("below-firstgid gid must keep its Parse error, got {other:?}"),
    }

    // An in-range flipped gid keeps the existing
    // UnsupportedFormat error.
    let flipped = import_tiled(&tiled_map_raw_gids(1, [0x8000_0001, 0, 0, 0, 0, 0, 0, 0]));
    assert!(
        matches!(flipped, Err(WorldStudioError::UnsupportedFormat(_))),
        "in-range flipped gid must keep UnsupportedFormat, got {flipped:?}"
    );
}

/// TASK-719 AC1 (export side of the same boundary): a tile whose
/// local index is `u32::MAX` has no Tiled gid under firstgid 1 —
/// `local_index + 1` must fail typed instead of wrapping to gid 0
/// (the empty cell) or panicking on overflow.
#[test]
fn tiled_export_rejects_local_index_without_gid() {
    let mut world = import_tiled(&tiled_map_with_tile_layers(&[(
        "Ground",
        [1, 0, 0, 0, 0, 0, 0, 0],
    )]))
    .unwrap();
    world.tile_layer.paint_tile(
        TileCoord::new(1, 0),
        TileRef {
            tileset_id: "world_tileset".to_string(),
            local_index: u32::MAX,
        },
    );
    match export_tiled(&world) {
        Err(WorldStudioError::UnsupportedFormat(msg)) => {
            assert!(msg.contains("(1, 0)"), "msg must name the cell: {msg}");
        }
        other => panic!("unrepresentable local index must be UnsupportedFormat, got {other:?}"),
    }
}

/// TASK-719 AC2: the minimal typed boundary distinguishes a
/// global gid from a local tile index. Range validation happens
/// in `TiledGid::from_raw`; the `firstgid` shift and its overflow
/// are checked conversions in both directions. `TileRef`'s wire
/// (`local_index: u32`) is untouched — no ID migration.
#[test]
fn tiled_gid_and_local_index_are_distinct_checked_types() {
    use editor_model::world_studio::{LocalTileIndex, TiledGid};

    // Range: 2^32 + 1 never becomes a gid.
    assert!(matches!(
        TiledGid::from_raw(4_294_967_297),
        Err(WorldStudioError::Parse(_))
    ));
    assert_eq!(TiledGid::from_raw(u32::MAX as u64).unwrap().get(), u32::MAX);

    // Gid 0 is empty and has no local index under any firstgid.
    assert_eq!(TiledGid::EMPTY.local_index(1), Ok(None));
    assert!(TiledGid::EMPTY.is_empty());

    // gid == firstgid is local 0; the shift is checked below it.
    assert_eq!(
        TiledGid::from_raw(5).unwrap().local_index(5),
        Ok(Some(LocalTileIndex::new(0)))
    );
    assert_eq!(
        TiledGid::from_raw(7).unwrap().local_index(5),
        Ok(Some(LocalTileIndex::new(2)))
    );
    assert!(matches!(
        TiledGid::from_raw(4).unwrap().local_index(5),
        Err(WorldStudioError::Parse(_))
    ));

    // The reverse shift checks its overflow instead of wrapping.
    assert_eq!(
        LocalTileIndex::new(0).to_tiled_gid(1).unwrap(),
        TiledGid::from_raw(1).unwrap()
    );
    assert!(matches!(
        LocalTileIndex::new(u32::MAX).to_tiled_gid(1),
        Err(WorldStudioError::UnsupportedFormat(_))
    ));
    assert_eq!(
        LocalTileIndex::new(u32::MAX - 1)
            .to_tiled_gid(1)
            .unwrap()
            .get(),
        u32::MAX
    );
}

/// AC: LDtk subset roundtrip — import → export → import is equal,
/// including the preserved AutoLayer rule definitions.
#[test]
fn roundtrip_ldtk_subset() {
    let fixture = serde_json::json!({
        "ldtkVersion": "1.5.0",
        "worlds": [{
            "identifier": "World",
            "levels": [{
                "identifier": "Level_1", "uid": 0,
                "worldX": 0, "worldY": 0, "pxWid": 96, "pxHei": 64,
                "__neighbours": [],
                "layerInstances": [
                    {"__type": "IntGrid", "identifier": "Biomes",
                     "cx": 6, "cy": 4, "gridSize": 16,
                     "intGrid": [
                        {"coord": [0, 3], "v": 1}, {"coord": [1, 3], "v": 1},
                        {"coord": [2, 3], "v": 3}, {"coord": [3, 2], "v": 3},
                        {"coord": [4, 3], "v": 1}
                     ],
                     "intGridDef": {"identifier": "Biomes", "values": [
                        {"value": 1, "identifier": "grass"},
                        {"value": 3, "identifier": "stone"}
                     ]}},
                    {"__type": "AutoLayer", "identifier": "AutoBiomes",
                     "cx": 6, "cy": 4, "gridSize": 16,
                     "autoRuleDef": [
                        {"pattern": [-1,-1,-1,-1,1,-1,-1,-1,-1], "tileIds": [7, 8], "chance": 0.5}
                     ], "autoLayerTiles": []},
                    {"__type": "Entities", "identifier": "Entities",
                     "cx": 6, "cy": 4, "gridSize": 16,
                     "entityInstances": [
                        {"__identifier": "PlayerSpawn", "entityId": 0,
                         "gridX": 2, "gridY": 1, "px": [32, 16], "fieldInstances": []},
                        {"__identifier": "Portal", "entityId": 1,
                         "gridX": 4, "gridY": 2, "px": [64, 32],
                         "fieldInstances": [
                            {"__identifier": "region", "__type": "F_String", "__value": "Level_1"},
                            {"__identifier": "target_region", "__type": "F_String", "__value": "Cave"},
                            {"__identifier": "target_x", "__type": "F_Int", "__value": 1},
                            {"__identifier": "target_y", "__type": "F_Int", "__value": 1},
                            {"__identifier": "bidirectional", "__type": "F_Bool", "__value": false}
                         ]}
                     ]}
                ]
            }]
        }]
    })
    .to_string();
    let first = import_ldtk(&fixture).unwrap();
    assert_eq!(first.level_id, "Level_1");
    assert_eq!(first.value_at(2, 3), 3);
    assert_eq!(
        first.int_grid.get_cell(0, 3).unwrap().identifier.as_deref(),
        Some("grass")
    );
    assert_eq!(first.objects.len(), 1);
    assert_eq!(first.objects[0].prefab_id, "PlayerSpawn");
    assert_eq!(first.portals.len(), 1);
    assert_eq!(first.portals[0].source_region, "Level_1");
    assert_eq!(first.auto_rules.len(), 1);
    assert_eq!(first.auto_rules[0].tile_ids, vec![7, 8]);
    // Wang tiles derive from the imported IntGrid.
    assert_eq!(first.tile_layer.tile_count(), 5);

    let exported = export_ldtk(&first).unwrap();
    let second = import_ldtk(&exported).unwrap();
    assert_eq!(first, second, "LDtk roundtrip must preserve the model");
    assert_eq!(first.world_hash(), second.world_hash());
}

/// AC: typed errors — missing seed, out-of-range params, formats and
/// features outside the declared subsets. Nothing fails silently.
#[test]
fn typed_errors() {
    // Missing seed (hand-built params bypassing the constructor).
    let mut no_seed = params(1, 16, 16);
    no_seed.seed = None;
    assert!(matches!(
        generate(&no_seed),
        Err(WorldStudioError::MissingSeed)
    ));

    // Out-of-range parameters.
    let mut bad_width = params(1, 16, 16);
    bad_width.width = 3;
    assert!(matches!(
        generate(&bad_width),
        Err(WorldStudioError::InvalidParam(_))
    ));
    let mut bad_dist = params(1, 16, 16);
    bad_dist.prop_min_dist = 0.5;
    assert!(matches!(
        generate(&bad_dist),
        Err(WorldStudioError::InvalidParam(_))
    ));
    let mut bad_cave = params(1, 16, 16);
    bad_cave.cave_fill_prob = 1.5;
    assert!(matches!(
        generate(&bad_cave),
        Err(WorldStudioError::InvalidParam(_))
    ));

    // TMX/XML is outside the Tiled subset.
    assert!(matches!(
        import_tiled("<?xml version=\"1.0\"?><map width=\"6\"/>"),
        Err(WorldStudioError::UnsupportedFormat(_))
    ));
    // Encoded (non-array) Tiled data is outside the subset.
    let encoded = r#"{"type":"map","width":2,"height":2,"tilewidth":16,"tileheight":16,
        "layers":[{"type":"tilelayer","name":"G","width":2,"height":2,"data":"AA=="}],
        "tilesets":[{"firstgid":1,"name":"world_tileset"}]}"#;
    assert!(matches!(
        import_tiled(encoded),
        Err(WorldStudioError::UnsupportedFormat(_))
    ));
    // Malformed JSON is a parse error, not a panic.
    assert!(matches!(
        import_tiled("{not json"),
        Err(WorldStudioError::Parse(_))
    ));
    assert!(matches!(
        import_ldtk("{\"ldtkVersion\":\"2.0.0\",\"worlds\":[]}"),
        Err(WorldStudioError::UnsupportedFormat(_))
    ));

    // Unrepresentable exports fail typed instead of dropping content.
    let generated = generate(&params(4, 24, 16)).unwrap();
    assert!(matches!(
        export_tiled(&generated),
        Err(WorldStudioError::UnsupportedFormat(_))
    ));
    assert!(matches!(
        export_ldtk(&generated),
        Err(WorldStudioError::UnsupportedFormat(_))
    ));
    assert!(matches!(
        terrain_colliders(&generated, 0.0),
        Err(WorldStudioError::InvalidParam(_))
    ));

    // Overrides outside the grid / regenerate without parameters.
    let mut state = WorldStudioState::default();
    assert!(matches!(
        regenerate_from_state(&state),
        Err(WorldStudioError::InvalidState(_))
    ));
    state.params = Some(params(1, 16, 16));
    assert!(
        state
            .paint_override((99, 0), 3, Principal::User, Timestamp(1), "x")
            .is_err()
    );
}

/// C02 candidate publication: the world recipe publishes canonical
/// bytes atomically; a missing-seed derivative fails without touching
/// the published artifact of its neighbour.
#[test]
fn recipe_candidate_publication() {
    let mut reg = RecipeRegistry::new();
    reg.register_recipe(world_recipe_definition()).unwrap();
    let good_params = params(21, 24, 16);
    let bad_params = {
        let mut p = params(21, 24, 16);
        p.seed = None;
        p
    };
    reg.set_source(AssetId::new("params.json"), b"{}".to_vec());
    let good = DerivativeId::new("world-good");
    let bad = DerivativeId::new("world-bad");
    reg.register_derivative(DerivativeBinding {
        id: good.clone(),
        recipe_id: editor_model::recipes::RecipeId::new("world.generate"),
        input_asset_ids: vec![AssetId::new("params.json")],
        params: serde_json::to_value(&good_params).unwrap(),
    })
    .unwrap();
    reg.register_derivative(DerivativeBinding {
        id: bad.clone(),
        recipe_id: editor_model::recipes::RecipeId::new("world.generate"),
        input_asset_ids: vec![AssetId::new("params.json")],
        params: serde_json::to_value(&bad_params).unwrap(),
    })
    .unwrap();

    let report = reg.regenerate_stale(&WorldRecipeExecutor, Timestamp(100));
    assert_eq!(report.published, vec![good.clone()]);
    assert_eq!(report.failures.len(), 1);
    assert_eq!(report.failures[0].0, bad);

    let expected = generate(&good_params).unwrap().to_canonical_json();
    let content = reg.effective(&good).unwrap().content.to_vec();
    assert_eq!(content, expected.into_bytes());
    assert!(reg.derivative(&bad).unwrap().published.is_none());
}

/// Document persistence: the studio state rides `extension_data`
/// exactly like the C12/C14/C17 studio states.
#[test]
fn studio_state_document_roundtrip() {
    let mut state = WorldStudioState {
        params: Some(params(3, 20, 12)),
        ..Default::default()
    };
    state
        .paint_override(
            (1, 1),
            4,
            Principal::Agent("tester".to_string()),
            Timestamp(9),
            "",
        )
        .unwrap();
    let mut doc = SceneDocument::default();
    doc.set_world_studio(Some(state.clone()));
    assert_eq!(doc.world_studio(), Some(state));
    doc.set_world_studio(None);
    assert_eq!(doc.world_studio(), None);
}

/// TASK-708 AC1/AC2: a single painted Tiled tile (`ficha única`)
/// imports over an empty IntGrid. Exporting that world to LDtk
/// used to write the empty IntGrid and silently drop the tile on
/// reimport; it must now fail with `UnsupportedFormat` naming the
/// painted cell, while the same world still exports to Tiled.
#[test]
fn tiled_painted_terrain_rejected_on_ldtk_export() {
    let ground = [1, 0, 0, 0, 0, 0, 0, 0];
    let world = import_tiled(&tiled_map_with_tile_layers(&[("Ground", ground)])).unwrap();
    assert!(
        world.int_grid.values.is_empty(),
        "Tiled imports carry no IntGrid cells"
    );
    assert_eq!(world.tile_layer.tile_count(), 1);
    assert_eq!(tile_local(&world, 0, 0), Some(0));

    match export_ldtk(&world) {
        Err(WorldStudioError::UnsupportedFormat(msg)) => {
            assert!(
                msg.contains("(0, 0)"),
                "msg must name the painted cell: {msg}"
            );
        }
        other => panic!("Tiled terrain to LDtk must be UnsupportedFormat, got {other:?}"),
    }

    // The failure is LDtk-subset-specific: Tiled export keeps working.
    let exported = export_tiled(&world).unwrap();
    assert_eq!(import_tiled(&exported).unwrap(), world);
}

fn expect_rejected(world: &editor_model::world_studio::GeneratedWorld, at: &TileCoord) {
    match export_ldtk(world) {
        Err(WorldStudioError::UnsupportedFormat(msg)) => {
            assert!(
                msg.contains(&format!("({}, {})", at.x, at.y)),
                "msg must name divergent cell ({}, {}): {msg}",
                at.x,
                at.y
            );
        }
        other => panic!("divergent tile layer must be UnsupportedFormat, got {other:?}"),
    }
}

/// TASK-708 AC2: a hand edit painting over, erasing, or adding a
/// tile on top of the Wang-derived layer is not representable
/// either — LDtk reimport would restore the unedited derivation.
/// Every divergence direction fails naming its cell; the unedited
/// world exports fine.
#[test]
fn manual_tile_edit_over_derivation_rejected_on_ldtk_export() {
    let mut p = params(42, 32, 24);
    p.max_props = 0;
    let world = generate(&p).unwrap();
    assert!(world.objects.is_empty(), "fixture must be LDtk-exportable");
    export_ldtk(&world).unwrap();

    // First painted cell in (y, x) order.
    let mut painted: Vec<&TileCoord> = world.tile_layer.grid.keys().collect();
    painted.sort_by_key(|c| (c.y, c.x));
    let cell = (*painted.first().expect("generated terrain paints tiles")).clone();
    let original = world.tile_layer.get_tile(&cell).cloned().unwrap();

    // (a) Repaint the cell with a different tile.
    let mut repainted = world.clone();
    repainted.tile_layer.paint_tile(
        cell.clone(),
        TileRef {
            tileset_id: original.tileset_id.clone(),
            local_index: original.local_index + 1000,
        },
    );
    expect_rejected(&repainted, &cell);

    // (b) Erase the derived tile: reimport would invent it back.
    let mut erased = world.clone();
    erased.tile_layer.erase_tile(&cell);
    expect_rejected(&erased, &cell);

    // (c) Paint a tile over an empty IntGrid cell.
    let empty_cell = (0..world.manifest.height as i32)
        .flat_map(|y| (0..world.manifest.width as i32).map(move |x| TileCoord::new(x, y)))
        .find(|c| world.value_at(c.x, c.y) == BIOME_EMPTY && world.tile_layer.get_tile(c).is_none())
        .expect("generated world has empty cells");
    let mut painted_over = world.clone();
    painted_over.tile_layer.paint_tile(
        empty_cell.clone(),
        TileRef {
            tileset_id: original.tileset_id.clone(),
            local_index: 0,
        },
    );
    expect_rejected(&painted_over, &empty_cell);
}

/// TASK-708 AC2: a representable LDtk world (tile layer exactly
/// the IntGrid derivation) exports with its cells intact — the
/// written IntGrid carries the original cells and reimport is
/// equal to the imported world.
#[test]
fn ldtk_representable_world_keeps_cells_on_export() {
    let fixture = serde_json::json!({
        "ldtkVersion": "1.5.0",
        "worlds": [{
            "identifier": "World",
            "levels": [{
                "identifier": "Level_1", "uid": 0,
                "worldX": 0, "worldY": 0, "pxWid": 48, "pxHei": 32,
                "__neighbours": [],
                "layerInstances": [
                    {"__type": "IntGrid", "identifier": "Biomes",
                     "cx": 3, "cy": 2, "gridSize": 16,
                     "intGrid": [
                        {"coord": [0, 1], "v": 1},
                        {"coord": [1, 1], "v": 1},
                        {"coord": [2, 1], "v": 3}
                     ],
                     "intGridDef": {"identifier": "Biomes", "values": [
                        {"value": 1, "identifier": "grass"},
                        {"value": 3, "identifier": "stone"}
                     ]}},
                    {"__type": "Entities", "identifier": "Entities",
                     "cx": 3, "cy": 2, "gridSize": 16,
                     "entityInstances": []}
                ]
            }]
        }]
    })
    .to_string();
    let first = import_ldtk(&fixture).unwrap();
    assert_eq!(first.tile_layer.tile_count(), 3);

    let exported = export_ldtk(&first).unwrap();
    // The written IntGrid carries exactly the original cells.
    let root: serde_json::Value = serde_json::from_str(&exported).unwrap();
    let layers = root["worlds"][0]["levels"][0]["layerInstances"]
        .as_array()
        .unwrap();
    let int_grid_layer = layers
        .iter()
        .find(|l| l["__type"] == "IntGrid")
        .expect("export writes an IntGrid layer");
    let mut written: Vec<(i64, i64, i64)> = int_grid_layer["intGrid"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (
                c["coord"][0].as_i64().unwrap(),
                c["coord"][1].as_i64().unwrap(),
                c["v"].as_i64().unwrap(),
            )
        })
        .collect();
    written.sort();
    assert_eq!(written, vec![(0, 1, 1), (1, 1, 1), (2, 1, 3)]);

    let second = import_ldtk(&exported).unwrap();
    assert_eq!(first, second, "representable LDtk world must roundtrip");
}

/// TASK-708 AC3: cost of the representability check on a large
/// map. The check derives the Wang layer once (one sparse entry
/// per non-empty IntGrid cell; the derivation sorts once,
/// O(n log n)) and compares the two grids in O(n) — no quadratic
/// scan. The elapsed bound is a generous regression guard around
/// the measured cost (best of 3, reported with `--nocapture`).
#[test]
fn ldtk_export_representability_check_on_large_map() {
    use std::time::Instant;

    let mut p = params(7, 256, 256);
    p.max_props = 0;
    p.cave_steps = 0;
    let world = generate(&p).unwrap();
    assert!(world.objects.is_empty(), "fixture must be LDtk-exportable");
    let painted = world.tile_layer.tile_count();
    assert!(
        painted > 10_000,
        "large representative map expected, got {painted} tiles"
    );

    let mut best = std::time::Duration::MAX;
    for _ in 0..3 {
        let start = Instant::now();
        let exported = export_ldtk(&world).unwrap();
        best = best.min(start.elapsed());
        assert!(!exported.is_empty());
    }
    eprintln!("TASK-708 export_ldtk 256x256 ({painted} tiles): best of 3 = {best:?}");
    assert!(
        best < std::time::Duration::from_secs(5),
        "representability check too slow on 256x256: {best:?}"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// TASK-771: reproducible region regeneration + diff review
// ─────────────────────────────────────────────────────────────────────────

fn region(x: i32, y: i32, width: u32, height: u32) -> WorldRegion {
    WorldRegion {
        x,
        y,
        width,
        height,
    }
}

/// TASK-771 AC1 (domain half): the region diff reports IntGrid, tile
/// and placement differences, confined to the chosen region; equal
/// worlds diff empty.
#[test]
fn region_diff_reports_layers_inside_region_only() {
    let current = generate(&params(42, 48, 32)).unwrap();
    let candidate = generate(&params(43, 48, 32)).unwrap();
    assert_ne!(current.world_hash(), candidate.world_hash());

    let whole = region(0, 0, 48, 32);
    let diff = diff_world_region(&current, &candidate, &whole).unwrap();
    assert!(!diff.int_grid.is_empty(), "IntGrid differences expected");
    assert!(!diff.tiles.is_empty(), "tile differences expected");
    assert!(
        !diff.placements_added.is_empty() || !diff.placements_removed.is_empty(),
        "placement differences expected"
    );
    // Every reported change matches the two worlds exactly.
    for change in &diff.int_grid {
        assert_eq!(change.before, current.value_at(change.cell.0, change.cell.1));
        assert_eq!(change.after, candidate.value_at(change.cell.0, change.cell.1));
        assert_ne!(change.before, change.after);
    }
    for change in &diff.tiles {
        let lookup = |w: &editor_model::world_studio::GeneratedWorld| {
            w.tile_layer
                .get_tile(&TileCoord::new(change.cell.0, change.cell.1))
                .map(|t| (t.tileset_id.clone(), t.local_index))
        };
        let before = lookup(&current);
        let after = lookup(&candidate);
        assert_eq!(
            change.before.as_ref().map(|v| (v.tileset_id.clone(), v.local_index)),
            before
        );
        assert_eq!(
            change.after.as_ref().map(|v| (v.tileset_id.clone(), v.local_index)),
            after
        );
    }
    for added in &diff.placements_added {
        assert!(candidate.objects.contains(added));
        assert!(!current.objects.contains(added));
    }
    for removed in &diff.placements_removed {
        assert!(current.objects.contains(removed));
        assert!(!candidate.objects.contains(removed));
    }

    // A sub-region confines every reported change to it.
    let sub = region(10, 5, 12, 8);
    let sub_diff = diff_world_region(&current, &candidate, &sub).unwrap();
    for change in &sub_diff.int_grid {
        assert!(sub.contains(change.cell), "change outside region");
    }
    for change in &sub_diff.tiles {
        assert!(sub.contains(change.cell), "tile change outside region");
    }
    for p in sub_diff.placements_added.iter().chain(&sub_diff.placements_removed) {
        assert!(sub.contains(p.cell), "placement outside region");
    }

    // Identical worlds (same manifest) diff empty everywhere.
    let again = generate(&params(42, 48, 32)).unwrap();
    assert!(diff_world_region(&current, &again, &whole).unwrap().is_empty());
}

/// TASK-771 AC1 (domain half): computing and discarding a preview
/// mutates neither the state nor a document holding it.
#[test]
fn preview_and_discard_leave_state_and_document_untouched() {
    let mut state = WorldStudioState {
        params: Some(params(42, 40, 24)),
        ..Default::default()
    };
    state
        .paint_override((10, 20), BIOME_WATER, Principal::User, Timestamp(7), "pond")
        .unwrap();
    let mut doc = SceneDocument::default();
    doc.set_world_studio(Some(state.clone()));
    let state_before = state.clone();
    let doc_before = serde_json::to_string(&doc).unwrap();

    let preview = preview_regeneration(&state, &params(43, 40, 24), &region(0, 0, 40, 24)).unwrap();
    assert!(!preview.diff.is_empty(), "a new seed must show differences");
    assert!(preview.seed_changed);
    // The candidate may agree or disagree with the hand value at the
    // override cell; either way discarding (dropping the preview)
    // changes nothing.
    drop(preview);
    assert_eq!(state, state_before);
    assert_eq!(
        serde_json::to_string(&doc).unwrap(),
        doc_before,
        "discarding a preview must not modify the document"
    );
    assert_eq!(doc.world_studio(), Some(state_before));
}

/// TASK-771 AC2: the GUI preview path and the Rust generator produce
/// the same canonical hash for the same manifest, and saving the
/// manifest (state JSON roundtrip) alone repeats the result.
#[test]
fn preview_hash_equals_generator_hash_and_manifest_roundtrip_repeats() {
    let state = WorldStudioState {
        params: Some(params(42, 40, 24)),
        ..Default::default()
    };
    let candidate_params = params(99, 40, 24);
    let reg = region(4, 4, 16, 12);

    let preview = preview_regeneration(&state, &candidate_params, &reg).unwrap();
    let direct = generate(&candidate_params).unwrap();
    assert_eq!(
        preview.candidate_hash,
        direct.world_hash(),
        "preview (GUI path) hash must equal the generator hash"
    );
    assert_eq!(preview.candidate_hash, direct.manifest.world_hash);
    assert_eq!(preview.current_hash, regenerate_from_state(&state).unwrap().world_hash());

    // Saving the manifest (serializing the state) suffices to repeat:
    // a restored state previews and regenerates identically.
    let saved = serde_json::to_string(&state).unwrap();
    let restored: WorldStudioState = serde_json::from_str(&saved).unwrap();
    assert_eq!(restored, state);
    let preview2 = preview_regeneration(&restored, &candidate_params, &reg).unwrap();
    assert_eq!(preview2.candidate_hash, preview.candidate_hash);
    assert_eq!(preview2.review_hash, preview.review_hash);
    assert_eq!(
        regenerate_from_state(&restored).unwrap(),
        regenerate_from_state(&state).unwrap()
    );
}

/// TASK-771 AC3 first half: a missing seed is a typed error on both
/// the preview and adoption paths, and neither mutates the state.
#[test]
fn missing_seed_is_typed_in_preview_and_adopt() {
    let mut state = WorldStudioState {
        params: Some(params(42, 32, 20)),
        ..Default::default()
    };
    let state_before = state.clone();
    let mut no_seed = params(42, 32, 20);
    no_seed.seed = None;

    assert!(matches!(
        preview_regeneration(&state, &no_seed, &region(0, 0, 8, 8)),
        Err(WorldStudioError::MissingSeed)
    ));
    assert!(matches!(
        adopt_regeneration(&mut state, &no_seed, None),
        Err(WorldStudioError::MissingSeed)
    ));
    assert_eq!(state, state_before, "failed adoption must not mutate");
}

/// TASK-771 AC3 second half: a new seed cannot replace manual
/// overrides without a current reviewed diff; adoption stays gated
/// after the state moves (stale preview), and succeeds with review.
#[test]
fn new_seed_requires_reviewed_diff_before_replacing_manual_changes() {
    let mut state = WorldStudioState {
        params: Some(params(42, 40, 24)),
        ..Default::default()
    };
    let base = regenerate_from_state(&state).unwrap();
    let cell = (10, 20);
    let hand_value = if base.value_at(cell.0, cell.1) == BIOME_WATER {
        BIOME_EMPTY
    } else {
        BIOME_WATER
    };
    state
        .paint_override(cell, hand_value, Principal::User, Timestamp(5), "hand edit")
        .unwrap();
    let state_before = state.clone();
    let candidate = params(43, 40, 24);
    let reg = region(0, 0, 40, 24);

    // Without any review the seed change is refused, state untouched.
    assert!(matches!(
        adopt_regeneration(&mut state, &candidate, None),
        Err(WorldStudioError::UnreviewedChanges(_))
    ));
    assert_eq!(state, state_before);

    // A preview computed for a *different* candidate does not unlock.
    let foreign = preview_regeneration(&state, &params(44, 40, 24), &reg).unwrap();
    assert!(matches!(
        adopt_regeneration(&mut state, &candidate, Some(&foreign)),
        Err(WorldStudioError::UnreviewedChanges(_))
    ));
    assert_eq!(state, state_before);

    // The reviewed preview surfaces the manual cell at risk, and
    // adopting with it succeeds while the hand value survives per the
    // declared override policy.
    let reviewed = preview_regeneration(&state, &candidate, &reg).unwrap();
    let would_replace = generate(&{ let mut p = candidate.clone(); p.portals = state.portals.clone(); p }).unwrap();
    if would_replace.value_at(cell.0, cell.1) != hand_value {
        assert!(
            reviewed.manual_cells.contains(&cell),
            "manual cell at risk must be named in the review"
        );
    }
    let adopted = adopt_regeneration(&mut state, &candidate, Some(&reviewed)).unwrap();
    assert_eq!(state.params.as_ref().unwrap().seed, Some(43));
    assert_eq!(adopted.value_at(cell.0, cell.1), hand_value);
    assert_eq!(adopted, regenerate_from_state(&state).unwrap());

    // Once the state moved, the old review is stale and cannot unlock
    // a further seed change.
    let before_second = state.clone();
    assert!(matches!(
        adopt_regeneration(&mut state, &params(45, 40, 24), Some(&reviewed)),
        Err(WorldStudioError::UnreviewedChanges(_))
    ));
    assert_eq!(state, before_second);

    // With no overrides at all, a seed change adopts directly: there
    // is no manual change for it to replace.
    let mut clean = WorldStudioState {
        params: Some(params(42, 40, 24)),
        ..Default::default()
    };
    let direct = adopt_regeneration(&mut clean, &candidate, None).unwrap();
    assert_eq!(clean.params.as_ref().unwrap().seed, Some(43));
    assert_eq!(direct, generate(&candidate).unwrap());
}

/// TASK-771 AC2 golden witness: the canonical hashes for the exact
/// manifest the Playwright journey drives through the GUI
/// (seed 42 saved, seed 43 candidate, 40x24 defaults elsewhere).
/// The browser spec asserts the GUI displays these same hashes,
/// proving GUI manifest → Rust generator equality across processes.
#[test]
fn golden_hashes_for_gui_witness() {
    let saved = generate(&params(42, 40, 24)).unwrap();
    let candidate = generate(&params(43, 40, 24)).unwrap();
    assert_eq!(
        saved.world_hash(),
        "2d1f104e623ab7869d9eb6b96d50132338af6f944f79a21c5ee4134e5da5353b"
    );
    assert_eq!(
        candidate.world_hash(),
        "21f69d99b24834c686666222e14bdf547084a7145bc8353bbfb73d5ce66e840a"
    );
    assert_eq!(saved.manifest.world_hash, saved.world_hash());
    assert_eq!(candidate.manifest.world_hash, candidate.world_hash());
}

/// TASK-771: region shape/size failures are typed, never panics or
/// silent clamping; a state without a saved manifest cannot preview.
#[test]
fn region_validation_is_typed() {
    let a = generate(&params(1, 24, 16)).unwrap();
    let b = generate(&params(2, 24, 16)).unwrap();
    assert!(matches!(
        diff_world_region(&a, &b, &region(0, 0, 0, 4)),
        Err(WorldStudioError::InvalidParam(_))
    ));
    assert!(matches!(
        diff_world_region(&a, &b, &region(20, 0, 8, 4)),
        Err(WorldStudioError::InvalidParam(_))
    ));
    assert!(matches!(
        diff_world_region(&a, &b, &region(-1, 0, 4, 4)),
        Err(WorldStudioError::InvalidParam(_))
    ));
    let other_size = generate(&params(2, 32, 16)).unwrap();
    assert!(matches!(
        diff_world_region(&a, &other_size, &region(0, 0, 4, 4)),
        Err(WorldStudioError::InvalidParam(_))
    ));

    let empty = WorldStudioState::default();
    assert!(matches!(
        preview_regeneration(&empty, &params(1, 24, 16), &region(0, 0, 4, 4)),
        Err(WorldStudioError::InvalidState(_))
    ));
}
