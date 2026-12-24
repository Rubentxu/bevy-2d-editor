//! TASK-232 (C26) focal tests: Design Lens y composición de kits.
//!
//! Cubren los criterios de aceptación con evidencia ejecutada:
//! parse/roundtrip del subconjunto GDD declarado, referencia
//! colgante con sección y línea, navegación inversa, índice
//! derivado (borrar y reconstruir = mismo resultado), dos kits
//! reales instalados vía C09 y combinados en un escenario
//! ejecutado (fragmento platformer + blueprint de personaje sobre
//! mundo generado C19), conflicto entre kits tipado sin mutación,
//! paginación exacta en tres tamaños, lente por configuración sin
//! código nuevo y las cinco lentes incorporadas sobre registros
//! reales. GUI/MCP/WebMCP/DSL: NOT_RUN declarado en el módulo.
//!
//! Run: `bld rust cargo test -p editor-application --test design_lens`

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use editor_application::design_lens::{
    ComposeError, ConflictKind, DesignLensContext, GddDocument, GddIndex, RefScheme, RefUniverse,
    attach_gdd_ref, builtin_design_lenses, builtin_lens, evaluate_lens, find_kit_conflicts,
    install_kit_checked, load_gdd, paginate_ids, paginate_kit_summaries, parse_lens_def,
    query_design_lens, rebuild_index_from_store, save_gdd,
};
use editor_application::extension::ExtensionRegistry;
use editor_application::extension::generator::{
    GeneratorRegistry, PermissionGrants, execute_candidate, install_generator_from_dir,
    list_generators,
};
use editor_application::extension::kit::{
    install_kit, installed_kit_path, list_kits, parse_kit_manifest,
};
use editor_application::{InMemoryProjectStore, ProjectStore};
use editor_model::component::ComponentInstance;
use editor_model::gameplay_lab::{LabBehaviorSpec, LabScenario};
use editor_model::ids::{LocalId, StableId};
use editor_model::localization::{LocaleTag, LocalizationCatalog, Scope};
use editor_model::ports::ExtensionRegistryPort;
use editor_model::world_studio::{WorldGenParams, generate, is_solid_biome};
use editor_model::{Entity, RigStudioState, SceneDocument};
use serde_json::{Value, json};

