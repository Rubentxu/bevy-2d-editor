//! TASK-631 (KIT-04) tests: LUMI's pieces serve a second game.
//!
//! - Reproduction: the original campaign scenes do not yet use
//!   the movement kit (legacy jump only, no colliders), and the
//!   pause stack was not consumable from this Bevy-free
//!   consumer (E0433, probed before the opt-in feature).
//! - AC1: training project and derived LUMI copy share the
//!   movement kit (`jump_control_report` / `platform_step`
//!   simulation), the logic kit (`GateSemillas` via
//!   `Entrenamiento`) and the pause stack (`ScreenStack`,
//!   feature `pantalla-bevy`) — no copied systems, no kit
//!   identifier depends on the first game's name.
//! - AC2: both open from a clean install (fresh temp dirs) with
//!   independent artifacts; the original project is only read
//!   and keeps its bytes/session startup surface.
//! - AC3: timed authoring steps, first authoring error and
//!   stopwatch readings recorded over the same typed
//!   `SceneService` surface the GUI uses (in-process; the
//!   browser gallery panel is NOT_RUN — see README).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use editor_application::scene_service::SceneService;
use editor_model::revision::revision_of_bytes;
use editor_model::schema::ComponentTypeId;
use rust_consumer::kit::JumpMode;
use rust_consumer::nivel::RespuestaSalida;
use rust_consumer::segundo_juego::{
    ACCION_SALIR_A_MENU, Cronometro, Entrenamiento, EntrenamientoRequest, FaseEntrenamiento,
    KIT_COMPARTIDO_ID, REGISTRO_KEY, abrir_y_medir, configuracion_pantallas, crear_entrenamiento,
    derivar_campana, semillas_entrenamiento,
};
use serde_json::Value;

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
            "rust-consumer-631-{tag}-{}-{n}-{nanos}",
            std::process::id()
        ));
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

fn campana_original() -> PathBuf {
    repo_root().join("examples/lumi/campana")
}

fn file_revision(path: &Path) -> String {
    revision_of_bytes(&std::fs::read(path).expect("read scene file"))
}

fn registro_kit(project: &Path, scene_rel: &str) -> String {
    let doc: Value = serde_json::from_slice(
        &std::fs::read(project.join(scene_rel)).expect("read scene json"),
    )
    .expect("parse scene json");
    // Canonical stored format flattens extension_data at the root.
    doc[REGISTRO_KEY]["kit"]
        .as_str()
        .expect("kit id in registro")
        .to_string()
}

/// Drive one attempt over the shared gate, exactly as both
/// projects do: distinct credits only, exit answers once.
fn drive_gate(requeridas: &[String], inicio: (f64, f64)) {
    let reqs: Vec<&str> = requeridas.iter().map(String::as_str).collect();
    let mut ent = Entrenamiento::nuevo(&reqs, inicio);
    ent.iniciar_intento();
    assert!(ent.registrar_semilla(&requeridas[0]).expect("first credit"));
    assert!(
        !ent.registrar_semilla(&requeridas[0]).expect("duplicate credit"),
        "duplicate delivery must not grow the distinct total"
    );
    assert_eq!(
        ent.intentar_salida(),
        RespuestaSalida::Bloqueada { confirmadas: 1 }
    );
    for id in &requeridas[1..] {
        assert!(ent.registrar_semilla(id).expect("credit"), "credit {id}");
    }
    assert_eq!(ent.intentar_salida(), RespuestaSalida::AbiertaUnaVez);
    assert_eq!(ent.intentar_salida(), RespuestaSalida::YaAbierta);
    assert_eq!(ent.respuestas_salida(), 1);
    assert!(
        ent.registrar_semilla("__nope__").is_err(),
        "unknown collectible must fail loud from the shared gate"
    );
}

/// Reproduction (pre-migration state): the original campaign
/// hero is legacy-only and no static surface carries a kit
/// collider, so the movement kit reports `Legacy` and an empty
/// surface set. The derived copy closes exactly this gap.
#[test]
fn original_lumi_aun_no_usa_el_kit_de_movimiento() {
    let dir = campana_original();
    let file = dir.join("scenes/nivel-1.scene.json");
    let before = file_revision(&file);
    let medida = abrir_y_medir(&dir, "scenes/nivel-1.scene.json", "player")
        .expect("open original nivel-1 read-only");
    assert_eq!(medida.salto.mode, JumpMode::Legacy);
    assert_eq!(medida.salto.jump_velocity, None);
    assert!(
        medida.superficies.is_empty(),
        "original surfaces must have no kit colliders yet: {:?}",
        medida.superficies
    );
    assert_eq!(medida.recogibles.len(), 3);
    assert_eq!(
        file_revision(&file),
        before,
        "opening the original project must write nothing"
    );
}

