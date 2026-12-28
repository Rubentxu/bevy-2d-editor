//! TASK-631 (KIT-04): las piezas de LUMI sirven en un segundo
//! juego — entrenamiento con cronómetro, checkpoint y retorno
//! al menú sin campaña, y migración de la campaña sobre una
//! copia cotejada escena a escena, ambos sobre el mismo kit.
//!
//! ## El kit compartido (una sola implementación, dos proyectos)
//!
//! | Pieza | Implementación única reutilizada | Consumidores |
//! |---|---|---|
//! | Movimiento | `rust_consumer::kit` (`jump_control_report`, `platform_rects_from_doc`, `simulate_actor` sobre `gameplay_runtime::jump::platform_step`) | entrenamiento (héroe con perfil) y copia derivada (perfil+colliders añadidos por la migración) |
//! | Lógica | `rust_consumer::nivel::GateSemillas` / `evaluar_recorrido` (confirmación por conjunto de ids; la salida responde una vez) | semillas del entrenamiento y pickups descubiertos en cada nivel derivado |
//! | Pantalla de pausa | `editor_bevy::screen_flow::ScreenStack` (TASK-630), tras el feature opt-in `pantalla-bevy`; este consumidor aporta la configuración declarativa [`configuracion_pantallas`] y la sincroniza con [`Entrenamiento::sincronizar_pila`] | idéntica pila en ambos proyectos: la misma función la construye |
//! | Aula de autoría | `SceneService` (TASK-620): la misma superficie tipada que usa la GUI | crear, editar, guardar y reabrir ambos proyectos |
//!
//! Ningún sistema se copia en este módulo y ningún identificador
//! del kit depende del nombre del primer juego: los ids de
//! héroe/recogibles se descubren del documento o llegan como
//! parámetro. Lo específico de esta entrega es de consumo:
//! el cronómetro por ticks, el checkpoint como snapshot del
//! gate, el retorno a menú como fase local (sin `CampaignRunner`:
//! no hay avance de campaña que consumir) y la migración de la
//! copia (perfil/colliders del kit sobre las escenas originales,
//! cotejadas una a una contra su origen).
//!
//! ## Reproducción previa (qué impedía reusar el kit tal cual)
//!
//! 1. **Pantalla no consumible**: `editor-bevy` no estaba en el
//!    grafo de este consumidor («sin Bevy», TASK-620/621);
//!    importar `editor_bevy::ScreenStack` fallaba con E0433.
//!    Resuelto con la dependencia **opcional** tras
//!    `pantalla-bevy`: el resto del consumidor sigue sin Bevy.
//! 2. **Movimiento no aplicable a las escenas originales**: el
//!    héroe original solo trae `game.PlayerController` legado y
//!    suelo/plataformas no traen `game.PlatformCollider`, así
//!    que `platform_rects_from_doc` devolvía `[]` y el salto se
//!    resolvía en modo legado. La migración de la copia añade
//!    exactamente el perfil y los colliders del kit (valores del
//!    defecto `PlatformProfile::default()` / `PlatformCollider`
//!    16×16, los mismos que autora el nivel de TASK-622); el
//!    proyecto original no se toca.
//! 3. **Sin cronómetro/checkpoint/menú**: el blueprint de
//!    TASK-622 no tiene esos slots; son estado de consumo
//!    ([`Entrenamiento`]) sobre el gate compartido, no un
//!    sistema nuevo en el core.
//!
//! ## Condición declarada (TASK-630)
//!
//! La pila se consume **in-process** (`ScreenStack` sin
//! ventana). El Player `play-window` aún no la consume
//! (conserva P/Escape/Q propios; TASK-630 lo dejó NOT_RUN), así
//! que el entrenamiento en ventana interactiva queda fuera: ni
//! se fuerza ese cableado ni se toca `play-window.rs`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Instant;

use editor_application::scene_service::{SceneService, SemanticError};
use editor_model::document::SceneDocument;
use editor_model::revision::revision_of_json_value;
use editor_model::schema::ComponentTypeId;
use gameplay_runtime::components::{
    PlatformProfile, parse_platform_collider, parse_platform_profile,
};
use gameplay_runtime::jump::PlatformRect;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::kit::{
    JumpControlReport, TraceStep, jump_control_report, platform_rects_from_doc, simulate_actor,
    surface_kind_for,
};
use crate::nivel::{
    GateSemillas, NivelBlueprint, NivelRequest, RespuestaSalida, SEMILLA_IDS, crear_nivel,
};

/// Id del kit compartido que ambos proyectos declaran en su
/// registro `extension_data`.
pub const KIT_COMPARTIDO_ID: &str = "kit-plataforma-631";
/// Clave del registro de esta entrega en `extension_data`.
pub const REGISTRO_KEY: &str = "segundo_juego631";
/// Acción de host que la pausa emite al elegir salir: el host
/// (este módulo) la consume volviendo al menú; la pila nunca
/// la ejecuta (TASK-630).
pub const ACCION_SALIR_A_MENU: &str = "quit_to_menu";
/// Hz del cronómetro: el subpaso fijo compartido 1/60 s
/// (`gameplay_runtime::jump::PLATFORM_FIXED_DT_SECS`).
pub const TICKS_POR_SEGUNDO: u64 = 60;
/// Nota de procedencia de la copia derivada (ver
/// [`derivar_campana`]): las escenas reflejan la versión
/// **pre-TASK-633** (= HEAD al derivar; TASK-633 no había
/// modificado `scenes/`).
pub const NOTA_PRE_633: &str = "escenas = HEAD al derivar (pre-TASK-633: \
TASK-633 no modifico scenes/; su trabajo en curso toca \
gameplay-runtime y gravedad/resultados-590.json, no las escenas de campana)";

