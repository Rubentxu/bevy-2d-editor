//! `entrenamiento` binary (TASK-631, KIT-04): thin CLI over
//! [`rust_consumer::segundo_juego`]. Creates the training
//! project (TASK-622 blueprint level + stopwatch/checkpoint/
//! menu record) in-process, prints the timed authoring steps
//! and first authoring error (AC3), then drives one attempt
//! over the shared gate: collect, checkpoint, hazard-restore,
//! exit-once and return-to-menu without any campaign.
//!
//! With `--features pantalla-bevy` it also drives the shared
//! TASK-630 screen stack (pause freezes the stopwatch,
//! settings returns to pause, quit returns to the menu).

use std::path::PathBuf;
use std::process::ExitCode;

use rust_consumer::nivel::RespuestaSalida;
use rust_consumer::segundo_juego::{
    Entrenamiento, EntrenamientoRequest, FaseEntrenamiento, crear_entrenamiento,
    semillas_entrenamiento,
};

fn usage() -> ! {
    eprintln!(
        "usage: entrenamiento --project-dir <dir> [--seed <u64>] \
         [--scene-path <path>] [--scene-id <id>]"
    );
    std::process::exit(2);
}

fn parse_args() -> EntrenamientoRequest {
    let mut project_dir: Option<PathBuf> = None;
    let mut seed: u64 = 631;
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
    let dir = project_dir.unwrap_or_else(|| usage());
    let mut req = EntrenamientoRequest::new(dir);
    req.seed = seed;
    if let Some(p) = scene_path {
        req.scene_path = p;
    }
    if let Some(id) = scene_id {
        req.scene_id = id;
    }
    req
}

fn main() -> ExitCode {
    match run(parse_args()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("entrenamiento: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(request: EntrenamientoRequest) -> Result<(), String> {
    let report = crear_entrenamiento(&request)?;
    println!("scene_path={}", report.scene_path);
    println!("scene_id={}", report.scene_id);
    println!("seed={}", report.seed);
    println!("blueprint_fingerprint={}", report.blueprint_fingerprint);
    println!("final_revision={}", report.final_revision);
    println!("entity_count={}", report.entity_count);
    println!("cronometro_hz={}", report.cronometro_hz);
    println!(
        "checkpoint_inicial={:.0},{:.0}",
        report.checkpoint_inicial.0, report.checkpoint_inicial.1
    );
    for paso in &report.pasos {
        println!("paso.{}={}ms", paso.paso, paso.milisegundos);
    }
    println!(
        "primer_error_autoria={} [{}] {}",
        report.primer_error_autoria.paso,
        report.primer_error_autoria.codigo,
        report.primer_error_autoria.mensaje
    );
    println!(
        "revision_tras_errores_estable={}",
        report.revision_tras_errores_estable
    );
    println!(
        "salto={:?} jump_velocity={:?} procedencia={}",
        report.medicion.salto.mode,
        report.medicion.salto.jump_velocity,
        report.medicion.salto.provenance
    );
    println!(
        "superficies={} recogibles={} apice_simulado={:.2} apoya={}",
        report.medicion.superficies.join(","),
        report.medicion.recogibles.join(","),
        report.medicion.apice_simulado,
        report.medicion.salto_simulado_apoya
    );

    // One attempt over the shared gate (no campaign involved).
    let seeds = semillas_entrenamiento();
    let mut run = Entrenamiento::nuevo(
        &seeds.iter().map(String::as_str).collect::<Vec<_>>(),
        report.checkpoint_inicial,
    );
    run.iniciar_intento();
    run.avanzar_tiempo(600);
    run.registrar_semilla(&seeds[0])?;
    run.mover_a(0.0, report.checkpoint_inicial.1);
    run.tocar_checkpoint();
    run.registrar_semilla(&seeds[1])?;
    let restored = run.al_peligro();
    run.avanzar_tiempo(300);
    let blocked = run.intentar_salida();
    run.registrar_semilla(&seeds[1])?;
    run.registrar_semilla(&seeds[2])?;
    let opened = run.intentar_salida();
    let again = run.intentar_salida();
    println!(
        "intento.checkpoint_restaurado={} confirmadas_tras_restaurar_y_salida={} salida_bloqueada={:?} salida={:?} repetida={:?}",
        restored,
        run.total_confirmado(),
        blocked,
        opened,
        again
    );
    println!(
        "intento.tiempo={} ticks={} respuestas_salida={}",
        run.cronometro().formato(),
        run.cronometro().ticks(),
        run.respuestas_salida()
    );
    if opened != RespuestaSalida::AbiertaUnaVez
        || again != RespuestaSalida::YaAbierta
        || !restored
    {
        return Err("attempt route did not match the shared-gate contract".to_string());
    }

    #[cfg(feature = "pantalla-bevy")]
    {
        let mut pila = Entrenamiento::pila_pantallas()?;
        let mut demo = Entrenamiento::nuevo(
            &seeds.iter().map(String::as_str).collect::<Vec<_>>(),
            report.checkpoint_inicial,
        );
        demo.iniciar_intento();
        demo.avanzar_tiempo(120);
        pila.escape().map_err(|e| e.to_string())?;
        demo.sincronizar_pila(&mut pila);
        demo.avanzar_tiempo(600); // frozen under pause
        let frozen_ticks = demo.cronometro().ticks();
        pila.move_focus(1);
        pila.activate_focused().map_err(|e| e.to_string())?; // -> settings
        demo.sincronizar_pila(&mut pila);
        pila.escape().map_err(|e| e.to_string())?; // settings -> pause
        demo.sincronizar_pila(&mut pila);
        pila.move_focus(1); // pause focus remembered on settings; -> quit
        pila.activate_focused().map_err(|e| e.to_string())?;
        let accion = demo.sincronizar_pila(&mut pila);
        println!(
            "pantalla.pausa_congela={} ticks={} accion={:?} fase_final={} pila_top={}",
            frozen_ticks == 120,
            demo.cronometro().ticks(),
            accion,
            match demo.fase() {
                FaseEntrenamiento::Jugando => "jugando",
                FaseEntrenamiento::Pausado => "pausado",
                FaseEntrenamiento::EnMenu => "en_menu",
            },
            pila.top()
        );
        if accion.as_deref() != Some(rust_consumer::segundo_juego::ACCION_SALIR_A_MENU)
            || demo.fase() != FaseEntrenamiento::EnMenu
            || frozen_ticks != 120
        {
            return Err("pause-stack demo did not match the TASK-630 contract".to_string());
        }
    }

    run.retornar_al_menu();
    println!(
        "menu.fase={} tiempo={} confirmadas={}",
        match run.fase() {
            FaseEntrenamiento::Jugando => "jugando",
            FaseEntrenamiento::Pausado => "pausado",
            FaseEntrenamiento::EnMenu => "en_menu",
        },
        run.cronometro().formato(),
        run.total_confirmado()
    );
    println!("OK entrenamiento: cronometro, checkpoint y retorno a menu sin campana");
    Ok(())
}