/// AC1 (motion + logic): training and derived copy measure
/// through the same kit functions and credit through the same
/// gate; the derived scene-by-scene cotejo shows only the kit
/// additions over byte-value-identical untouched entities.
#[test]
fn ac1_ambos_proyectos_usan_el_mismo_kit() {
    // Training, created fresh in a clean temp install.
    let train_dir = TempDir::new("ac1-training");
    let report = crear_entrenamiento(&EntrenamientoRequest::new(
        train_dir.path().to_path_buf(),
    ))
    .expect("create training project");
    assert_eq!(report.medicion.salto.mode, JumpMode::Profile);
    assert_eq!(report.medicion.salto.jump_velocity, Some(650.0));
    assert!(report.medicion.superficies.contains(&"ground".to_string()));
    assert!(report.medicion.salto_simulado_apoya, "training jump lands");
    assert_eq!(report.medicion.recogibles, semillas_entrenamiento());
    assert_eq!(
        registro_kit(train_dir.path(), &report.scene_path),
        KIT_COMPARTIDO_ID
    );
    drive_gate(
        &semillas_entrenamiento(),
        report.checkpoint_inicial,
    );

    // Derived copy, migrated onto a fresh temp dir.
    let derived_dir = TempDir::new("ac1-derived");
    let informe = derivar_campana(&campana_original(), derived_dir.path())
        .expect("derive campaign copy");
    assert_eq!(informe.filas.len(), 8);
    assert_eq!(informe.kit, KIT_COMPARTIDO_ID);
    assert!(informe.nota_origen.contains("pre-TASK-633"));
    for fila in &informe.filas {
        assert_eq!(fila.entidades_derivadas, fila.entidades_origen, "{}", fila.escena);
        assert_ne!(fila.hash_derivado, fila.hash_origen, "{} migrated", fila.escena);
        assert!(
            fila.entidades_sin_cambio >= fila.entidades_origen.saturating_sub(fila.entidades_migradas.len()),
            "{}: untouched entities must compare identical",
            fila.escena
        );
        assert!(
            fila.entidades_migradas.contains(&"player".to_string()),
            "{}: hero migrated into the kit",
            fila.escena
        );
        assert!(
            fila.componentes_anadidos.iter().any(|a| a == "player/game.PlatformProfile"),
            "{}: profile added",
            fila.escena
        );
    }
    let nivel1 = abrir_y_medir(derived_dir.path(), "scenes/nivel-1.scene.json", "player")
        .expect("open derived nivel-1");
    assert_eq!(nivel1.salto.mode, JumpMode::Profile);
    assert_eq!(nivel1.salto.jump_velocity, Some(650.0));
    assert!(nivel1.superficies.contains(&"ground".to_string()));
    assert!(nivel1.superficies.contains(&"platform_0".to_string()));
    assert!(nivel1.salto_simulado_apoya, "derived jump lands on kit surfaces");
    assert_eq!(
        registro_kit(derived_dir.path(), "scenes/nivel-1.scene.json"),
        KIT_COMPARTIDO_ID
    );
    drive_gate(&nivel1.recogibles, nivel1.salida_heroe);

    let nivel8 = abrir_y_medir(derived_dir.path(), "scenes/nivel-8.scene.json", "player")
        .expect("open derived nivel-8");
    assert_eq!(nivel8.salto.mode, JumpMode::Profile);
    assert_eq!(nivel8.recogibles.len(), 4);
}