fn check(condition: bool, message: String) -> Result<(), String> {
    if condition { Ok(()) } else { Err(message) }
}

// ---------------------------------------------------------------------
// Cronómetro por ticks (consumo: cuenta subpasos fijos de 1/60 s)
// ---------------------------------------------------------------------

/// Stopwatch over fixed 1/60 s ticks. It only advances while
/// running: pause freezes it (the host stops feeding ticks
/// when the screen stack blocks simulation), and a checkpoint
/// restore does not clear it — only returning to the menu or
/// starting a fresh attempt does.
#[derive(Debug, Clone, PartialEq)]
pub struct Cronometro {
    ticks: u64,
    en_marcha: bool,
}

impl Default for Cronometro {
    fn default() -> Self {
        Self::nuevo()
    }
}

impl Cronometro {
    /// Fresh stopped stopwatch at zero.
    pub fn nuevo() -> Self {
        Self {
            ticks: 0,
            en_marcha: false,
        }
    }

    /// Start (or resume) counting.
    pub fn reanudar(&mut self) {
        self.en_marcha = true;
    }

    /// Freeze counting (pause overlay open).
    pub fn pausar(&mut self) {
        self.en_marcha = false;
    }

    /// Back to zero and stopped (fresh attempt / menu).
    pub fn reiniciar(&mut self) {
        self.ticks = 0;
        self.en_marcha = false;
    }

    /// Feed `ticks` fixed sub-steps; ignored while paused.
    pub fn avanzar(&mut self, ticks: u64) {
        if self.en_marcha {
            self.ticks += ticks;
        }
    }

    /// Elapsed fixed steps.
    pub fn ticks(&self) -> u64 {
        self.ticks
    }

    /// Elapsed seconds (`ticks / 60`).
    pub fn segundos(&self) -> f64 {
        self.ticks as f64 / TICKS_POR_SEGUNDO as f64
    }

    /// `mm:ss.cc` rendering of the elapsed ticks.
    pub fn formato(&self) -> String {
        let total_cs = (self.ticks * 100) / TICKS_POR_SEGUNDO;
        format!(
            "{:02}:{:02}.{:02}",
            total_cs / 6000,
            (total_cs / 100) % 60,
            total_cs % 100
        )
    }

    /// Whether ticks currently accumulate.
    pub fn en_marcha(&self) -> bool {
        self.en_marcha
    }
}

// ---------------------------------------------------------------------
// Entrenamiento: gate compartido + cronómetro + checkpoint + menú
// ---------------------------------------------------------------------

/// Local phase of a training-style run. There is deliberately
/// no campaign phase and no advance API: returning to the menu
/// ends the attempt locally, and winning never advances
/// anything (that decision stays with `CampaignRunner`, which
/// this consumer does not invoke).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaseEntrenamiento {
    /// Simulation runs: ticks accumulate, events credit.
    Jugando,
    /// Overlay (pause/settings) open: simulation frozen.
    Pausado,
    /// Back at the menu; the attempt was discarded.
    EnMenu,
}

/// Snapshot taken at a checkpoint: hero position, the gate's
/// confirmed set at that moment and the stopwatch reading.
/// Restoring it rebuilds the shared gate from the snapshot —
/// the gate stays the only authority on totals.
#[derive(Debug, Clone, PartialEq)]
pub struct Checkpoint {
    /// Hero translation at touch time.
    pub posicion: (f64, f64),
    /// Distinct confirmed collectible ids at touch time.
    pub semillas: Vec<String>,
    /// Stopwatch ticks at touch time (informational; the
    /// stopwatch itself is not rewound on restore).
    pub tick_cronometro: u64,
}

/// One training-style attempt over the shared logic kit. The
/// same type drives the training project (seed ids of TASK-622)
/// and, in the derived-copy lane, a migrated campaign level
/// (pickup ids discovered from its document): only the
/// required-id list differs.
#[derive(Debug, Clone)]
pub struct Entrenamiento {
    requeridas: Vec<String>,
    gate: GateSemillas,
    confirmadas: BTreeSet<String>,
    cronometro: Cronometro,
    checkpoint: Option<Checkpoint>,
    fase: FaseEntrenamiento,
    posicion: (f64, f64),
    posicion_inicial: (f64, f64),
    evento: u64,
    respuestas_salida: usize,
}

impl Entrenamiento {
    /// Fresh attempt at the menu, over `requeridas` collectible
    /// ids, hero starting at `posicion_inicial`.
    pub fn nuevo(requeridas: &[&str], posicion_inicial: (f64, f64)) -> Self {
        Self {
            requeridas: requeridas.iter().map(|s| s.to_string()).collect(),
            gate: GateSemillas::nuevo(requeridas),
            confirmadas: BTreeSet::new(),
            cronometro: Cronometro::nuevo(),
            checkpoint: None,
            fase: FaseEntrenamiento::EnMenu,
            posicion: posicion_inicial,
            posicion_inicial,
            evento: 0,
            respuestas_salida: 0,
        }
    }

    /// Current local phase.
    pub fn fase(&self) -> FaseEntrenamiento {
        self.fase
    }

    /// The stopwatch.
    pub fn cronometro(&self) -> &Cronometro {
        &self.cronometro
    }

    /// The checkpoint snapshot, if one was touched this attempt.
    pub fn checkpoint(&self) -> Option<&Checkpoint> {
        self.checkpoint.as_ref()
    }

    /// Current hero position (authoritative copy for respawn).
    pub fn posicion(&self) -> (f64, f64) {
        self.posicion
    }

    /// Distinct confirmed collectibles (gate authority).
    pub fn total_confirmado(&self) -> usize {
        self.gate.total_confirmado()
    }

    /// Exit responses emitted this attempt (never more than one
    /// on the shared gate; counted here for reports).
    pub fn respuestas_salida(&self) -> usize {
        self.respuestas_salida
    }

