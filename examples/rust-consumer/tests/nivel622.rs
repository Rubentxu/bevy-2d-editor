//! TASK-622 (KIT-03 R22) tests for the editable level blueprint:
//! hero + three seeds + exit, derived from the shipped recipes
//! (platformer fragment generator, Character Blueprint, World
//! Studio, Gameplay Lab, Gallery) by `rust_consumer:nivel`.
//!
//! In-process evidence per acceptance criterion:
//! - AC1: manual appearance/world adjustments registered in the
//!   blueprint survive regeneration with the same seed, while a
//!   raw fresh generation (the pre-blueprint behaviour) loses
//!   them; atlas/rig/animation/tilemap references validate
//!   after save + reopen through a fresh `SceneService`.
//! - AC2: win and defeat routes replay pure and identical
//!   (twice), on the directly created scene and on the scene
//!   instantiated through the Gallery entry
//!   (`gallery.nivel-editable`). The `play-scene` executable
//!   routes over the same fixture are recorded in README.md
//!   (the runner is a workspace `editor-bevy` artifact, not a
//!   consumer dependency).
//! - AC3: the exit answers exactly once at the confirmed seed
//!   total; a duplicated seed event never counts twice.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use editor_application::gallery::{GalleryInstantiateRequest, GalleryPreviewRequest};
use editor_application::scene_service::SceneService;
use editor_model::character_blueprint::{
    ACCESSORY_RASTER_ATTACHMENT_ID, ACCESSORY_SLOT_ID, CharacterBlueprintParams,
    generate_character_blueprint,
};
use editor_model::ids::StableId;
use editor_model::world_studio::BIOME_SAND;
use rust_consumer::nivel::{
    BLUEPRINT_KEY, EventoRecorrido, GateSemillas, InformeRecorrido, NivelBlueprint, NivelRequest,
    RespuestaSalida, ResultadoRuta, SEMILLA_IDS, crear_nivel, evaluar_recorrido,
    validar_referencias,
};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "rust-consumer-nivel622-{tag}-{}-{n}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("temp project dir");
        Self(path)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn sid(s: &str) -> StableId {
    StableId::new(s)
}

/// Blueprint with the manual adjustments of AC1 registered:
/// raster accessory with a hand tint, cap headwear, the rotated
/// alternate skin, idle as active clip, and one hand-painted
/// world cell.
fn blueprint_con_ajustes() -> NivelBlueprint {
    let mut bp = NivelBlueprint::nuevo(42);
    // Learn the alternate skin id for this seed from a first
    // generation (same seed => same ids on regeneration).
    let gen0 = bp.generar().expect("initial generation");
    let alt_skin = gen0
        .heroe
        .state
        .slot_rig
        .skins
        .iter()
        .find(|s| s.id != gen0.heroe.state.active_skin)
        .expect("rotated alternate skin")
        .id
        .as_str()
        .to_string();
    bp.heroe.skin_activa_manual = Some(alt_skin);
    bp.heroe.clip_activo_manual = Some("idle".to_string());
    bp.registrar_sustitucion_manual(
        ACCESSORY_SLOT_ID,
        Some(ACCESSORY_RASTER_ATTACHMENT_ID),
        Some([1.0, 0.0, 0.25, 1.0]),
    );
    bp.registrar_sustitucion_manual(
        "slot_headwear",
        Some("att_headwear_cap"),
        Some([0.0, 1.0, 0.0, 1.0]),
    );
    bp.pintar_celda_manual((5, 2), BIOME_SAND, "borde de arena manual")
        .expect("paint manual cell");
    bp
}

fn active_entry<'a>(
    state: &'a editor_model::rig_studio::RigStudioState,
    slot: &str,
) -> &'a editor_model::slots::SkinEntry {
    state
        .slot_rig
        .skin(&state.active_skin)
        .expect("active skin")
        .entry(&sid(slot))
        .expect("active skin entry")
}