/// AC1 (pause screen): the very same TASK-630 stack config
/// drives both projects. Escape opens pause (stopwatch
/// frozen), settings pushes over pause and closes back to it,
/// and the quit host action returns to the menu with the
/// attempt discarded — no campaign advance exists to invoke.
#[cfg(feature = "pantalla-bevy")]
#[test]
fn ac1_pausa_es_la_misma_pila_en_ambos_proyectos() {
    use rust_consumer::segundo_juego::Entrenamiento as Ent;

    // Shape parity with the TASK-630 product default: same
    // screens/transitions; only the quit action is renamed.
    let ours: editor_bevy::ScreenFlowConfig =
        serde_json::from_value(configuracion_pantallas()).expect("config parses");
    editor_bevy::validate_config(&ours).expect("shared config validates");
    let default = editor_bevy::default_config();
    let screen_ids = |c: &editor_bevy::ScreenFlowConfig| {
        c.screens.iter().map(|s| s.id.clone()).collect::<Vec<_>>()
    };
    assert_eq!(screen_ids(&ours), screen_ids(&default));
    assert_eq!(ours.transitions, default.transitions);
    assert_eq!(ours.root, default.root);

    fn drive(requeridas: &[String], inicio: (f64, f64)) -> Vec<String> {
        let reqs: Vec<&str> = requeridas.iter().map(String::as_str).collect();
        let mut pila = Ent::pila_pantallas().expect("shared stack builds");
        let mut ent = Ent::nuevo(&reqs, inicio);
        ent.iniciar_intento();
        ent.avanzar_tiempo(120);
        let mut trace = vec![format!("{:?}", pila.phase())];

        pila.escape().expect("escape opens pause");
        assert_eq!(ent.sincronizar_pila(&mut pila), None);
        trace.push(format!("{:?}", pila.phase()));
        assert_eq!(ent.fase(), FaseEntrenamiento::Pausado);
        ent.avanzar_tiempo(600);
        assert_eq!(ent.cronometro().ticks(), 120, "pause freezes the stopwatch");

        pila.move_focus(1); // resume -> settings
        pila.activate_focused().expect("push settings");
        ent.sincronizar_pila(&mut pila);
        trace.push(format!("{:?}", pila.phase()));
        assert_eq!(ent.fase(), FaseEntrenamiento::Pausado);

        pila.escape().expect("settings escape pops to pause");
        ent.sincronizar_pila(&mut pila);
        trace.push(format!("{:?}", pila.phase()));
        assert_eq!(pila.top(), "pause", "closing settings returns to pause");

        pila.move_focus(1); // remembered focus (settings) -> quit
        assert_eq!(pila.focused_item(), Some("quit"));
        pila.activate_focused().expect("host quit action");
        let accion = ent.sincronizar_pila(&mut pila);
        assert_eq!(accion.as_deref(), Some(ACCION_SALIR_A_MENU));
        trace.push(format!("{:?}", ent.fase()));
        assert_eq!(ent.fase(), FaseEntrenamiento::EnMenu);
        assert_eq!(ent.cronometro().ticks(), 0, "menu discards the attempt");
        assert_eq!(ent.total_confirmado(), 0);
        assert_eq!(pila.top(), "playing");
        assert_eq!(pila.depth(), 1);
        trace
    }

    let train_dir = TempDir::new("ac1-pause-training");
    let report = crear_entrenamiento(&EntrenamientoRequest::new(
        train_dir.path().to_path_buf(),
    ))
    .expect("create training");
    let derived_dir = TempDir::new("ac1-pause-derived");
    derivar_campana(&campana_original(), derived_dir.path()).expect("derive");
    let nivel1 = abrir_y_medir(derived_dir.path(), "scenes/nivel-1.scene.json", "player")
        .expect("measure derived");

    let trace_train = drive(&semillas_entrenamiento(), report.checkpoint_inicial);
    let trace_derived = drive(&nivel1.recogibles, nivel1.salida_heroe);
    assert_eq!(trace_train, trace_derived, "identical pause trace on both projects");
    assert_eq!(
        trace_train,
        vec!["Playing", "Paused", "Settings", "Paused", "EnMenu"]
    );
}