    /// Start a fresh attempt from the menu: gate and stopwatch
    /// reset, hero back at the initial position, no checkpoint.
    pub fn iniciar_intento(&mut self) {
        self.gate = GateSemillas::nuevo(
            &self
                .requeridas
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
        );
        self.confirmadas.clear();
        self.checkpoint = None;
        self.cronometro.reiniciar();
        self.cronometro.reanudar();
        self.posicion = self.posicion_inicial;
        self.respuestas_salida = 0;
        self.fase = FaseEntrenamiento::Jugando;
    }

    /// Feed fixed ticks to the stopwatch. While paused or at
    /// the menu the simulation is frozen and ticks are dropped,
    /// exactly like the preview gating on the screen stack.
    pub fn avanzar_tiempo(&mut self, ticks: u64) {
        if self.fase == FaseEntrenamiento::Jugando {
            self.cronometro.avanzar(ticks);
        }
    }

    /// Move the hero (host-authoritative position copy).
    pub fn mover_a(&mut self, x: f64, y: f64) {
        self.posicion = (x, y);
    }

    /// Credit one collectible through the shared gate.
    /// Returns whether the distinct total grew. Outside
    /// `Jugando` the event cannot happen (frozen simulation)
    /// and is a no-op `Ok(false)`; an unknown id fails loud
    /// from the gate, naming the required set.
    pub fn registrar_semilla(&mut self, semilla: &str) -> Result<bool, String> {
        if self.fase != FaseEntrenamiento::Jugando {
            return Ok(false);
        }
        let before = self.gate.total_confirmado();
        self.evento += 1;
        self.gate.confirmar(semilla, self.evento)?;
        let grew = self.gate.total_confirmado() > before;
        if grew {
            self.confirmadas.insert(semilla.to_string());
        }
        Ok(grew)
    }

    /// Touch the checkpoint: snapshot position + confirmed set.
    /// Only meaningful while playing; ignored otherwise.
    pub fn tocar_checkpoint(&mut self) {
        if self.fase != FaseEntrenamiento::Jugando {
            return;
        }
        self.checkpoint = Some(Checkpoint {
            posicion: self.posicion,
            semillas: self.confirmadas.iter().cloned().collect(),
            tick_cronometro: self.cronometro.ticks(),
        });
    }

    /// Hazard contact: with a checkpoint, respawn there with
    /// the gate rebuilt from the snapshot (the stopwatch keeps
    /// running — checkpoints are splits, not restarts) and
    /// return `true`. Without one, the attempt restarts from
    /// the initial position with a fresh stopwatch (`false`).
    pub fn al_peligro(&mut self) -> bool {
        match self.checkpoint.clone() {
            Some(cp) => {
                let reqs: Vec<&str> = self.requeridas.iter().map(String::as_str).collect();
                let mut gate = GateSemillas::nuevo(&reqs);
                for semilla in &cp.semillas {
                    self.evento += 1;
                    // Snapshot ids were credited before, so they
                    // are required ids by construction.
                    let _ = gate.confirmar(semilla, self.evento);
                }
                self.gate = gate;
                self.confirmadas = cp.semillas.iter().cloned().collect();
                self.posicion = cp.posicion;
                self.respuestas_salida = 0;
                true
            }
            None => {
                self.iniciar_intento();
                false
            }
        }
    }

    /// Attempt the exit through the shared gate: blocked until
    /// the confirmed total, answered exactly once at the total.
    pub fn intentar_salida(&mut self) -> RespuestaSalida {
        let answer = self.gate.intentar_salida();
        if answer == RespuestaSalida::AbiertaUnaVez {
            self.respuestas_salida += 1;
        }
        answer
    }

    /// Return to the menu without any campaign: the attempt is
    /// discarded (gate, stopwatch and checkpoint cleared). No
    /// advance is recorded anywhere — there is no runner here.
    pub fn retornar_al_menu(&mut self) {
        self.gate = GateSemillas::nuevo(
            &self
                .requeridas
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
        );
        self.confirmadas.clear();
        self.checkpoint = None;
        self.cronometro.reiniciar();
        self.posicion = self.posicion_inicial;
        self.respuestas_salida = 0;
        self.fase = FaseEntrenamiento::EnMenu;
    }
}

// ---------------------------------------------------------------------
// Pantalla de pausa compartida (TASK-630, consumo)
// ---------------------------------------------------------------------

/// Declarative screen-flow document shared by both projects:
/// the TASK-630 default shape (playing root, pause over it,
/// settings over pause, every close lands back underneath)
/// with the quit item renamed to the training/menu action
/// `host:quit_to_menu`. This is data authored by the consumer;
/// the stack that executes it is `editor_bevy::screen_flow`
/// (consumed, never copied — see [`pila_pantallas`]).
pub fn configuracion_pantallas() -> Value {
    json!({
        "root": "playing",
        "screens": [
            {"id": "playing", "phase": "Playing", "items": []},
            {"id": "pause", "phase": "Paused", "items": [
                {"id": "resume", "action": "pop_to_root"},
                {"id": "settings", "action": "push:settings"},
                {"id": "quit", "action": format!("host:{ACCION_SALIR_A_MENU}")},
            ]},
            {"id": "settings", "phase": "Settings", "items": [
                {"id": "back", "action": "pop"},
                {"id": "volume", "action": "host:setting:volume"},
            ]},
        ],
        "transitions": [
            {"from": "playing", "event": "escape", "to": "pause", "kind": "push"},
            {"from": "pause", "event": "escape", "to": "playing", "kind": "pop_to_root"},
            {"from": "settings", "event": "escape", "to": "pause", "kind": "pop"},
        ],
        "automatic": [],
    })
}