#[test]
fn ac1_manual_adjustments_survive_regeneration_with_fixed_seed() {
    let bp = blueprint_con_ajustes();

    // Negative case first: the raw pre-blueprint behaviour (a
    // fresh generation applied as-is) does NOT carry the manual
    // tint — this is the loss AC1 exists to close.
    let fresh = generate_character_blueprint(&CharacterBlueprintParams::biped(42))
        .expect("fresh generation");
    let fresh_entry = active_entry(&fresh.state, ACCESSORY_SLOT_ID);
    let fresh_is_manual = fresh_entry.attachment.as_ref()
        == Some(&sid(ACCESSORY_RASTER_ATTACHMENT_ID))
        && fresh_entry
            .tint
            .is_some_and(|t| (t.r - 1.0).abs() < 1e-6 && (t.b - 0.25).abs() < 1e-6);
    assert!(
        !fresh_is_manual,
        "fresh generation must not carry the manual raster+tint (pre-blueprint loss)"
    );

    // Regenerate twice with the fixed seed through the blueprint.
    let gen_a = bp.generar().expect("regeneration A");
    let gen_b = bp.generar().expect("regeneration B");

    // Rig identity is seed-stable even with appearance changes.
    let bones_a: Vec<_> = gen_a
        .heroe
        .state
        .skeleton
        .bones
        .iter()
        .map(|b| b.id.clone())
        .collect();
    let bones_fresh: Vec<_> = fresh
        .state
        .skeleton
        .bones
        .iter()
        .map(|b| b.id.clone())
        .collect();
    assert_eq!(
        bones_a, bones_fresh,
        "manual appearance must not move the rig"
    );
    gen_a.heroe.state.validate().expect("rig validates");

    // Manual appearance survived: raster accessory + tint, cap +
    // tint, alternate skin active, idle clip active.
    let acc = active_entry(&gen_a.heroe.state, ACCESSORY_SLOT_ID);
    assert_eq!(acc.attachment, Some(sid(ACCESSORY_RASTER_ATTACHMENT_ID)));
    let tint = acc.tint.expect("manual accessory tint");
    assert!((tint.r - 1.0).abs() < 1e-6 && (tint.g).abs() < 1e-6 && (tint.b - 0.25).abs() < 1e-6);
    let head = active_entry(&gen_a.heroe.state, "slot_headwear");
    assert_eq!(head.attachment, Some(sid("att_headwear_cap")));
    assert!(head.tint.is_some_and(|t| (t.g - 1.0).abs() < 1e-6));
    assert_eq!(
        gen_a.heroe.state.active_skin.as_str(),
        bp.heroe.skin_activa_manual.as_deref().unwrap()
    );
    assert_eq!(gen_a.heroe.state.active_clip.as_deref(), Some("idle"));

    // Determinism: both regenerations are byte-identical.
    let bytes_a = serde_json::to_vec(&gen_a.heroe.state).expect("rig bytes a");
    let bytes_b = serde_json::to_vec(&gen_b.heroe.state).expect("rig bytes b");
    assert_eq!(bytes_a, bytes_b, "same seed + blueprint => identical rig");
    assert_eq!(gen_a.mundo.world_hash(), gen_b.mundo.world_hash());

    // Manual world cell survived regeneration (World Studio
    // override policy) and the tile layer was re-derived.
    assert_eq!(gen_a.mundo.value_at(5, 2), BIOME_SAND);
    gen_a.mundo.validate().expect("world validates");
    assert_eq!(
        gen_a.mundo.tile_layer.tileset_id.as_str(),
        bp.arte.tileset_id
    );

    // Out-of-grid paint is a typed refusal, not a silent clamp.
    let mut bp2 = NivelBlueprint::nuevo(42);
    assert!(
        bp2.pintar_celda_manual((99, 0), BIOME_SAND, "fuera")
            .is_err(),
        "out-of-grid manual paint must fail loud"
    );
}

#[test]
fn ac1_references_validate_after_save_and_reopen() {
    let dir = TempDir::new("reopen");
    let bp = blueprint_con_ajustes();
    let request = NivelRequest::new(dir.path().to_path_buf());
    let report = crear_nivel(&request, &bp).expect("level creation");

    assert!(
        report.ajuste_manual_preservado,
        "report must prove preservation"
    );
    assert!(report.referencias.atlas_ok);
    assert!(report.referencias.rig_ok);
    assert!(report.referencias.animacion_ok);
    assert!(report.referencias.tilemap_ok);
    assert_eq!(report.referencias.clip_activo.as_deref(), Some("idle"));

    // Reopen through a fresh service: every reference resolves
    // from the stored document, not from session memory.
    let service = SceneService::open_project(dir.path()).expect("reopen service");
    let (_, doc) = service.open(&report.scene_path).expect("reopen scene");

    let rig = doc.rig_studio().expect("stored rig");
    rig.validate().expect("stored rig validates");
    let acc = active_entry(&rig, ACCESSORY_SLOT_ID);
    assert_eq!(acc.attachment, Some(sid(ACCESSORY_RASTER_ATTACHMENT_ID)));
    assert!(acc.tint.is_some());
    let clip_names: Vec<&str> = rig.clips.iter().map(|c| c.name.as_str()).collect();
    assert!(
        clip_names.contains(&"idle") && clip_names.contains(&"walk"),
        "{clip_names:?}"
    );
    assert_eq!(rig.active_clip.as_deref(), Some("idle"));

    let world_state = doc.world_studio().expect("stored world state");
    let world = editor_model::world_studio::regenerate_from_state(&world_state)
        .expect("regenerate stored world");
    assert_eq!(world.value_at(5, 2), BIOME_SAND, "manual cell after reopen");
    world.validate().expect("reopened world validates");
    assert_eq!(world.tile_layer.tileset_id.as_str(), bp.arte.tileset_id);

    // The blueprint record round-trips verbatim through disk.
    let stored: NivelBlueprint = serde_json::from_value(
        doc.extension_data
            .get(BLUEPRINT_KEY)
            .expect("blueprint record stored")
            .clone(),
    )
    .expect("stored blueprint parses");
    assert_eq!(stored, bp);

    // Atlas + Lab references from a fresh generation.
    let generado = bp.generar().expect("generation for references");
    let refs = validar_referencias(&bp, &generado).expect("reference validation");
    assert!(refs.atlas_ok && refs.rig_ok && refs.animacion_ok && refs.tilemap_ok);
    assert_eq!(refs.tileset_id, bp.arte.tileset_id);
    generado.lab.validate().expect("lab scenario validates");
    assert_eq!(generado.lab_fingerprint, report.lab_fingerprint);
    let semilla_pickups = generado
        .lab
        .behaviors
        .iter()
        .filter(|b| {
            matches!(
                b,
                editor_model::gameplay_lab::LabBehaviorSpec::ResourcePickup { resource, amount, .. }
                if resource == "semilla" && *amount == 1
            )
        })
        .count();
    assert_eq!(semilla_pickups, 3);
}