/// AC2: clean installs open independently; artifacts do not
/// leak across projects; derivation is deterministic and the
/// original campaign project keeps its exact bytes (editing
/// and startup surface preserved — derivation only reads it).
#[test]
fn ac2_instalaciones_limpias_con_artefactos_independientes() {
    let original_dir = campana_original();
    let original_file = original_dir.join("scenes/nivel-1.scene.json");
    let original_before = file_revision(&original_file);

    // Clean install #1: training project created from nothing.
    let train_dir = TempDir::new("ac2-training");
    assert!(!train_dir.path().exists(), "clean install starts absent");
    let report = crear_entrenamiento(&EntrenamientoRequest::new(
        train_dir.path().to_path_buf(),
    ))
    .expect("create training in clean dir");
    assert!(train_dir.path().join(&report.scene_path).is_file());

    // Clean install #2: derived copy in another absent dir.
    let derived_dir = TempDir::new("ac2-derived");
    assert!(!derived_dir.path().exists());
    let informe = derivar_campana(&original_dir, derived_dir.path()).expect("derive");
    assert_eq!(informe.filas.len(), 8);
    for fila in &informe.filas {
        let medida = abrir_y_medir(
            derived_dir.path(),
            &format!("scenes/{}", fila.archivo),
            "player",
        )
        .expect("open every derived scene from the clean install");
        assert!(!medida.recogibles.is_empty(), "{} has pickups", fila.escena);
        assert_eq!(medida.salto.mode, JumpMode::Profile, "{} on the kit", fila.escena);
    }
    // Deterministic: re-deriving to a second clean dir yields
    // the identical cotejo hashes.
    let derived2_dir = TempDir::new("ac2-derived-2");
    let informe2 = derivar_campana(&original_dir, derived2_dir.path()).expect("re-derive");
    let pairs1: Vec<_> = informe
        .filas
        .iter()
        .map(|f| (f.escena.clone(), f.hash_derivado.clone()))
        .collect();
    let pairs2: Vec<_> = informe2
        .filas
        .iter()
        .map(|f| (f.escena.clone(), f.hash_derivado.clone()))
        .collect();
    assert_eq!(pairs1, pairs2, "derivation must be deterministic");

    // Independence: editing the training artifact leaves the
    // derived artifact and the original byte-identical.
    let train_file = train_dir.path().join(&report.scene_path);
    let derived_file = derived_dir.path().join("scenes/nivel-1.scene.json");
    let train_before = file_revision(&train_file);
    let derived_before = file_revision(&derived_file);
    let svc = SceneService::open_project(train_dir.path()).expect("training service");
    let info = svc.get(&report.scene_path).expect("training get");
    svc.set_component_field(
        &report.scene_path,
        "hero",
        &ComponentTypeId::new("game.PlatformProfile"),
        "jump_velocity",
        serde_json::json!(700.0),
        Some(&info.revision),
    )
    .expect("author training jump_velocity");
    assert_ne!(file_revision(&train_file), train_before);
    assert_eq!(file_revision(&derived_file), derived_before);
    assert_eq!(file_revision(&original_file), original_before);

    // And editing the derived artifact leaves training alone.
    let train_after_edit = file_revision(&train_file);
    let svc_d = SceneService::open_project(derived_dir.path()).expect("derived service");
    let info_d = svc_d
        .get("scenes/nivel-1.scene.json")
        .expect("derived get");
    svc_d
        .set_component_field(
            "scenes/nivel-1.scene.json",
            "player",
            &ComponentTypeId::new("game.PlayerController"),
            "speed",
            serde_json::json!(210.0),
            Some(&info_d.revision),
        )
        .expect("author derived player speed");
    assert_ne!(file_revision(&derived_file), derived_before);
    assert_eq!(file_revision(&train_file), train_after_edit);
    assert_eq!(
        file_revision(&original_file),
        original_before,
        "the original campaign project must keep its exact bytes"
    );

    // Original project startup surface: a fresh service opens
    // and lists it (read-only) with stable identity.
    let svc_o = SceneService::open_project(&original_dir).expect("open original");
    let (info_o, _doc) = svc_o.open("scenes/nivel-1.scene.json").expect("open original scene");
    assert_eq!(info_o.scene_id, "nivel-1");
    assert_eq!(file_revision(&original_file), original_before);
}