#[cfg(feature = "pantalla-bevy")]
impl Entrenamiento {
    /// Build the shared screen stack from
    /// [`configuracion_pantallas`] and hand it back for the
    /// host (preview wiring in production; tests here). The
    /// stack is the TASK-630 system, linked not copied.
    pub fn pila_pantallas() -> Result<editor_bevy::ScreenStack, String> {
        let config: editor_bevy::ScreenFlowConfig =
            serde_json::from_value(configuracion_pantallas())
                .map_err(|e| format!("configuracion_pantallas: {e}"))?;
        editor_bevy::ScreenStack::new(config).map_err(|e| format!("ScreenStack::new: {e}"))
    }

    /// Mirror the shared stack into this attempt: `Playing`
    /// resumes a paused attempt, `Paused`/`Settings` freeze it,
    /// and a pending `host:quit_to_menu` action returns to the
    /// menu (consuming the action and resetting the stack to
    /// its root, as the preview wiring does on attempt end).
    /// Returns the host action consumed, if any. The stack
    /// never advances anything by itself.
    pub fn sincronizar_pila(
        &mut self,
        pila: &mut editor_bevy::ScreenStack,
    ) -> Option<String> {
        let accion = pila.take_pending_action();
        match pila.phase() {
            editor_bevy::ScreenPhase::Playing => {
                if self.fase == FaseEntrenamiento::Pausado {
                    self.fase = FaseEntrenamiento::Jugando;
                }
            }
            editor_bevy::ScreenPhase::Paused | editor_bevy::ScreenPhase::Settings => {
                if self.fase == FaseEntrenamiento::Jugando {
                    self.fase = FaseEntrenamiento::Pausado;
                }
            }
        }
        if accion.as_deref() == Some(ACCION_SALIR_A_MENU) {
            self.retornar_al_menu();
            pila.reset();
        }
        accion
    }
}

// ---------------------------------------------------------------------
// Medición de un proyecto abierto con el kit de movimiento/lógica
// ---------------------------------------------------------------------

/// Observable measurement of one opened project over the
/// shared kit: active jump control, static surfaces, pickups
/// discovered in the document and a simulated hero jump that
/// lands back grounded.
#[derive(Debug, Clone, PartialEq)]
pub struct MedicionProyecto {
    /// Logical store path.
    pub scene_path: String,
    /// Stable scene id from the stored document.
    pub scene_id: String,
    /// Content revision at open.
    pub revision: String,
    /// Entities in the stored document.
    pub entity_count: usize,
    /// Active jump control of the hero (kit query).
    pub salto: JumpControlReport,
    /// Static surface entity ids (kit rects, document order).
    pub superficies: Vec<String>,
    /// Collectible entity ids discovered by name (`Pickup*`).
    pub recogibles: Vec<String>,
    /// Hero start translation.
    pub salida_heroe: (f64, f64),
    /// Jump apex above take-off in the simulated jump.
    pub apice_simulado: f64,
    /// Whether the simulated jump landed grounded on a surface.
    pub salto_simulado_apoya: bool,
}

fn component_values<'a>(entity: &'a editor_model::document::Entity, type_id: &str) -> Option<&'a Value> {
    entity
        .components
        .iter()
        .find(|c| c.type_id.as_str() == type_id)
        .map(|c| &c.values)
}

/// Hero translation from its `editor.Transform2D`.
fn traduccion_de(entity: &editor_model::document::Entity) -> Result<(f64, f64), String> {
    let values = component_values(entity, "editor.Transform2D")
        .ok_or_else(|| format!("entity {}: Transform2D missing", entity.id.as_str()))?;
    Ok((
        values["translation"]["x"]
            .as_f64()
            .ok_or_else(|| format!("entity {}: translation.x missing", entity.id.as_str()))?,
        values["translation"]["y"]
            .as_f64()
            .ok_or_else(|| format!("entity {}: translation.y missing", entity.id.as_str()))?,
    ))
}

/// Collectible ids of a document: entities whose `editor.Name`
/// is `Pickup` or starts with `pickup` (the runtime marker
/// naming rule, case-insensitive). This discovery is what lets
/// the same gate drive the training seeds (`semilla_*`, named
/// `Pickup`) and a campaign level (`pickup_*`) unchanged.
pub fn recogibles_de(doc: &SceneDocument) -> Vec<String> {
    let mut ids = Vec::new();
    for entity in &doc.entities {
        let name = component_values(entity, "editor.Name")
            .and_then(|v| v.get("name"))
            .and_then(Value::as_str)
            .unwrap_or(entity.name.as_str());
        let lower = name.to_ascii_lowercase();
        if lower == "pickup" || lower.starts_with("pickup") {
            ids.push(entity.id.as_str().to_string());
        }
    }
    ids
}

/// Simulate one hero jump with the shared integrator: profile
/// parsed from the document (or the runtime default when the
/// scene authors none) launched from the hero translation,
/// against the kit rects of the same document. Returns the
/// per-step trace; landing grounded is the caller's verdict.
pub fn simular_salto_heroe(doc: &SceneDocument, hero_id: &str) -> Result<Vec<TraceStep>, String> {
    let entity = doc
        .entities
        .iter()
        .find(|e| e.id.as_str() == hero_id)
        .ok_or_else(|| format!("simular_salto_heroe: entity {hero_id} missing"))?;
    let profile = match component_values(entity, "game.PlatformProfile") {
        Some(values) => parse_platform_profile(values),
        None => PlatformProfile::default(),
    };
    let (half_size, anchor_offset) = match component_values(entity, "game.PlatformCollider") {
        Some(values) => {
            let parsed = parse_platform_collider(values);
            (parsed.half_size, parsed.anchor_offset)
        }
        None => ([16.0, 16.0], [0.0, 0.0]),
    };
    let (x, y) = traduccion_de(entity)?;
    let rects: Vec<PlatformRect> = platform_rects_from_doc(doc)?
        .into_iter()
        .map(|(_, rect)| rect)
        .collect();
    Ok(simulate_actor(
        [x as f32, y as f32, 0.0],
        [0.0, profile.jump_velocity],
        half_size,
        anchor_offset,
        &profile,
        &rects,
        600,
    ))
}