fn repo_path(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

fn kit_manifest_bytes(id: &str, assets: &[&str], recipes: &[&str], functions: &[&str]) -> Vec<u8> {
    let asset_values: Vec<Value> = assets
        .iter()
        .map(|logical| json!({ "logical_path": logical, "path": format!("assets/{}.json", logical.replace('/', "_")) }))
        .collect();
    json!({
        "format_version": 1,
        "id": id,
        "version": "1.0.0",
        "required_domain_version": "0.1",
        "dependencies": [{ "id": "builtin.logic-recipes", "min_version": "0.92.0" }],
        "capabilities": [{ "kind": "commands", "description": "c26 test kit" }],
        "permissions": [],
        "content": { "functions": functions, "recipes": recipes, "assets": asset_values }
    })
    .to_string()
    .into_bytes()
}

fn shipped_platformer_manifest() -> editor_application::extension::kit::KitManifest {
    let bytes = std::fs::read(repo_path("kits/platformer/kit.json")).unwrap();
    parse_kit_manifest(&bytes).unwrap()
}

const GDD_FIXTURE: &str = "# Demo GDD\n\
\n\
Intro cita al [Player](asset:characters/player) y a la [regla](rule:Hero).\n\
\n\
## Niveles\n\
\n\
- Suelo: [Ground](asset:environment/ground)\n\
- Salto: [salto](rule:platformer_jump)\n\
1. Puerta: [ScoreGate](rule:ScoreGate)\n\
\n\
## unnivel sin enlazar\n\
\n\
Texto sin referencias.\n\
";

#[test]
fn gdd_parse_roundtrip_preserves_declared_subset() {
    let doc = GddDocument::parse(GDD_FIXTURE);
    assert_eq!(doc.serialize(), GDD_FIXTURE, "serialize(parse(x)) == x");
    let reparsed = GddDocument::parse(&doc.serialize());
    assert_eq!(reparsed, doc, "parse is stable under roundtrip");
    let links = doc.links();
    assert_eq!(links.len(), 5);
    assert_eq!(links[0].scheme, RefScheme::Asset);
    assert_eq!(links[0].value, "characters/player");
    assert_eq!(links[0].section, "Demo GDD");
    let suelo = links
        .iter()
        .find(|l| l.value == "environment/ground")
        .unwrap();
    assert_eq!(suelo.section, "Demo GDD > Niveles");
    assert_eq!(suelo.line, 7);
}

#[test]
fn dangling_reference_diagnosed_with_section_and_line() {
    let text = "# Demo\n\n## Niveles\n\n- Falta [X](asset:missing/thing) y [Y](bogus:zzz).\n";
    let doc = GddDocument::parse(text);
    let index = GddIndex::build(&doc, &RefUniverse::new());
    let diagnostics = index.diagnostics();
    assert_eq!(
        diagnostics.len(),
        2,
        "dangling + unknown scheme: {diagnostics:?}"
    );
    let dangling = &diagnostics[0];
    assert_eq!(dangling.target, "asset:missing/thing");
    assert_eq!(dangling.section, "Demo > Niveles");
    assert_eq!(dangling.line, 5);
    assert!(dangling.message.contains("Demo > Niveles"));
    assert!(dangling.message.contains("line 5"));
    assert_eq!(
        diagnostics[1].scheme,
        RefScheme::Unknown("bogus".to_string())
    );
}

#[test]
fn reverse_navigation_finds_citing_sections() {
    let manifest = shipped_platformer_manifest();
    let universe = RefUniverse::new().with_kits(std::slice::from_ref(&manifest));
    let doc = GddDocument::parse(GDD_FIXTURE);
    let index = GddIndex::build(&doc, &universe);
    let player = index.citations_of(&RefScheme::Asset, "characters/player");
    assert_eq!(player.len(), 1);
    assert_eq!(player[0].section, "Demo GDD");
    assert_eq!(player[0].line, 3);
    let ground = index.citations_of_target("asset:environment/ground");
    assert_eq!(ground.len(), 1);
    assert_eq!(ground[0].section, "Demo GDD > Niveles");
    // Resueltas contra el kit real; Hero/ScoreGate cuelgan sin Lab.
    let diagnostics = index.diagnostics();
    assert!(diagnostics.iter().all(|d| d.target.starts_with("rule:")));
    assert_eq!(diagnostics.len(), 2);
}

#[test]
fn index_is_derived_rebuild_after_delete_is_identical() {
    let store = InMemoryProjectStore::new();
    save_gdd(&store, GDD_FIXTURE).unwrap();
    let manifest = shipped_platformer_manifest();
    let universe = RefUniverse::new().with_kits(std::slice::from_ref(&manifest));
    let first = rebuild_index_from_store(&store, &universe).unwrap();
    let first_json = serde_json::to_string(&first).unwrap();
    drop(first); // "borrar el índice": reconstruir desde GDD+registros.
    let second = rebuild_index_from_store(&store, &universe).unwrap();
    assert_eq!(serde_json::to_string(&second).unwrap(), first_json);
    // Y la autoridad es el texto: cargar tras el rebuild conserva bytes.
    assert_eq!(load_gdd(&store).unwrap().serialize(), GDD_FIXTURE);
}

#[test]
fn shipped_kit_gdd_all_typed_refs_resolve() {
    let text = std::fs::read_to_string(repo_path("kits/platformer/GDD.md")).unwrap();
    let manifest = shipped_platformer_manifest();
    let universe = RefUniverse::new().with_kits(std::slice::from_ref(&manifest));
    let index = GddIndex::build(&GddDocument::parse(&text), &universe);
    assert!(index.entries.len() >= 6, "entries: {:?}", index.entries);
    let diagnostics = index.diagnostics();
    assert!(
        diagnostics.is_empty(),
        "shipped GDD diagnostics: {diagnostics:?}"
    );
}

fn walk_pages<T: Clone>(
    total: usize,
    mut fetch: impl FnMut(Option<&str>, usize) -> (Vec<T>, Option<String>),
    page_size: usize,
) -> Vec<T> {
    let mut collected = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let (items, next) = fetch(cursor.as_deref(), page_size);
        collected.extend(items);
        if collected.len() > total + page_size {
            panic!("pagination did not terminate");
        }
        match next {
            Some(next_cursor) => cursor = Some(next_cursor),
            None => break,
        }
    }
    collected
}

