//! `nivel-editable` binary (TASK-622, KIT-03 R22): thin CLI over
//! [`rust_consumer:nivel`]. Derives the parametrized blueprint
//! (hero/arte/recorrido/objetivo slots), registers demonstrative
//! manual adjustments, regenerates with the fixed seed, creates
//! the editable scene in-process and prints the slot summary,
//! the after-save reference verdicts and the pure win/defeat
//! route replays.
//!
//! Play the created scene with the shipped runner afterwards:
//! `play-scene --scene <scene.json> --inputs "<tokens>" --trace`
//! (win/defeat scripts in `fixtures/`, evidence in README.md).

use std::path::PathBuf;
use std::process::ExitCode;

use editor_model::character_blueprint::ACCESSORY_RASTER_ATTACHMENT_ID;
use editor_model::character_blueprint::ACCESSORY_SLOT_ID;
use editor_model::world_studio::BIOME_SAND;
use rust_consumer::nivel::{
    EventoRecorrido, NivelBlueprint, NivelRequest, ResultadoRuta, SEMILLA_IDS, crear_nivel,
    evaluar_recorrido,
};

fn usage() -> ! {
    eprintln!(
        "usage: nivel-editable --project-dir <dir> [--seed <u64>] \
         [--scene-path <path>] [--scene-id <id>]"
    );
    std::process::exit(2);
}

fn parse_args() -> (PathBuf, u64, Option<String>, Option<String>) {
    let mut project_dir: Option<PathBuf> = None;
    let mut seed: u64 = 42;
    let mut scene_path: Option<String> = None;
    let mut scene_id: Option<String> = None;
    let mut args = std::env::args().skip(1).peekable();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--project-dir" | "--seed" | "--scene-path" | "--scene-id" => {
                let value = args.next().unwrap_or_else(|| {
                    eprintln!("missing value for {arg}");
                    usage();
                });
                match arg.as_str() {
                    "--project-dir" => project_dir = Some(PathBuf::from(value)),
                    "--seed" => {
                        seed = value.parse().unwrap_or_else(|_| {
                            eprintln!("invalid --seed {value}");
                            usage();
                        })
                    }
                    "--scene-path" => scene_path = Some(value),
                    "--scene-id" => scene_id = Some(value),
                    _ => unreachable!(),
                }
            }
            other if !other.starts_with('-') && project_dir.is_none() => {
                project_dir = Some(PathBuf::from(other));
            }
            other => {
                eprintln!("unknown argument {other}");
                usage();
            }
        }
    }
    (
        project_dir.unwrap_or_else(|| usage()),
        seed,
        scene_path,
        scene_id,
    )
}