/// Open one scene through a fresh `SceneService` (the GUI/API
/// surface) and measure it with the shared kit. Read-only:
/// opening writes nothing to the project.
pub fn abrir_y_medir(
    project_dir: &Path,
    scene_path: &str,
    hero_id: &str,
) -> Result<MedicionProyecto, String> {
    let service = SceneService::open_project(project_dir)
        .map_err(|e| format!("open_project({}): {} ({})", project_dir.display(), e.message(), e.code()))?;
    let (info, doc) = service
        .open(scene_path)
        .map_err(|e| format!("open({scene_path}): {} ({})", e.message(), e.code()))?;
    let salto = jump_control_report(&doc, hero_id)?;
    let superficies: Vec<String> = platform_rects_from_doc(&doc)?
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    let hero = doc
        .entities
        .iter()
        .find(|e| e.id.as_str() == hero_id)
        .ok_or_else(|| format!("abrir_y_medir: hero {hero_id} missing"))?;
    let salida = traduccion_de(hero)?;
    let trace = simular_salto_heroe(&doc, hero_id)?;
    let apice = trace
        .iter()
        .map(|s| s.y as f64)
        .fold(salida.1, f64::max)
        - salida.1;
    Ok(MedicionProyecto {
        scene_path: scene_path.to_string(),
        scene_id: info.scene_id.clone(),
        revision: info.revision.clone(),
        entity_count: doc.entities.len(),
        salto,
        superficies,
        recogibles: recogibles_de(&doc),
        salida_heroe: salida,
        apice_simulado: apice,
        salto_simulado_apoya: trace.last().is_some_and(|s| s.grounded),
    })
}

// ---------------------------------------------------------------------
// Creación del proyecto de entrenamiento (AC2/AC3)
// ---------------------------------------------------------------------

/// One timed manual/authoring step of the creation run (AC3):
/// the same steps a GUI author performs (create project,
/// instantiate blueprint, adjust hero, first-error probe,
/// save/reopen), timed over the in-process API surface.
#[derive(Debug, Clone, PartialEq)]
pub struct Paso631 {
    /// Step name (stable, for reports/tests).
    pub paso: String,
    /// Wall-clock milliseconds the step took in this run.
    pub milisegundos: u128,
}

/// First authoring error encountered by the caller (AC3),
/// captured verbatim from the typed service surface: the
/// step where it happened plus the stable code/message. The
/// rejected operations write nothing (revision unchanged).
#[derive(Debug, Clone, PartialEq)]
pub struct ErrorAutoria631 {
    /// Step that produced the error.
    pub paso: String,
    /// Stable `SemanticError::code()`.
    pub codigo: String,
    /// Human-readable `SemanticError::message()`.
    pub mensaje: String,
}

/// Consumer request for creating the training project. All
/// paths/ids come from the caller; nothing assumes the first
/// game's name or layout.
#[derive(Debug, Clone)]
pub struct EntrenamientoRequest {
    /// Project directory holding the scene layout (created if absent).
    pub project_dir: PathBuf,
    /// Logical store path of the scene.
    pub scene_path: String,
    /// Stable identifier stored in the scene document.
    pub scene_id: String,
    /// Human-readable scene name.
    pub scene_name: String,
    /// Blueprint seed (TASK-622 slots).
    pub seed: u64,
}

impl EntrenamientoRequest {
    /// Request with the TASK-631 defaults (seed 631).
    pub fn new(project_dir: PathBuf) -> Self {
        Self {
            project_dir,
            scene_path: "scenes/entrenamiento.scene.json".to_string(),
            scene_id: "entrenamiento-main".to_string(),
            scene_name: "Entrenamiento — segundo juego (KIT-04)".to_string(),
            seed: 631,
        }
    }
}

/// Observable result of one training-project creation run.
#[derive(Debug, Clone, PartialEq)]
pub struct EntrenamientoReport {
    /// Logical store path of the scene.
    pub scene_path: String,
    /// Stable scene identifier, identical before and after reopen.
    pub scene_id: String,
    /// Blueprint seed used.
    pub seed: u64,
    /// TASK-622 blueprint fingerprint of the derived level.
    pub blueprint_fingerprint: String,
    /// Content revision at the end (after reopen).
    pub final_revision: String,
    /// Entities in the reopened document.
    pub entity_count: usize,
    /// Stopwatch rate declared in the training record (Hz).
    pub cronometro_hz: u64,
    /// Initial checkpoint (hero spawn) recorded in the scene.
    pub checkpoint_inicial: (f64, f64),
    /// Timed manual steps of the run, in order (AC3).
    pub pasos: Vec<Paso631>,
    /// First authoring error probed and rejected (AC3).
    pub primer_error_autoria: ErrorAutoria631,
    /// The rejected probes left the stored revision untouched.
    pub revision_tras_errores_estable: bool,
    /// Kit measurement of the created scene.
    pub medicion: MedicionProyecto,
}

fn tap(pasos: &mut Vec<Paso631>, paso: &str, desde: Instant) {
    pasos.push(Paso631 {
        paso: paso.to_string(),
        milisegundos: desde.elapsed().as_millis(),
    });
}