/// AC3: timed manual steps, stopwatch readings across
/// pause/checkpoint/menu, and the first authoring error —
/// all recorded over the API Rust surface (same typed
/// `SceneService` operations the GUI issues).
#[test]
fn ac3_tiempos_pasos_y_primer_error() {
    let dir = TempDir::new("ac3");
    let report = crear_entrenamiento(&EntrenamientoRequest::new(dir.path().to_path_buf()))
        .expect("create training");
    let names: Vec<&str> = report.pasos.iter().map(|p| p.paso.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "crear-nivel-blueprint-622",
            "registrar-entrenamiento-y-guardar",
            "sonda-primer-error-de-autoria",
            "reabrir-y-medir-con-kit",
        ]
    );
    assert_eq!(report.primer_error_autoria.codigo, "invalid_input");
    assert_eq!(
        report.primer_error_autoria.paso,
        "editar speed con texto"
    );
    assert!(report.revision_tras_errores_estable);

    // Stopwatch unit: pause freezes, ticks render as mm:ss.cc.
    let mut crono = Cronometro::nuevo();
    crono.avanzar(600);
    assert_eq!(crono.ticks(), 0, "stopped stopwatch does not count");
    crono.reanudar();
    crono.avanzar(600);
    crono.pausar();
    crono.avanzar(600);
    assert_eq!(crono.ticks(), 600);
    assert_eq!(crono.formato(), "00:10.00");
    assert_eq!(crono.segundos(), 10.0);

    // Attempt route over the shared gate with checkpoint:
    // the stopwatch is a split timer, not rewound by respawn.
    let seeds = semillas_entrenamiento();
    let reqs: Vec<&str> = seeds.iter().map(String::as_str).collect();
    let mut ent = Entrenamiento::nuevo(&reqs, report.checkpoint_inicial);
    ent.iniciar_intento();
    ent.avanzar_tiempo(600);
    assert!(ent.registrar_semilla(&seeds[0]).expect("seed 0"));
    ent.mover_a(0.0, report.checkpoint_inicial.1);
    ent.tocar_checkpoint();
    assert_eq!(
        ent.checkpoint().expect("checkpoint touched").tick_cronometro,
        600
    );
    assert!(ent.registrar_semilla(&seeds[1]).expect("seed 1"));
    assert!(ent.al_peligro(), "respawn at checkpoint");
    assert_eq!(ent.total_confirmado(), 1, "gate rebuilt from snapshot");
    assert_eq!(ent.posicion(), (0.0, report.checkpoint_inicial.1));
    ent.avanzar_tiempo(300);
    assert_eq!(ent.cronometro().ticks(), 900, "checkpoint does not rewind time");
    assert_eq!(ent.cronometro().formato(), "00:15.00");
    assert_eq!(
        ent.intentar_salida(),
        RespuestaSalida::Bloqueada { confirmadas: 1 }
    );

    // Hazard without a checkpoint restarts the attempt.
    let mut fresh = Entrenamiento::nuevo(&reqs, report.checkpoint_inicial);
    fresh.iniciar_intento();
    fresh.avanzar_tiempo(60);
    assert!(!fresh.al_peligro(), "no checkpoint -> full restart");
    assert_eq!(fresh.cronometro().ticks(), 0);

    // Menu return discards everything, without campaign.
    ent.retornar_al_menu();
    assert_eq!(ent.fase(), FaseEntrenamiento::EnMenu);
    assert_eq!(ent.cronometro().ticks(), 0);
    assert_eq!(ent.total_confirmado(), 0);
    assert!(ent.checkpoint().is_none());
}

/// AC3: the binaries are the operator-facing record of the
/// same runs (timed steps + first error + cotejo rows).
#[test]
fn ac3_binarios_desde_otra_cwd() {
    let dir = TempDir::new("ac3-bin-training");
    let out = Command::new(env!("CARGO_BIN_EXE_entrenamiento"))
        .args(["--project-dir", dir.path().to_str().expect("utf8 dir")])
        .current_dir(std::env::temp_dir())
        .output()
        .expect("run entrenamiento binary");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "entrenamiento binary failed: status={} stdout={stdout} stderr={stderr}",
        out.status
    );
    for needle in [
        "paso.crear-nivel-blueprint-622=",
        "paso.sonda-primer-error-de-autoria=",
        "primer_error_autoria=editar speed con texto [invalid_input]",
        "revision_tras_errores_estable=true",
        "intento.tiempo=00:15.00",
        "menu.fase=en_menu",
        "OK entrenamiento",
    ] {
        assert!(stdout.contains(needle), "missing '{needle}' in stdout: {stdout}");
    }
    #[cfg(feature = "pantalla-bevy")]
    assert!(
        stdout.contains("pantalla.pausa_congela=true"),
        "pause demo must freeze the stopwatch: {stdout}"
    );

    let dest = TempDir::new("ac3-bin-derived");
    let out = Command::new(env!("CARGO_BIN_EXE_lumi-derivado"))
        .args([
            "--origen",
            campana_original().to_str().expect("utf8 origen"),
            "--destino",
            dest.path().join("copia").to_str().expect("utf8 destino"),
        ])
        .current_dir(std::env::temp_dir())
        .output()
        .expect("run lumi-derivado binary");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "lumi-derivado binary failed: status={} stdout={stdout} stderr={stderr}",
        out.status
    );
    assert!(stdout.contains("escena=nivel-1"), "stdout: {stdout}");
    assert!(stdout.contains("escena=nivel-8"), "stdout: {stdout}");
    assert!(
        dest.path().join("copia/derivacion-631.json").is_file(),
        "cotejo record must land in the derived project"
    );
}