fn eventos_victoria() -> Vec<EventoRecorrido> {
    vec![
        EventoRecorrido::Semilla {
            semilla: SEMILLA_IDS[0].into(),
            evento: 1,
        },
        // Same event delivered twice: must count once (AC3).
        EventoRecorrido::Semilla {
            semilla: SEMILLA_IDS[0].into(),
            evento: 1,
        },
        EventoRecorrido::Semilla {
            semilla: SEMILLA_IDS[1].into(),
            evento: 2,
        },
        // Premature exit: blocked, not an answer.
        EventoRecorrido::Salida,
        EventoRecorrido::Semilla {
            semilla: SEMILLA_IDS[2].into(),
            evento: 3,
        },
        EventoRecorrido::Salida,
        // Second exit attempt: already answered, no second response.
        EventoRecorrido::Salida,
    ]
}

#[test]
fn ac2_ac3_win_and_defeat_routes_replay_identically() {
    let win_a: InformeRecorrido = evaluar_recorrido(&eventos_victoria(), &SEMILLA_IDS);
    let win_b = evaluar_recorrido(&eventos_victoria(), &SEMILLA_IDS);
    assert_eq!(win_a, win_b, "pure route replay must be identical");
    assert_eq!(win_a.resultado, ResultadoRuta::Victoria);
    assert_eq!(win_a.confirmadas_distintas, 3);
    assert_eq!(win_a.duplicados_ignorados, 1);
    assert_eq!(
        win_a.respuestas_salida, 1,
        "exit answers exactly once (AC3)"
    );
    assert_eq!(win_a.salida_bloqueada_veces, 1);

    let defeat: Vec<EventoRecorrido> = vec![
        EventoRecorrido::Semilla {
            semilla: SEMILLA_IDS[0].into(),
            evento: 1,
        },
        EventoRecorrido::Hazard,
        EventoRecorrido::Semilla {
            semilla: SEMILLA_IDS[1].into(),
            evento: 2,
        },
        EventoRecorrido::Salida,
    ];
    let lose_a = evaluar_recorrido(&defeat, &SEMILLA_IDS);
    let lose_b = evaluar_recorrido(&defeat, &SEMILLA_IDS);
    assert_eq!(lose_a, lose_b);
    assert_eq!(lose_a.resultado, ResultadoRuta::Derrota);
    assert_eq!(
        lose_a.confirmadas_distintas, 1,
        "events after defeat do not count"
    );
    assert_eq!(lose_a.respuestas_salida, 0);

    // Gate unit surface: duplicate confirmation and repeated
    // exit attempts never double-count or double-answer.
    let mut gate = GateSemillas::nuevo(&SEMILLA_IDS);
    assert_eq!(gate.confirmar(SEMILLA_IDS[0], 7), Ok(()));
    assert_eq!(
        gate.confirmar(SEMILLA_IDS[0], 7),
        Ok(()),
        "duplicate event is a no-op"
    );
    assert_eq!(gate.total_confirmado(), 1);
    assert_eq!(
        gate.intentar_salida(),
        RespuestaSalida::Bloqueada { confirmadas: 1 }
    );
    assert!(
        gate.confirmar("semilla_9", 9).is_err(),
        "unknown seed must fail loud"
    );
    gate.confirmar(SEMILLA_IDS[1], 8).expect("seed 1");
    gate.confirmar(SEMILLA_IDS[2], 9).expect("seed 2");
    assert_eq!(gate.intentar_salida(), RespuestaSalida::AbiertaUnaVez);
    assert_eq!(gate.intentar_salida(), RespuestaSalida::YaAbierta);
    assert_eq!(gate.total_confirmado(), 3);
}