/// Create the training project: derive the TASK-622 blueprint
/// level (hero/arte/recorrido/objetivo slots) through
/// [`crear_nivel`], register the training record (stopwatch
/// rate, initial checkpoint, shared screen flow, kit id) in
/// `extension_data`, probe the first authoring errors over the
/// typed surface (wrong-typed value, then stale revision —
/// both rejected writing nothing), save guarded and reopen
/// through a fresh service to measure the result with the kit.
pub fn crear_entrenamiento(
    request: &EntrenamientoRequest,
) -> Result<EntrenamientoReport, String> {
    let mut pasos: Vec<Paso631> = Vec::new();
    let blueprint = NivelBlueprint::nuevo(request.seed);

    let t = Instant::now();
    let nivel_request = NivelRequest {
        project_dir: request.project_dir.clone(),
        scene_path: request.scene_path.clone(),
        scene_id: request.scene_id.clone(),
        scene_name: request.scene_name.clone(),
    };
    let nivel_report = crear_nivel(&nivel_request, &blueprint)?;
    let fingerprint = nivel_report.blueprint_fingerprint.clone();
    tap(&mut pasos, "crear-nivel-blueprint-622", t);

    // Register the training record over the reopened document.
    let t = Instant::now();
    let service = SceneService::open_project(&request.project_dir)
        .map_err(|e| format!("open_project: {} ({})", e.message(), e.code()))?;
    let (info_open, mut doc) = service
        .open(&request.scene_path)
        .map_err(|e| format!("open(for registro): {} ({})", e.message(), e.code()))?;
    let hero = doc
        .entities
        .iter()
        .find(|e| e.id.as_str() == crate::nivel::HERO_ID)
        .ok_or_else(|| "registro: hero entity missing".to_string())?;
    let checkpoint_inicial = traduccion_de(hero)?;
    doc.extension_data.insert(
        REGISTRO_KEY.to_string(),
        json!({
            "kit": KIT_COMPARTIDO_ID,
            "proyecto": "entrenamiento",
            "cronometro_hz": TICKS_POR_SEGUNDO,
            "checkpoint_inicial": {
                "x": checkpoint_inicial.0,
                "y": checkpoint_inicial.1,
                "semillas_confirmadas": [],
            },
            "retorno_menu": format!("host:{ACCION_SALIR_A_MENU} (sin campana)"),
            "pantallas": configuracion_pantallas(),
        }),
    );
    let saved = service
        .save(&request.scene_path, &doc, Some(&info_open.revision))
        .map_err(|e| format!("save(registro): {} ({})", e.message(), e.code()))?;
    tap(&mut pasos, "registrar-entrenamiento-y-guardar", t);

    // AC3: first authoring error — a wrong-typed authoring edit
    // is rejected by the same typed surface the GUI uses, and
    // writes nothing. A stale-revision edit is probed second.
    let t = Instant::now();
    let profile = ComponentTypeId::new("game.PlatformProfile");
    let wrong_type = service.set_component_field(
        &request.scene_path,
        crate::nivel::HERO_ID,
        &ComponentTypeId::new("game.PlayerController"),
        "speed",
        json!("abc"),
        Some(&saved.revision),
    );
    let primer_error = match &wrong_type {
        Err(e) => ErrorAutoria631 {
            paso: "editar speed con texto".to_string(),
            codigo: e.code().to_string(),
            mensaje: e.message().to_string(),
        },
        other => {
            return Err(format!(
                "sonda error de autoría: expected rejection, got {other:?}"
            ));
        }
    };
    let stale = service.set_component_field(
        &request.scene_path,
        crate::nivel::HERO_ID,
        &profile,
        "jump_velocity",
        json!(700.0),
        Some(&"0".repeat(64)),
    );
    check(
        matches!(stale, Err(SemanticError::RevisionConflict { .. })),
        format!("sonda revisión obsoleta: expected RevisionConflict, got {stale:?}"),
    )?;
    let info_after = service
        .get(&request.scene_path)
        .map_err(|e| format!("get(tras sondas): {} ({})", e.message(), e.code()))?;
    let revision_tras_errores_estable = info_after.revision == saved.revision;
    check(
        revision_tras_errores_estable,
        "sondas de error: a rejected authoring edit moved the stored revision".to_string(),
    )?;
    tap(&mut pasos, "sonda-primer-error-de-autoria", t);

    let t = Instant::now();
    let medicion = abrir_y_medir(
        &request.project_dir,
        &request.scene_path,
        crate::nivel::HERO_ID,
    )?;
    check(
        medicion.revision == saved.revision,
        format!(
            "reopen: revision drifted {} -> {}",
            saved.revision, medicion.revision
        ),
    )?;
    tap(&mut pasos, "reabrir-y-medir-con-kit", t);

    Ok(EntrenamientoReport {
        scene_path: request.scene_path.clone(),
        scene_id: medicion.scene_id.clone(),
        seed: request.seed,
        blueprint_fingerprint: fingerprint,
        final_revision: medicion.revision.clone(),
        entity_count: medicion.entity_count,
        cronometro_hz: TICKS_POR_SEGUNDO,
        checkpoint_inicial,
        pasos,
        primer_error_autoria: primer_error,
        revision_tras_errores_estable,
        medicion,
    })
}

/// Training collectible ids (TASK-622 seeds) ready for the
/// shared gate: the exact list [`crear_entrenamiento`] lays
/// out in the scene.
pub fn semillas_entrenamiento() -> Vec<String> {
    SEMILLA_IDS.iter().map(|s| s.to_string()).collect()
}

// ---------------------------------------------------------------------
// Migración de la campaña sobre una copia cotejada (AC1/AC2)
// ---------------------------------------------------------------------