fn main() -> ExitCode {
    let (project_dir, seed, scene_path, scene_id) = parse_args();
    match run(project_dir, seed, scene_path, scene_id) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("nivel-editable: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(
    project_dir: PathBuf,
    seed: u64,
    scene_path: Option<String>,
    scene_id: Option<String>,
) -> Result<(), String> {
    // Blueprint + demonstrative manual adjustments (registered,
    // so regeneration with the same seed must preserve them).
    let mut blueprint = NivelBlueprint::nuevo(seed);
    let gen0 = blueprint.generar()?;
    let alt_skin = gen0
        .heroe
        .state
        .slot_rig
        .skins
        .iter()
        .find(|s| s.id != gen0.heroe.state.active_skin)
        .map(|s| s.id.as_str().to_string());
    blueprint.heroe.skin_activa_manual = alt_skin;
    blueprint.heroe.clip_activo_manual = Some("idle".to_string());
    blueprint.registrar_sustitucion_manual(
        ACCESSORY_SLOT_ID,
        Some(ACCESSORY_RASTER_ATTACHMENT_ID),
        Some([1.0, 0.0, 0.25, 1.0]),
    );
    blueprint.registrar_sustitucion_manual(
        "slot_headwear",
        Some("att_headwear_cap"),
        Some([0.0, 1.0, 0.0, 1.0]),
    );
    blueprint.pintar_celda_manual((5, 2), BIOME_SAND, "borde de arena manual")?;

    let mut request = NivelRequest::new(project_dir);
    if let Some(p) = scene_path {
        request.scene_path = p;
    }
    if let Some(id) = scene_id {
        request.scene_id = id;
    }
    let report = crear_nivel(&request, &blueprint)?;

    println!("scene_path={}", report.scene_path);
    println!("scene_id={}", report.scene_id);
    println!("seed={}", report.seed);
    println!("blueprint_fingerprint={}", report.blueprint_fingerprint);
    println!("lab_fingerprint={}", report.lab_fingerprint);
    println!("final_revision={}", report.final_revision);
    println!("entity_count={}", report.entity_count);
    println!(
        "slot.heroe=character_biped(build={} palette_override={:?} manuales={} skin={:?} clip={:?})",
        blueprint.heroe.build,
        blueprint.heroe.palette_override,
        blueprint.heroe.sustituciones_manuales.len(),
        blueprint.heroe.skin_activa_manual,
        blueprint.heroe.clip_activo_manual,
    );
    println!(
        "slot.arte=atlas(frames={} tileset={})",
        blueprint.arte.frames.join(","),
        blueprint.arte.tileset_id
    );
    println!(
        "slot.recorrido=fragment(platforms={} level_width={} enemy_speed={})+world({}x{} overrides={})",
        blueprint.recorrido.platform_count,
        blueprint.recorrido.level_width,
        blueprint.recorrido.enemy_speed,
        blueprint
            .recorrido
            .world_state
            .params
            .as_ref()
            .map(|p| p.width)
            .unwrap_or(0),
        blueprint
            .recorrido
            .world_state
            .params
            .as_ref()
            .map(|p| p.height)
            .unwrap_or(0),
        blueprint.recorrido.world_state.overrides.len(),
    );
    println!(
        "slot.objetivo=lab(gameplay-lab.scenario recurso={} total={} salida={})",
        blueprint.objetivo.recurso,
        blueprint.objetivo.total_semillas,
        blueprint.objetivo.entidad_salida,
    );
    println!(
        "atlas_ok={} frames={}",
        report.referencias.atlas_ok, report.referencias.atlas_frames
    );
    println!(
        "rig_ok={} huesos={}",
        report.referencias.rig_ok, report.referencias.rig_huesos
    );
    println!(
        "animacion_ok={} clips={} clip_activo={:?}",
        report.referencias.animacion_ok,
        report.referencias.clips.join(","),
        report.referencias.clip_activo,
    );
    println!(
        "tilemap_ok={} tileset={} celdas_solidas={}",
        report.referencias.tilemap_ok,
        report.referencias.tileset_id,
        report.referencias.tile_celdas_solidas,
    );
    println!(
        "ajuste_manual_preservado={}",
        report.ajuste_manual_preservado
    );

    // Pure route replays over the level identities (AC2/AC3).
    let win_events = vec![
        EventoRecorrido::Semilla {
            semilla: SEMILLA_IDS[0].into(),
            evento: 1,
        },
        EventoRecorrido::Semilla {
            semilla: SEMILLA_IDS[0].into(),
            evento: 1,
        },
        EventoRecorrido::Semilla {
            semilla: SEMILLA_IDS[1].into(),
            evento: 2,
        },
        EventoRecorrido::Salida,
        EventoRecorrido::Semilla {
            semilla: SEMILLA_IDS[2].into(),
            evento: 3,
        },
        EventoRecorrido::Salida,
        EventoRecorrido::Salida,
    ];
    let win = evaluar_recorrido(&win_events, &SEMILLA_IDS);
    let lose_events = vec![
        EventoRecorrido::Semilla {
            semilla: SEMILLA_IDS[0].into(),
            evento: 1,
        },
        EventoRecorrido::Hazard,
        EventoRecorrido::Semilla {
            semilla: SEMILLA_IDS[1].into(),
            evento: 2,
        },
    ];
    let lose = evaluar_recorrido(&lose_events, &SEMILLA_IDS);
    println!(
        "ruta_victoria={}",
        if win.resultado == ResultadoRuta::Victoria {
            "win"
        } else {
            "no-win"
        }
    );
    println!(
        "ruta_derrota={}",
        if lose.resultado == ResultadoRuta::Derrota {
            "lose_hazard"
        } else {
            "no-lose"
        }
    );
    println!("confirmadas_distintas={}", win.confirmadas_distintas);
    println!("duplicados_ignorados={}", win.duplicados_ignorados);
    println!("respuestas_salida={}", win.respuestas_salida);
    println!("OK nivel editable creado: héroe, tres semillas y salida responden una vez");
    Ok(())
}