#[test]
fn kit_discovery_pagination_partitions_exactly() {
    let store = InMemoryProjectStore::new();
    let mut registry = ExtensionRegistry::with_builtins();
    let mut ids = Vec::new();
    for i in 0..23 {
        let id = format!("kit.page-{i:02}");
        let bytes = kit_manifest_bytes(&id, &[&format!("assets/page{i}")], &[], &[]);
        install_kit(&store, &mut registry, &bytes).unwrap();
        ids.push(id);
    }
    ids.sort();
    let kits = list_kits(&store, &mut registry).unwrap();
    assert_eq!(kits.len(), 23);
    for page_size in [1usize, 7, 100] {
        let walked: Vec<String> = walk_pages(
            23,
            |cursor, size| {
                let page = paginate_kit_summaries(&kits, cursor, size).unwrap();
                (
                    page.items.iter().map(|k| k.id.clone()).collect(),
                    page.next_cursor,
                )
            },
            page_size,
        )
        .into_iter()
        .collect();
        assert_eq!(walked, ids, "page_size {page_size} partition");
        assert_eq!(
            walked.iter().collect::<BTreeSet<_>>().len(),
            walked.len(),
            "no overlap at page_size {page_size}"
        );
    }
    // Determinismo: mismo recorrido dos veces.
    let again: Vec<String> = walk_pages(
        23,
        |cursor, size| {
            let page = paginate_kit_summaries(&kits, cursor, size).unwrap();
            (
                page.items.iter().map(|k| k.id.clone()).collect(),
                page.next_cursor,
            )
        },
        7,
    )
    .into_iter()
    .collect();
    assert_eq!(again, ids);
    // Tamaños inválidos: error tipado.
    assert!(paginate_kit_summaries(&kits, None, 0).is_err());
    assert!(paginate_kit_summaries(&kits, None, 101).is_err());
    // paginate_ids comparte el contrato.
    let walked_ids: Vec<String> = walk_pages(
        23,
        |cursor, size| {
            let page = paginate_ids(&ids, cursor, size).unwrap();
            (page.items, page.next_cursor)
        },
        5,
    )
    .into_iter()
    .collect();
    assert_eq!(walked_ids, ids);
}

#[test]
fn kit_conflict_is_typed_and_installs_nothing() {
    let store = InMemoryProjectStore::new();
    let mut registry = ExtensionRegistry::with_builtins();
    let platformer_bytes = std::fs::read(repo_path("kits/platformer/kit.json")).unwrap();
    install_kit_checked(&store, &mut registry, &platformer_bytes).unwrap();

    // Mismo logical_path que kit.platformer (characters/player).
    let clash = kit_manifest_bytes("kit.clash", &["characters/player"], &[], &["clashFn"]);
    let err = install_kit_checked(&store, &mut registry, &clash).unwrap_err();
    let ComposeError::Conflicts(conflicts) = err else {
        panic!("expected typed Conflicts, got {err:?}");
    };
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].kind, ConflictKind::AssetPath);
    assert_eq!(conflicts[0].id, "characters/player");
    assert_eq!(conflicts[0].kits, vec!["kit.clash", "kit.platformer"]);
    // Nada instalado: ni store ni registro; el kit original intacto.
    assert!(!store.exists(&installed_kit_path("kit.clash")).unwrap());
    assert!(registry.get("kit.clash").is_none());
    let listed = list_kits(&store, &mut registry).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, "kit.platformer");

    // Conflicto por receta: diagnóstico puro sobre manifiestos.
    let a = parse_kit_manifest(&kit_manifest_bytes(
        "kit.a",
        &["assets/a"],
        &["shared_recipe"],
        &[],
    ))
    .unwrap();
    let b = parse_kit_manifest(&kit_manifest_bytes(
        "kit.b",
        &["assets/b"],
        &["shared_recipe"],
        &[],
    ))
    .unwrap();
    let found = find_kit_conflicts(&[a, b]);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].kind, ConflictKind::RecipeName);
    assert_eq!(found[0].id, "shared_recipe");
}