/// Per-scene reconciliation row of the derived copy: canonical
/// revisions before/after, entity counts, and exactly which
/// entities gained kit components. Untouched entities must
/// compare equal value-by-value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FilaCotejo {
    /// Campaign level id (e.g. from `campana.json`).
    pub escena: String,
    /// Scene file name inside the derived project.
    pub archivo: String,
    /// Canonical revision of the original scene document.
    pub hash_origen: String,
    /// Canonical revision of the derived scene document.
    pub hash_derivado: String,
    /// Entities in the original.
    pub entidades_origen: usize,
    /// Entities in the derived copy (identical count).
    pub entidades_derivadas: usize,
    /// `"<entity>/<component-type>"` additions per migrated entity.
    pub componentes_anadidos: Vec<String>,
    /// Entities whose value is identical to the original.
    pub entidades_sin_cambio: usize,
    /// Entities that gained kit components.
    pub entidades_migradas: Vec<String>,
}

/// Whole-campaign derivation report, persisted as
/// `derivacion-631.json` inside the derived project.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InformeDerivacion {
    /// Origin campaign directory (display path, as passed).
    pub origen: String,
    /// Derived project directory (display path, as passed).
    pub destino: String,
    /// Shared kit id declared by every derived scene.
    pub kit: String,
    /// Provenance statement: which version of the original
    /// scenes the copy reflects (see [`NOTA_PRE_633`]).
    pub nota_origen: String,
    /// One reconciliation row per campaign level, in manifest order.
    pub filas: Vec<FilaCotejo>,
}

/// `game.PlatformCollider` values for a campaign hero: the kit
/// actor box (32×32, half 16×16 — `PlatformCollider::default()`,
/// the same box TASK-622 authors for its hero).
fn collider_heroe_values() -> Value {
    json!({
        "half_width": 16.0,
        "half_height": 16.0,
        "anchor_x": 0.0,
        "anchor_y": 0.0,
        "one_way": false,
    })
}

/// `game.PlatformCollider` values for a ground/platform entity
/// from its sprite box — the same half-extent rule the kit
/// applies (`surface_kind_for` decides one-way; the
/// `BottomCenter`-anchored ground gets its centre half a sprite
/// height above its translation).
fn collider_superficie_values(entity_id: &str, transform: &Value) -> Value {
    let scale_x = transform["scale"]["x"].as_f64().unwrap_or(0.0);
    let scale_y = transform["scale"]["y"].as_f64().unwrap_or(0.0);
    let anchor_y = if entity_id == "ground" {
        scale_y / 2.0
    } else {
        0.0
    };
    json!({
        "half_width": scale_x / 2.0,
        "half_height": scale_y / 2.0,
        "anchor_x": 0.0,
        "anchor_y": anchor_y,
        "one_way": surface_kind_for(entity_id) == crate::kit::SurfaceKind::OneWay,
    })
}