#[test]
fn ac2_gallery_instantiates_fixture_and_replays_routes() {
    let root = repo_root();
    let dir = TempDir::new("gallery");
    let service = SceneService::open_project(dir.path()).expect("gallery service");

    let entry = service
        .gallery_describe(&root, "gallery.nivel-editable")
        .expect("gallery describe");
    assert!(
        entry.resolves,
        "gallery entry must resolve: {:?}",
        entry.notes
    );

    let outcome = service
        .gallery_instantiate(
            &root,
            &GalleryInstantiateRequest {
                entry_id: "gallery.nivel-editable".to_string(),
                preview: GalleryPreviewRequest {
                    params: None,
                    seed: None,
                    target_path: Some("scenes/nivel622-gallery.scene.json".to_string()),
                },
            },
        )
        .expect("gallery instantiate");
    assert_eq!(outcome.installed_id, "nivel622-main");

    let (_, doc) = service
        .open("scenes/nivel622-gallery.scene.json")
        .expect("open instantiated scene");
    let seed_ids: Vec<&str> = doc
        .entities
        .iter()
        .filter(|e| e.name == "Pickup")
        .map(|e| e.id.as_str())
        .collect();
    assert_eq!(seed_ids.len(), 3, "three seeds: {seed_ids:?}");
    assert!(doc.entities.iter().any(|e| e.name == "Goal"), "exit entity");
    assert!(
        doc.entities.iter().any(|e| e.name == "Hazard"),
        "hazard entity"
    );
    assert!(
        doc.rig_studio().is_some(),
        "instantiated scene carries the hero rig"
    );

    // Routes replay over the gallery-instantiated identities.
    let required: Vec<&str> = seed_ids.iter().copied().collect();
    let win = evaluar_recorrido(
        &eventos_victoria(),
        &required.iter().copied().collect::<Vec<_>>(),
    );
    assert_eq!(win.resultado, ResultadoRuta::Victoria);
    assert_eq!(win.respuestas_salida, 1);

    // A second project instantiates again and replays the
    // defeat route identically (repeatable in the gallery).
    let dir2 = TempDir::new("gallery2");
    let service2 = SceneService::open_project(dir2.path()).expect("service 2");
    service2
        .gallery_instantiate(
            &root,
            &GalleryInstantiateRequest {
                entry_id: "gallery.nivel-editable".to_string(),
                preview: GalleryPreviewRequest {
                    params: None,
                    seed: None,
                    target_path: None,
                },
            },
        )
        .expect("second gallery instantiate");
    let (_, doc2) = service2
        .open("scenes/nivel622.scene.json")
        .expect("open second instantiation");
    assert_eq!(doc2.scene_id, "nivel622-main");
    let lose: Vec<EventoRecorrido> = vec![
        EventoRecorrido::Semilla {
            semilla: seed_ids[0].into(),
            evento: 1,
        },
        EventoRecorrido::Hazard,
    ];
    assert_eq!(
        evaluar_recorrido(&lose, &required),
        InformeRecorrido {
            resultado: ResultadoRuta::Derrota,
            confirmadas_distintas: 1,
            duplicados_ignorados: 0,
            respuestas_salida: 0,
            salida_bloqueada_veces: 0,
        }
    );
}

#[test]
fn binary_creates_level_from_foreign_cwd() {
    let dir = TempDir::new("binary");
    let out = Command::new(env!("CARGO_BIN_EXE_nivel-editable"))
        .args(["--project-dir", dir.path().to_str().expect("utf8 dir")])
        .args(["--seed", "42"])
        .current_dir(std::env::temp_dir())
        .output()
        .expect("run nivel-editable binary");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "nivel binary failed: status={} stdout={stdout} stderr={stderr}",
        out.status
    );
    for needle in [
        "slot.heroe=",
        "slot.arte=",
        "slot.recorrido=",
        "slot.objetivo=",
        "ajuste_manual_preservado=true",
        "ruta_victoria=win",
        "ruta_derrota=lose_hazard",
        "respuestas_salida=1",
        "OK nivel editable",
    ] {
        assert!(
            stdout.contains(needle),
            "missing '{needle}' in stdout: {stdout}"
        );
    }
    assert!(
        dir.path().join("scenes/nivel622.scene.json").is_file(),
        "binary must create the level scene under the argument project dir"
    );
}