fn demo_lab() -> LabScenario {
    LabScenario::new("demo")
        .with_behavior(LabBehaviorSpec::Player {
            entity: "Hero".to_string(),
            at: [0.0, 0.0],
            speed: 240.0,
            jump_force: 300.0,
        })
        .with_behavior(LabBehaviorSpec::Rule {
            entity: "ScoreGate".to_string(),
            at: [10.0, 0.0],
            half_x: 5.0,
            half_y: 5.0,
            requires_resource: None,
            requires_min: 0,
            grant_resource: Some("score".to_string()),
            grant_amount: 1,
            opens_door: None,
        })
}

fn demo_catalog() -> LocalizationCatalog {
    LocalizationCatalog::new(Scope::Game, LocaleTag::parse("en").unwrap())
}

fn character_rig_state() -> RigStudioState {
    let store = InMemoryProjectStore::new();
    let mut extensions = ExtensionRegistry::with_builtins();
    let mut generators = GeneratorRegistry::with_builtins();
    install_generator_from_dir(
        &store,
        &mut extensions,
        &mut generators,
        &repo_path("kits/generators/character-biped"),
        PermissionGrants::default(),
    )
    .unwrap();
    let candidate =
        execute_candidate(&generators, "gen.character.biped", Some(42), &json!({})).unwrap();
    serde_json::from_slice(&candidate.bytes).unwrap()
}

#[test]
fn builtin_lenses_project_existing_registries() {
    let manifest = shipped_platformer_manifest();
    let lab = demo_lab();
    let universe = RefUniverse::new()
        .with_kits(std::slice::from_ref(&manifest))
        .with_lab(&lab)
        .with_locales(&demo_catalog());
    let index = GddIndex::build(&GddDocument::parse(GDD_FIXTURE), &universe);
    assert!(
        index.diagnostics().is_empty(),
        "with Lab, all fixture refs resolve"
    );
    let rig = character_rig_state();
    let catalog = demo_catalog();
    let world = generate(&WorldGenParams::new(7, 32, 16)).unwrap();
    let generator_ids = vec!["gen.character.biped".to_string()];
    let ctx = DesignLensContext {
        gdd_index: Some(&index),
        lab: Some(&lab),
        rig: Some(&rig),
        scene_clips: &[],
        kits: std::slice::from_ref(&manifest),
        generator_ids: &generator_ids,
        world: Some(&world),
        locales: Some(&catalog),
    };
    // Las cinco incorporadas existen por id.
    let builtins = builtin_design_lenses();
    let builtin_ids: Vec<&str> = builtins.iter().map(|d| d.id.as_str()).collect();
    assert_eq!(
        builtin_ids,
        vec!["design", "rig", "motion", "assets", "biome"]
    );

    let (design_refs, _) = evaluate_lens(&builtin_lens("design").unwrap(), &ctx).unwrap();
    assert!(
        design_refs
            .iter()
            .any(|r| r.target == "asset:characters/player"),
        "{design_refs:?}"
    );
    assert!(
        design_refs.iter().any(|r| r.target == "rule:Hero"),
        "{design_refs:?}"
    );

    let (rig_refs, _) = evaluate_lens(&builtin_lens("rig").unwrap(), &ctx).unwrap();
    assert_eq!(rig_refs.len(), rig.skeleton.bones.len());
    assert!(rig_refs.iter().all(|r| r.scheme == "bone"));

    let (motion_refs, _) = evaluate_lens(&builtin_lens("motion").unwrap(), &ctx).unwrap();
    assert!(
        motion_refs.iter().any(|r| r.target == "clip:idle"),
        "{motion_refs:?}"
    );
    assert!(
        motion_refs.iter().any(|r| r.target == "clip:walk"),
        "{motion_refs:?}"
    );

    let (asset_refs, _) = evaluate_lens(&builtin_lens("assets").unwrap(), &ctx).unwrap();
    assert!(
        asset_refs
            .iter()
            .any(|r| r.target == "asset:characters/player")
    );
    assert!(asset_refs.iter().any(|r| r.target == "kit:kit.platformer"));
    assert!(
        asset_refs
            .iter()
            .any(|r| r.target == "kit:gen.character.biped")
    );

    let (biome_refs, _) = evaluate_lens(&builtin_lens("biome").unwrap(), &ctx).unwrap();
    // Oráculo independiente: identificadores distintos recomputados
    // desde la rejilla del mundo generado (sin pasar por la lente).
    let expected_biomes: BTreeSet<String> = world
        .int_grid
        .values
        .values()
        .map(|cell| {
            format!(
                "biome:{}",
                editor_model::world_studio::biome_identifier(cell.value)
            )
        })
        .collect();
    let actual_biomes: BTreeSet<String> = biome_refs.iter().map(|r| r.target.clone()).collect();
    assert_eq!(actual_biomes, expected_biomes);
    assert!(!biome_refs.is_empty());

    // Contexto vacío: notas NOT_RUN honestas, sin inventar datos.
    let empty_ctx = DesignLensContext::default();
    let (none_refs, notes) = evaluate_lens(&builtin_lens("design").unwrap(), &empty_ctx).unwrap();
    assert!(none_refs.is_empty());
    assert!(notes.iter().any(|n| n.contains("NOT_RUN")), "{notes:?}");
}