fn type_ids(entity: &Value) -> Vec<String> {
    entity["components"]
        .as_array()
        .map(|cs| {
            cs.iter()
                .filter_map(|c| c["type_id"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Derive a campaign project onto a copy: read the campaign
/// manifest + scenes from `origen` (never written), add the
/// shared kit to every level (hero `PlatformProfile` +
/// actor collider + centre-origin lift; surface colliders)
/// plus the [`REGISTRO_KEY`] record, copy manifest and win
/// scripts byte-identically (reference only: the legacy
/// tick-exact scripts do not survive profile physics — see
/// README NOT_RUN), and write scenes + `derivacion-631.json`
/// under `destino` (created if absent). Returns the
/// scene-by-scene reconciliation. The original project keeps
/// its editing and startup untouched — this function only
/// reads it.
pub fn derivar_campana(origen: &Path, destino: &Path) -> Result<InformeDerivacion, String> {
    let manifest_bytes = std::fs::read(origen.join("campana.json"))
        .map_err(|e| format!("read {}: {e}", origen.join("campana.json").display()))?;
    let manifest: Value = serde_json::from_slice(&manifest_bytes)
        .map_err(|e| format!("parse campana.json: {e}"))?;
    let level_ids: Vec<String> = manifest["levels"]
        .as_array()
        .ok_or_else(|| "campana.json: levels array missing".to_string())?
        .iter()
        .filter_map(|l| l["id"].as_str().map(str::to_string))
        .collect();
    check(
        !level_ids.is_empty(),
        "campana.json: no level ids declared".to_string(),
    )?;

    let destino_scenes = destino.join("scenes");
    let destino_scripts = destino.join("scripts");
    std::fs::create_dir_all(&destino_scenes)
        .map_err(|e| format!("create {}: {e}", destino_scenes.display()))?;
    std::fs::create_dir_all(&destino_scripts)
        .map_err(|e| format!("create {}: {e}", destino_scripts.display()))?;

    let mut filas = Vec::new();
    for level_id in &level_ids {
        let archivo = format!("{level_id}.scene.json");
        let src = origen.join("scenes").join(&archivo);
        let bytes = std::fs::read(&src).map_err(|e| format!("read {}: {e}", src.display()))?;
        let original: Value =
            serde_json::from_slice(&bytes).map_err(|e| format!("parse {archivo}: {e}"))?;
        let hash_origen = revision_of_json_value(&original);

        let mut derived = original.clone();
        let entities = derived["entities"]
            .as_array_mut()
            .ok_or_else(|| format!("{archivo}: entities array missing"))?;
        let mut anadidos: Vec<String> = Vec::new();
        for entity in entities.iter_mut() {
            let id = entity["id"].as_str().unwrap_or_default().to_string();
            let mut present = type_ids(entity);
            let had_profile = present.iter().any(|t| t == "game.PlatformProfile");
            let mut additions: Vec<Value> = Vec::new();
            let mut push = |type_id: &str, values: Value, additions: &mut Vec<Value>| {
                if !present.iter().any(|t| t == type_id) {
                    additions.push(json!({"type_id": type_id, "values": values}));
                    present.push(type_id.to_string());
                }
            };
            if id == "player" {
                push(
                    "game.PlatformProfile",
                    json!({
                        "gravity": 1400.0,
                        "max_fall_speed": 900.0,
                        "jump_velocity": 650.0,
                    }),
                    &mut additions,
                );
                push(
                    "game.PlatformCollider",
                    collider_heroe_values(),
                    &mut additions,
                );
                if !had_profile {
                    // Kit actors are centre-origin boxes (half
                    // height 16): the legacy translation sits with
                    // the origin on the ground top, which would
                    // sink the migrated actor half a body into
                    // the floor. Lift the origin by the half
                    // height so the box rests on the same top
                    // surface (declared in the cotejo).
                    if let Some(transform) = entity["components"]
                        .as_array_mut()
                        .and_then(|cs| {
                            cs.iter_mut()
                                .find(|c| c["type_id"] == "editor.Transform2D")
                        })
                        .map(|c| &mut c["values"]["translation"]["y"])
                    {
                        if let Some(y) = transform.as_f64() {
                            *transform = json!(y + 16.0);
                        }
                    }
                    anadidos.push(format!("{id}/translation.y+16"));
                }
            } else if id == "ground" || id.starts_with("platform_") {
                let transform = entity["components"]
                    .as_array()
                    .and_then(|cs| {
                        cs.iter()
                            .find(|c| c["type_id"] == "editor.Transform2D")
                            .map(|c| c["values"].clone())
                    })
                    .ok_or_else(|| format!("{archivo}/{id}: Transform2D missing"))?;
                push(
                    "game.PlatformCollider",
                    collider_superficie_values(&id, &transform),
                    &mut additions,
                );
            }
            for addition in &additions {
                anadidos.push(format!(
                    "{id}/{}",
                    addition["type_id"].as_str().unwrap_or_default()
                ));
            }
            if !additions.is_empty() {
                entity["components"]
                    .as_array_mut()
                    .ok_or_else(|| format!("{archivo}/{id}: components missing"))?
                    .extend(additions);
            }
        }

        // The canonical stored format flattens `extension_data`
        // at the document root (same shape SceneService writes
        // for the TASK-622 blueprint record).
        derived
            .as_object_mut()
            .ok_or_else(|| format!("{archivo}: scene root is not an object"))?
            .insert(
                REGISTRO_KEY.to_string(),
                json!({
                    "kit": KIT_COMPARTIDO_ID,
                    "proyecto_derivado_de": archivo,
                    "hash_origen": hash_origen,
                    "perfil_kit": {"jump_velocity": 650.0, "gravity": 1400.0, "max_fall_speed": 900.0},
                    "cronometro_hz": TICKS_POR_SEGUNDO,
                    "retorno_menu": format!("host:{ACCION_SALIR_A_MENU} (sin campana)"),
                    "pantallas": configuracion_pantallas(),
                }),
            );

        // Cotejo escena a escena contra el original en memoria.
        let hash_derivado = revision_of_json_value(&derived);
        let (mut sin_cambio, mut migradas) = (0usize, Vec::new());
        let orig_entities = original["entities"]
            .as_array()
            .ok_or_else(|| format!("{archivo}: original entities missing"))?;
        for (orig, der) in orig_entities
            .iter()
            .zip(derived["entities"].as_array().expect("checked above"))
        {
            if orig == der {
                sin_cambio += 1;
            } else {
                migradas.push(
                    orig["id"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                );
            }
        }
        let fila = FilaCotejo {
            escena: level_id.clone(),
            archivo: archivo.clone(),
            hash_origen: hash_origen.clone(),
            hash_derivado,
            entidades_origen: orig_entities.len(),
            entidades_derivadas: derived["entities"]
                .as_array()
                .map(|es| es.len())
                .unwrap_or_default(),
            componentes_anadidos: anadidos,
            entidades_sin_cambio: sin_cambio,
            entidades_migradas: migradas,
        };
        check(
            fila.entidades_derivadas == fila.entidades_origen,
            format!("{archivo}: entity count drifted in derivation").to_string(),
        )?;

        let text = serde_json::to_string_pretty(&derived)
            .map_err(|e| format!("serialize {archivo}: {e}"))?;
        std::fs::write(destino_scenes.join(&archivo), format!("{text}\n"))
            .map_err(|e| format!("write derived {archivo}: {e}"))?;
        filas.push(fila);
    }

    // Manifest + scripts travel byte-identically.
    std::fs::write(destino.join("campana.json"), &manifest_bytes)
        .map_err(|e| format!("write campana.json: {e}"))?;
    let scripts_dir = origen.join("scripts");
    if scripts_dir.is_dir() {
        for entry in std::fs::read_dir(&scripts_dir)
            .map_err(|e| format!("read {}: {e}", scripts_dir.display()))?
        {
            let entry = entry.map_err(|e| format!("read scripts entry: {e}"))?;
            let path = entry.path();
            if path.is_file() {
                let name = entry.file_name();
                std::fs::copy(&path, destino_scripts.join(&name))
                    .map_err(|e| format!("copy script {}: {e}", path.display()))?;
            }
        }
    }

    let informe = InformeDerivacion {
        origen: origen.to_string_lossy().into_owned(),
        destino: destino.to_string_lossy().into_owned(),
        kit: KIT_COMPARTIDO_ID.to_string(),
        nota_origen: NOTA_PRE_633.to_string(),
        filas,
    };
    let text = serde_json::to_string_pretty(&serde_json::to_value(&informe)
        .map_err(|e| format!("serialize informe: {e}"))?)
    .map_err(|e| format!("serialize informe: {e}"))?;
    std::fs::write(destino.join("derivacion-631.json"), format!("{text}\n"))
        .map_err(|e| format!("write derivacion-631.json: {e}"))?;
    Ok(informe)
}