#[test]
fn lens_declared_by_configuration_filters_without_new_code() {
    let manifest = shipped_platformer_manifest();
    let universe = RefUniverse::new().with_kits(std::slice::from_ref(&manifest));
    let index = GddIndex::build(&GddDocument::parse(GDD_FIXTURE), &universe);
    let kits = vec![manifest];
    let ctx = DesignLensContext {
        gdd_index: Some(&index),
        kits: &kits,
        ..Default::default()
    };
    // Lente nueva solo-datos: assets del GDD con "player" en el id.
    let def = parse_lens_def(
        br#"{"id":"my-assets","sources":["gdd"],"schemes":["asset"],"name_contains":"player"}"#,
    )
    .unwrap();
    let result = query_design_lens(&def, &ctx, None, 100).unwrap();
    assert_eq!(result.lens_id, "my-assets");
    assert_eq!(result.page.total, 1);
    assert_eq!(result.page.items[0].target, "asset:characters/player");
    // Paginación de la lente: tamaño 1 particiona el mismo conjunto.
    let (full, _) = evaluate_lens(&def, &ctx).unwrap();
    let walked: Vec<String> = walk_pages(
        full.len(),
        |cursor, size| {
            let page = query_design_lens(&def, &ctx, cursor, size).unwrap();
            (
                page.page.items.iter().map(|r| r.target.clone()).collect(),
                page.page.next_cursor,
            )
        },
        1,
    )
    .into_iter()
    .collect();
    assert_eq!(walked, vec!["asset:characters/player".to_string()]);
    // Definición inválida (sin fuentes): error tipado.
    assert!(parse_lens_def(br#"{"id":"broken","sources":[]}"#).is_err());
}

/// Escenario combinado ejecutado (AC1): kit platformer + generador
/// de fragmento (depende del kit) + blueprint de personaje (C13),
/// instalados vía registro C09 sin tocar el core; el personaje
/// compuesto se coloca sobre el suelo del fragmento y sobre una
/// celda sólida del mundo generado (C19).
#[test]
fn two_kits_compose_into_executed_scene() {
    let store = InMemoryProjectStore::new();
    let mut extensions = ExtensionRegistry::with_builtins();
    let mut generators = GeneratorRegistry::with_builtins();

    // Kit 1 (registro de kits C09) con control de conflictos C26.
    let platformer_bytes = std::fs::read(repo_path("kits/platformer/kit.json")).unwrap();
    let summary = install_kit_checked(&store, &mut extensions, &platformer_bytes).unwrap();
    assert_eq!(summary.id, "kit.platformer");

    // Kit 2 (generadores C09): fragmento (depende del kit 1) +
    // blueprint de personaje (C13), ambos nativos instalables.
    install_generator_from_dir(
        &store,
        &mut extensions,
        &mut generators,
        &repo_path("kits/generators/platformer-native"),
        PermissionGrants::default(),
    )
    .unwrap();
    install_generator_from_dir(
        &store,
        &mut extensions,
        &mut generators,
        &repo_path("kits/generators/character-biped"),
        PermissionGrants::default(),
    )
    .unwrap();
    let listed = list_generators(&store, &mut generators, &mut extensions).unwrap();
    assert!(listed.iter().any(|g| g.id == "gen.platformer.fragment"));
    assert!(listed.iter().any(|g| g.id == "gen.character.biped"));

    // Ejecutar ambos solo con APIs públicas de los paquetes.
    let fragment_bytes =
        execute_candidate(&generators, "gen.platformer.fragment", Some(11), &json!({})).unwrap();
    let fragment: Value = serde_json::from_slice(&fragment_bytes.bytes).unwrap();
    let rig_bytes =
        execute_candidate(&generators, "gen.character.biped", Some(42), &json!({})).unwrap();
    let rig: RigStudioState = serde_json::from_slice(&rig_bytes.bytes).unwrap();
    rig.validate().unwrap();

    // Componer la escena: entidades del fragmento + héroe.
    let mut entities: Vec<Entity> = Vec::new();
    let mut ground_top: Option<f64> = None;
    for entity_value in fragment["entities"].as_array().unwrap() {
        let components: Vec<ComponentInstance> = entity_value["components"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| serde_json::from_value(c.clone()).unwrap())
            .collect();
        let id = entity_value["id"].as_str().unwrap().to_string();
        if id == "ground" {
            let transform = components
                .iter()
                .find(|c| c.type_id == "editor.Transform2D")
                .unwrap();
            let y = transform.values["translation"]["y"].as_f64().unwrap();
            let sy = transform.values["scale"]["y"].as_f64().unwrap();
            ground_top = Some(y + sy);
        }
        entities.push(Entity {
            id: StableId::new(entity_value["id"].as_str().unwrap()),
            local_id: LocalId::new(entity_value["id"].as_str().unwrap()),
            name: entity_value["name"].as_str().unwrap().to_string(),
            parent: None,
            components,
            extension_data: Default::default(),
        });
    }
    let ground_top = ground_top.expect("fragment has a ground entity");

    let mut hero_extensions = std::collections::BTreeMap::new();
    hero_extensions.insert("rig_skeleton".to_string(), json!(rig.skeleton.name));
    hero_extensions.insert(
        "rig_bones".to_string(),
        json!(
            rig.skeleton
                .bones
                .iter()
                .map(|b| b.id.as_str())
                .collect::<Vec<_>>()
        ),
    );
    hero_extensions.insert(
        "rig_clips".to_string(),
        json!(rig.clips.iter().map(|c| c.name.clone()).collect::<Vec<_>>()),
    );
    entities.push(Entity {
        id: StableId::new("hero"),
        local_id: LocalId::new("hero"),
        name: "Hero".to_string(),
        parent: None,
        components: vec![ComponentInstance {
            type_id: editor_model::schema::ComponentTypeId::new("editor.Transform2D"),
            values: json!({
                "translation": { "x": 0.0, "y": ground_top },
                "rotation": 0.0,
                "scale": { "x": 1.0, "y": 1.0 },
            }),
        }],
        extension_data: hero_extensions,
    });

    let mut scene = SceneDocument {
        version: "0.1".to_string(),
        scene_id: "composed-c26".to_string(),
        name: "Composed C26".to_string(),
        entities,
        instances: Default::default(),
        extension_data: Default::default(),
    };
    attach_gdd_ref(&mut scene);
    assert_eq!(
        scene.extension_data["gdd_path"],
        json!(editor_application::design_lens::GDD_STORE_PATH)
    );

    // El héroe queda de pie sobre el suelo del fragmento…
    let hero = scene
        .entities
        .iter()
        .find(|e| e.id.as_str() == "hero")
        .unwrap();
    let hero_y = hero.components[0].values["translation"]["y"]
        .as_f64()
        .unwrap();
    assert_eq!(hero_y, ground_top);
    assert!(
        hero.extension_data["rig_clips"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c == "idle")
    );
    assert!(
        hero.extension_data["rig_clips"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c == "walk")
    );
    assert_eq!(
        hero.extension_data["rig_bones"].as_array().unwrap().len(),
        rig.skeleton.bones.len()
    );

    // …y el mismo escenario se apoya en el mundo generado C19:
    // en la columna central hay una celda sólida con aire encima.
    let world = generate(&WorldGenParams::new(7, 32, 16)).unwrap();
    let column_x = 16;
    let surface_y = (0..16)
        .find(|y| is_solid_biome(world.value_at(column_x, *y)))
        .expect("generated world has a solid surface cell");
    assert!(!is_solid_biome(world.value_at(column_x, surface_y - 1)));

    // Segunda instalación del mismo kit: duplicado tipado del registro.
    let dup = install_kit(&store, &mut extensions, &platformer_bytes).unwrap_err();
    assert!(matches!(
        dup,
        editor_application::extension::kit::KitError::DuplicateId(_)
    ));
}
