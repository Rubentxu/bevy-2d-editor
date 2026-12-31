//! `scene_cli` — the `editor-scene-cli` command dispatch as a library
//! function (TASK-194 extraction; behavior unchanged from the binary).
//!
//! The binary at `src/bin/editor-scene-cli.rs` is a thin wrapper over
//! [`execute`]; the persistent SDK server (`editor-sdk-server`) calls
//! the same function in-process, so both transports share exactly one
//! implementation of argument decoding, envelopes, exit codes and
//! error codes — no spawn per operation, no parallel reimplementation.
//! See the binary documentation history in git for the output
//! contract: success is one JSON object on stdout with exit 0;
//! failure is one JSON object on stderr shaped as
//! `{"ok": false, "command": ..., "error": {"code": ..., "message": ...}}`
//! with exit 3 (`not_found`), 4 (`already_exists`/`revision_conflict`),
//! 5 (`invalid_input`/`incompatible_kit`/`permission_denied`) or 6
//! (`store_error`).

//! TASK-703 organization: each command family owns its parsing
//! (a `Subcommand` enum), its command-name mapping and its
//! `run_*` handler in a submodule of this directory (`scene`,
//! `entity`, `component`, `scene_asset`, `logic`, `animation`,
//! `rig`, `proposal`, `gallery`, `extension`, `asset_factory`,
//! `atlas_sprite`, `localization` (TASK-802), `world` (TASK-804),
//! `screen_flow` (TASK-805)). This module is the single remaining
//! contract:
//! the flattened top-level [`Command`] enum (clap sees exactly the
//! same flat command names/options), [`CliError`] with its
//! code->exit table, the shared success envelopes and argument
//! parsers, and [`execute`]. The capability inventory is not
//! re-declared here: `capabilities` still forwards
//! `editor_protocol::inventory_json()` verbatim (TASK-171), and
//! no MCP/discovery catalog table is duplicated.
//!
//! Observable behavior is unchanged: command names, options,
//! per-command help, JSON envelopes, exit codes and dispatch
//! targets are identical to the pre-split single file. The one
//! deliberate correction is the top-level `--help` listing order,
//! which now groups commands by family instead of by historical
//! accretion (e.g. all `rig-*` together, `change-set-reject` with
//! the other proposal commands).

mod animation;
mod asset_factory;
mod atlas_sprite;
mod audio;
mod component;
mod entity;
mod extension;
mod gallery;
mod localization;
mod logic;
mod physics;
mod proposal;
mod rig;
mod scene;
mod scene_asset;
mod screen_flow;
mod world;

use animation::{AnimationCommand, run_animation_command};
use asset_factory::{AssetFactoryCommand, run_asset_factory_command};
use atlas_sprite::{AtlasSpriteCommand, run_atlas_sprite_command};
use audio::{AudioCommand, run_audio_command};
use component::{ComponentCommand, run_component_command};
use entity::{EntityCommand, run_entity_command};
use extension::{ExtensionCommand, run_extension_command};
use gallery::{GalleryPlaygroundCommand, run_gallery_command};
use localization::{LocalizationCommand, run_localization_command};
use logic::{LogicGraphCommand, run_logic_command};
use physics::{PhysicsCommand, run_physics_command};
use proposal::{ProposalCommand, run_proposal_command};
use rig::{RigCommand, run_rig_command};
use scene::{SceneCommand, run_scene_command};
use scene_asset::{SceneAssetCommand, run_scene_asset_command};
use screen_flow::{ScreenFlowCliError, ScreenFlowCommand, run_screen_flow_command};
use world::{WorldCommand, run_world_command};

use crate::adapters::filesystem::{FilesystemProjectStore, SystemClock};
use crate::changeset_service::ChangeSetStoreError;
use crate::design_lens::DesignLensError;
use crate::extension::asset_factory::AssetFactoryError;
use crate::extension::kit::KitError;
use crate::gallery::GalleryError;
use crate::logic_animation::LogicGraphInfo;
use crate::playground::{PlaygroundError, PlaygroundReport};
use crate::rig_service::RigStoreError;
use crate::scene_service::{SceneInfo, SceneService, SemanticError};
use crate::selection_service::SelectionStoreError;
use crate::session::EditorSession;
use clap::{Parser, Subcommand};
use editor_model::component::ComponentInstance;
use editor_model::error_code::ErrorCode;
use editor_model::operation_log::ApplyCommandFn;
use editor_model::pending_change_set::ProposalError;
use editor_model::rig_contract::RigContractError;
use editor_model::semantic_selection::SelectionError;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

/// Native, non-interactive CLI for editor scenes in a project directory.
#[derive(Debug, Parser)]
#[command(name = "editor-scene-cli", version, about, long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    #[command(flatten)]
    Scene(SceneCommand),
    #[command(flatten)]
    Entity(EntityCommand),
    #[command(flatten)]
    Component(ComponentCommand),
    #[command(flatten)]
    SceneAsset(SceneAssetCommand),
    #[command(flatten)]
    Logic(LogicGraphCommand),
    #[command(flatten)]
    Animation(AnimationCommand),
    #[command(flatten)]
    Rig(RigCommand),
    #[command(flatten)]
    Proposal(ProposalCommand),
    #[command(flatten)]
    GalleryPlayground(GalleryPlaygroundCommand),
    #[command(flatten)]
    Extension(ExtensionCommand),
    #[command(flatten)]
    AssetFactory(AssetFactoryCommand),
    #[command(flatten)]
    AtlasSprite(AtlasSpriteCommand),
    #[command(flatten)]
    Audio(AudioCommand),
    #[command(flatten)]
    Physics(PhysicsCommand),
    #[command(flatten)]
    Localization(LocalizationCommand),
    #[command(flatten)]
    World(WorldCommand),
    #[command(flatten)]
    ScreenFlow(ScreenFlowCommand),
}

impl Command {
    fn name(&self) -> &'static str {
        match self {
            Command::Scene(command) => command.name(),
            Command::Entity(command) => command.name(),
            Command::Component(command) => command.name(),
            Command::SceneAsset(command) => command.name(),
            Command::Logic(command) => command.name(),
            Command::Animation(command) => command.name(),
            Command::Rig(command) => command.name(),
            Command::Proposal(command) => command.name(),
            Command::GalleryPlayground(command) => command.name(),
            Command::Extension(command) => command.name(),
            Command::AssetFactory(command) => command.name(),
            Command::AtlasSprite(command) => command.name(),
            Command::Audio(command) => command.name(),
            Command::Physics(command) => command.name(),
            Command::Localization(command) => command.name(),
            Command::World(command) => command.name(),
            Command::ScreenFlow(command) => command.name(),
        }
    }
}

/// Errors reported to the caller as structured JSON with a stable code.
/// Scene errors are the shared service's [`SemanticError`]; only the
/// CLI-only kit codes (`incompatible_kit`, `permission_denied`) are
/// defined here, keeping their exit-5 mapping.
pub(super) enum CliError {
    Semantic(SemanticError),
    IncompatibleKit(String),
    KitPermissionDenied(String),
    /// Rig service rejection (TASK-238): code/message/typed fields
    /// forwarded verbatim from `RigContractError` — the same error
    /// object the WASM bridge exposes — so CLI, MCP and GUI rig
    /// errors are equivalent by construction.
    Rig(RigContractError),
    /// Selection resolution rejection (TASK-247): code,
    /// message and typed fields forwarded verbatim from
    /// `SelectionError` — the same error object the GUI
    /// bridge exposes.
    Selection(SelectionError),
    /// Transactional ChangeSet rejection (TASK-248): code,
    /// message and typed fields forwarded verbatim from
    /// `ProposalError` — the same error object the GUI
    /// bridge exposes.
    Proposal(ProposalError),
    /// Playground composition rejection (TASK-256): code,
    /// message and typed fields forwarded verbatim from
    /// `PlaygroundError` — the same error object the SDK
    /// surface exposes.
    Playground(PlaygroundError),
    /// Screen-flow transition rejection (TASK-805): code, message
    /// and typed fields forwarded verbatim from
    /// `ScreenFlowCliError` — the same object every channel
    /// returns, so CLI, MCP and Code Mode screen-flow errors are
    /// equivalent by construction.
    ScreenFlow(ScreenFlowCliError),
    /// Playground flow stopped at a failed step (TASK-256):
    /// carries the full report so the caller sees exactly
    /// which steps committed before the typed failure.
    PlaygroundIncomplete(PlaygroundReport),
    /// Localization service rejection (TASK-802): code, message
    /// and typed fields forwarded verbatim from
    /// `LocalizationServiceError` (`error_object`) — the same
    /// object the Rust service lane returns, so CLI, MCP and
    /// Code Mode localization errors are equivalent by
    /// construction.
    Localization(crate::localization_service::LocalizationServiceError),
}

// ---------------------------------------------------------------------------
// CliError conversions + exit-code map: single home (TASK-279).
//
// Every `From` conversion into `CliError` lives in this block, and the
// code->exit mapping is the `CLI_EXIT_CODES` table further below, so
// adding an error family touches this section only. Families whose
// service error is forwarded verbatim (rig/selection/proposal/
// playground) keep the service's own `code()` in the envelope; kit
// conversions normalize onto the shared semantic codes.
// ---------------------------------------------------------------------------

impl From<SemanticError> for CliError {
    fn from(error: SemanticError) -> Self {
        CliError::Semantic(error)
    }
}

impl From<RigStoreError> for CliError {
    fn from(error: RigStoreError) -> Self {
        match error {
            RigStoreError::Semantic(error) => CliError::Semantic(error),
            RigStoreError::Rig(error) => CliError::Rig(error),
        }
    }
}

impl From<SelectionStoreError> for CliError {
    fn from(error: SelectionStoreError) -> Self {
        match error {
            SelectionStoreError::Semantic(error) => CliError::Semantic(error),
            SelectionStoreError::Selection(error) => CliError::Selection(error),
        }
    }
}

impl From<ProposalError> for CliError {
    fn from(error: ProposalError) -> Self {
        CliError::Proposal(error)
    }
}

impl From<PlaygroundError> for CliError {
    fn from(error: PlaygroundError) -> Self {
        CliError::Playground(error)
    }
}

impl From<crate::localization_service::LocalizationServiceError> for CliError {
    fn from(error: crate::localization_service::LocalizationServiceError) -> Self {
        CliError::Localization(error)
    }
}

impl From<editor_model::localization::LocalizationError> for CliError {
    fn from(error: editor_model::localization::LocalizationError) -> Self {
        CliError::Localization(crate::localization_service::LocalizationServiceError::from(
            error,
        ))
    }
}

impl From<ScreenFlowCliError> for CliError {
    fn from(error: ScreenFlowCliError) -> Self {
        CliError::ScreenFlow(error)
    }
}

impl From<ChangeSetStoreError> for CliError {
    fn from(error: ChangeSetStoreError) -> Self {
        match error {
            ChangeSetStoreError::Semantic(error) => CliError::Semantic(error),
            ChangeSetStoreError::Proposal(error) => CliError::Proposal(error),
        }
    }
}

impl From<crate::extension::generator::GeneratorError> for CliError {
    fn from(error: crate::extension::generator::GeneratorError) -> Self {
        use crate::extension::generator::GeneratorError as G;
        match error {
            G::Incompatible(message) => CliError::IncompatibleKit(message),
            G::PermissionDenied(message) => CliError::KitPermissionDenied(message),
            G::DuplicateId(id) => CliError::Semantic(SemanticError::AlreadyExists(id)),
            G::NotFound(id) => CliError::Semantic(SemanticError::NotFound(id)),
            G::Store(store) => CliError::Semantic(SemanticError::Store(store)),
            other => CliError::Semantic(SemanticError::InvalidInput(other.to_string())),
        }
    }
}

impl From<AssetFactoryError> for CliError {
    fn from(error: AssetFactoryError) -> Self {
        use crate::extension::asset_factory::AssetFactoryError as A;
        match error {
            A::UnknownProvider(id) | A::UnknownProfile(id) | A::CandidateNotFound(id) => {
                CliError::Semantic(SemanticError::NotFound(id))
            }
            A::Store(store) => CliError::Semantic(SemanticError::Store(store)),
            other => CliError::Semantic(SemanticError::InvalidInput(other.to_string())),
        }
    }
}

impl From<KitError> for CliError {
    fn from(error: KitError) -> Self {
        match error {
            KitError::Incompatible(message) => CliError::IncompatibleKit(message),
            KitError::PermissionDenied(message) => CliError::KitPermissionDenied(message),
            KitError::DuplicateId(id) => CliError::Semantic(SemanticError::AlreadyExists(id)),
            KitError::NotFound(id) => CliError::Semantic(SemanticError::NotFound(id)),
            KitError::InvalidManifest(message) => {
                CliError::Semantic(SemanticError::InvalidInput(message))
            }
            KitError::Store(store) => CliError::Semantic(SemanticError::Store(store)),
        }
    }
}

impl From<GalleryError> for CliError {
    fn from(error: GalleryError) -> Self {
        match error {
            GalleryError::NotFound(message) => CliError::Semantic(SemanticError::NotFound(message)),
            GalleryError::Invalid(message) => {
                CliError::Semantic(SemanticError::InvalidInput(message))
            }
            // A blocked instantiate/preview names every blocker in
            // the message; exit 5 (invalid_input) — nothing was
            // written, and the blockers are the actionable payload.
            GalleryError::Blocked(blockers) => CliError::Semantic(SemanticError::InvalidInput(
                format!("blocked: {}", blockers.join("; ")),
            )),
            GalleryError::Store(store) => CliError::Semantic(SemanticError::Store(store)),
            GalleryError::Kit(error) => CliError::from(error),
            GalleryError::Generator(error) => CliError::from(error),
            GalleryError::Compose(error) => match error {
                crate::design_lens::ComposeError::Conflicts(conflicts) => CliError::Semantic(
                    SemanticError::InvalidInput(format!("kit composition conflict: {conflicts:?}")),
                ),
                crate::design_lens::ComposeError::Kit(error) => CliError::from(error),
            },
        }
    }
}

impl From<DesignLensError> for CliError {
    fn from(error: DesignLensError) -> Self {
        match error {
            DesignLensError::GddNotFound(path) => CliError::Semantic(SemanticError::NotFound(path)),
            DesignLensError::Store(store) => CliError::Semantic(SemanticError::Store(store)),
            other => CliError::Semantic(SemanticError::InvalidInput(other.to_string())),
        }
    }
}

/// Error families distinguished by the exit-code table: each wraps a
/// service error whose `code()` vocabulary maps onto exit bands
/// (3 not-found family, 4 conflict, 5 caller input, 6 environment).
#[derive(Clone, Copy, PartialEq, Eq)]
enum CliErrorFamily {
    Semantic,
    Rig,
    Selection,
    Proposal,
    Playground,
    Localization,
    ScreenFlow,
}

impl CliErrorFamily {
    /// Exit code for service codes not listed in `CLI_EXIT_CODES`:
    /// semantic failures are environmental (6, like `store_error`);
    /// the model families treat unlisted codes as caller-input
    /// failures (5).
    fn default_exit(self) -> i32 {
        match self {
            CliErrorFamily::Semantic => 6,
            _ => 5,
        }
    }
}

/// Single code->exit map for `CliError` (TASK-279), transcribed from
/// the former per-variant matches in `exit_code`. Keep rows in sync
/// with each service's `code()` vocabulary; unlisted codes fall back
/// to `CliErrorFamily::default_exit`.
const CLI_EXIT_CODES: &[(CliErrorFamily, ErrorCode, i32)] = &[
    // Semantic (shared scene service): not_found 3, conflict family
    // 4, invalid_input 5, everything else (store_error) 6 via default.
    (CliErrorFamily::Semantic, ErrorCode::NotFound, 3),
    (CliErrorFamily::Semantic, ErrorCode::AlreadyExists, 4),
    (CliErrorFamily::Semantic, ErrorCode::RevisionConflict, 4),
    (CliErrorFamily::Semantic, ErrorCode::InvalidInput, 5),
    // Rig (TASK-238): conflict 4, unknown-target family 3,
    // service_unavailable (environment) 6, model rejections 5.
    (CliErrorFamily::Rig, ErrorCode::RevisionConflict, 4),
    (CliErrorFamily::Rig, ErrorCode::UnknownDefinition, 3),
    (CliErrorFamily::Rig, ErrorCode::UnknownInstance, 3),
    (CliErrorFamily::Rig, ErrorCode::OrphanInstance, 3),
    (CliErrorFamily::Rig, ErrorCode::NoRigState, 3),
    (CliErrorFamily::Rig, ErrorCode::ServiceUnavailable, 6),
    // Selection (TASK-247): mirrors the rig mapping; a missing
    // catalog context is environmental (6).
    (CliErrorFamily::Selection, ErrorCode::RevisionConflict, 4),
    (CliErrorFamily::Selection, ErrorCode::UnknownEntity, 3),
    (CliErrorFamily::Selection, ErrorCode::UnknownAsset, 3),
    (CliErrorFamily::Selection, ErrorCode::UnknownInstance, 3),
    (CliErrorFamily::Selection, ErrorCode::UnknownBone, 3),
    (CliErrorFamily::Selection, ErrorCode::OrphanInstance, 3),
    (CliErrorFamily::Selection, ErrorCode::NoRigState, 3),
    (CliErrorFamily::Selection, ErrorCode::CatalogRequired, 6),
    // Proposal (TASK-248): mirrors the selection mapping; base/
    // selection conflicts 4, unknown-proposal/target family 3.
    (CliErrorFamily::Proposal, ErrorCode::RevisionConflict, 4),
    (CliErrorFamily::Proposal, ErrorCode::UnknownEntity, 3),
    (CliErrorFamily::Proposal, ErrorCode::UnknownAsset, 3),
    (CliErrorFamily::Proposal, ErrorCode::UnknownInstance, 3),
    (CliErrorFamily::Proposal, ErrorCode::UnknownBone, 3),
    (CliErrorFamily::Proposal, ErrorCode::UnknownChangeSet, 3),
    (CliErrorFamily::Proposal, ErrorCode::OrphanInstance, 3),
    (CliErrorFamily::Proposal, ErrorCode::NoRigState, 3),
    // Playground (TASK-256): mirrors the proposal mapping; unknown
    // variant/experiment/generator codes also exit 3, catalog and
    // sandbox environment failures exit 6.
    (CliErrorFamily::Playground, ErrorCode::RevisionConflict, 4),
    (CliErrorFamily::Playground, ErrorCode::UnknownEntity, 3),
    (CliErrorFamily::Playground, ErrorCode::UnknownAsset, 3),
    (CliErrorFamily::Playground, ErrorCode::UnknownInstance, 3),
    (CliErrorFamily::Playground, ErrorCode::UnknownBone, 3),
    (CliErrorFamily::Playground, ErrorCode::UnknownChangeSet, 3),
    (CliErrorFamily::Playground, ErrorCode::UnknownVariant, 3),
    (CliErrorFamily::Playground, ErrorCode::UnknownExperiment, 3),
    (CliErrorFamily::Playground, ErrorCode::GeneratorNotFound, 3),
    (CliErrorFamily::Playground, ErrorCode::CatalogRequired, 6),
    (CliErrorFamily::Playground, ErrorCode::SandboxUnavailable, 6),
    // Localization (TASK-802): revision conflicts 4, unknown
    // entry 3, everything else (invalid input, scope mismatch,
    // model rejections) is a caller-input failure (5).
    (CliErrorFamily::Localization, ErrorCode::RevisionConflict, 4),
    (CliErrorFamily::Localization, ErrorCode::NotFound, 3),
    // Screen flow (TASK-805): revision conflicts 4, unknown
    // transition edge 3, everything else (invalid input, model
    // validation rejections) is a caller-input failure (5).
    (CliErrorFamily::ScreenFlow, ErrorCode::RevisionConflict, 4),
    (CliErrorFamily::ScreenFlow, ErrorCode::NotFound, 3),
];

impl CliError {
    fn exit_code(&self) -> i32 {
        // Kit codes and a stopped playground flow are fixed by
        // construction (no service `code()` to look up): both are
        // caller-input failures (exit 5).
        let (family, code) = match self {
            CliError::Semantic(error) => (CliErrorFamily::Semantic, error.code()),
            CliError::Rig(error) => (CliErrorFamily::Rig, error.code()),
            CliError::Selection(error) => (CliErrorFamily::Selection, error.code()),
            CliError::Proposal(error) => (CliErrorFamily::Proposal, error.code()),
            CliError::Playground(error) => (CliErrorFamily::Playground, error.code()),
            CliError::Localization(error) => (CliErrorFamily::Localization, error.code()),
            CliError::ScreenFlow(error) => (CliErrorFamily::ScreenFlow, error.code()),
            CliError::IncompatibleKit(_) | CliError::KitPermissionDenied(_) => return 5,
            CliError::PlaygroundIncomplete(_) => return 5,
        };
        CLI_EXIT_CODES
            .iter()
            .find(|(entry_family, entry_code, _)| *entry_family == family && *entry_code == code)
            .map_or_else(|| family.default_exit(), |(_, _, exit)| *exit)
    }

    fn to_json(&self, command: &str) -> Value {
        let error = match self {
            CliError::Semantic(error) => error.error_object(),
            CliError::IncompatibleKit(message) => {
                json!({ "code": ErrorCode::IncompatibleKit, "message": message })
            }
            CliError::KitPermissionDenied(message) => {
                json!({ "code": ErrorCode::PermissionDenied, "message": message })
            }
            CliError::Rig(error) => error.error_object(),
            CliError::Localization(error) => error.error_object(),
            CliError::Selection(error) => error.error_object(),
            CliError::Proposal(error) => error.error_object(),
            CliError::Playground(error) => error.error_object(),
            CliError::ScreenFlow(error) => error.error_object(),
            CliError::PlaygroundIncomplete(report) => {
                let mut error = json!({
                    "code": ErrorCode::FlowIncomplete,
                    "message": format!(
                        "playground flow '{}' stopped at step {} ({})",
                        report.flow_id,
                        report.failure.as_ref().map(|f| f.index).unwrap_or(usize::MAX),
                        report.failure.as_ref().map(|f| f.kind.as_str()).unwrap_or("?"),
                    ),
                    "report": serde_json::to_value(report).expect("report serializes"),
                });
                if let Some(failure) = &report.failure {
                    error["failed_step"] =
                        serde_json::to_value(failure).expect("step failure serializes");
                }
                error
            }
        };
        json!({ "ok": false, "command": command, "error": error })
    }
}

/// Adapter for the service error constructor used by kit arms.
pub(super) fn invalid_input(message: String) -> CliError {
    CliError::Semantic(SemanticError::InvalidInput(message))
}

pub(super) fn optional_json_arg(
    raw: &Option<String>,
    label: &str,
) -> Result<Option<Value>, CliError> {
    match raw {
        Some(raw) => Ok(Some(parse_json_arg(raw, label)?)),
        None => Ok(None),
    }
}

pub(super) fn authoring_service(project_dir: &PathBuf) -> Result<SceneService, CliError> {
    Ok(SceneService::open_project(project_dir)?)
}

/// Parse a JSON argument value; malformed JSON is `invalid_input`.
pub(super) fn parse_json_arg(raw: &str, label: &str) -> Result<Value, CliError> {
    serde_json::from_str(raw)
        .map_err(|e| invalid_input(format!("--{label} is not valid JSON: {e}")))
}

/// Parse an optional JSON array of component instances (TASK-192).
pub(super) fn parse_components(raw: Option<String>) -> Result<Vec<ComponentInstance>, CliError> {
    match raw {
        None => Ok(Vec::new()),
        Some(text) => serde_json::from_str(&text)
            .map_err(|e| invalid_input(format!("--components is not a JSON component array: {e}"))),
    }
}

/// Success envelope for a scene mutation: shared summary fields plus
/// operation-specific extras, with `ok`/`command` keys.
pub(super) fn scene_envelope(info: &SceneInfo, command: &str, extra: Value) -> Value {
    let mut out = info.to_json();
    out["ok"] = json!(true);
    out["command"] = json!(command);
    if let Some(obj) = extra.as_object() {
        for (key, value) in obj {
            out[key] = value.clone();
        }
    }
    out
}

/// Success envelope for a Logic Graph mutation: shared summary
/// fields plus operation-specific extras (TASK-193).
pub(super) fn graph_envelope(info: &LogicGraphInfo, command: &str, extra: Value) -> Value {
    let mut out = serde_json::to_value(info).expect("graph info serializes");
    out["ok"] = json!(true);
    out["command"] = json!(command);
    if let Some(obj) = extra.as_object() {
        for (key, value) in obj {
            out[key] = value.clone();
        }
    }
    out
}

pub(super) fn kit_session(project_dir: &PathBuf) -> Result<EditorSession, CliError> {
    let store = Arc::new(
        FilesystemProjectStore::new(project_dir)
            .map_err(|e| CliError::Semantic(SemanticError::from_store(e)))?,
    );
    Ok(EditorSession::with_builtins(store, Arc::new(SystemClock)))
}

pub(super) enum Outcome {
    Json(Value),
    Raw(String),
}

/// Thin dispatcher (TASK-279, TASK-703): routes each command
/// family to its group handler. Adding a command touches this
/// table plus its family submodule (enum variant, `name()` arm
/// and handler arm); the compiler rejects any variant missing
/// from both matches.
/// Grouping by domain also keeps each dispatch frame small —
/// the Asset Factory commands were already split out for tokio
/// worker stacks (TASK-228) and `execute` runs dispatch on a
/// generously stacked thread.
fn run(cli: Cli, apply: &dyn ApplyCommandFn) -> Result<Outcome, CliError> {
    match cli.command {
        Command::Scene(command) => run_scene_command(command),
        Command::Entity(command) => run_entity_command(command),
        Command::Component(command) => run_component_command(command),
        Command::SceneAsset(command) => run_scene_asset_command(command),
        Command::Logic(command) => run_logic_command(command),
        Command::Animation(command) => run_animation_command(command),
        Command::Rig(command) => run_rig_command(command),
        Command::Proposal(command) => run_proposal_command(command, apply),
        Command::GalleryPlayground(command) => run_gallery_command(command, apply),
        Command::Extension(command) => run_extension_command(command),
        Command::AssetFactory(command) => run_asset_factory_command(command),
        Command::AtlasSprite(command) => run_atlas_sprite_command(command),
        Command::Audio(command) => run_audio_command(command),
        Command::Physics(command) => run_physics_command(command),
        Command::Localization(command) => run_localization_command(command),
        Command::World(command) => run_world_command(command),
        Command::ScreenFlow(command) => run_screen_flow_command(command),
    }
}

/// Outcome of one [`execute`] call: the exact exit code and streams
/// the short-lived binary would have produced.
pub struct ExecResult {
    /// Process exit code (0 on success).
    pub exit_code: i32,
    /// Stdout text (success envelope JSON, or clap help).
    pub stdout: String,
    /// Stderr text (error envelope JSON, or clap usage errors).
    pub stderr: String,
}

/// Execute one `editor-scene-cli` invocation in-process.
///
/// `args` excludes the program name (the SDK's transport contract).
/// Returns the exit code and captured streams the binary would have
/// produced, so transports can forward them verbatim.
pub fn execute(
    args: Vec<String>,
    apply: impl ApplyCommandFn + Send + Sync + 'static,
) -> ExecResult {
    // The dispatch (clap parse + the large `run` match + session
    // construction) needs more stack than tokio worker threads
    // provide by default: the MCP server's `generator.list` path
    // overflowed a 2 MiB stack after the TASK-228 command arms
    // were added (verified against the pre-C22 base, which fit).
    // Run the real dispatch on a generously-stacked thread and
    // propagate panics to the caller unchanged.
    let fallback = args.clone();
    // The applier crosses to the dispatch thread (and back to
    // the fallback path if spawning fails), so it travels as a
    // shared owned trait object (TASK-283: supplied by the
    // calling borde, never named here).
    let apply: Arc<dyn ApplyCommandFn + Send + Sync> = Arc::new(apply);
    let fallback_apply = Arc::clone(&apply);
    let worker = std::thread::Builder::new()
        .name("scene-cli-dispatch".to_string())
        .stack_size(16 * 1024 * 1024)
        .spawn(move || execute_inner(args, &*apply));
    match worker {
        Ok(handle) => match handle.join() {
            Ok(result) => result,
            Err(payload) => std::panic::resume_unwind(payload),
        },
        Err(_) => execute_inner(fallback, &*fallback_apply),
    }
}

fn execute_inner(args: Vec<String>, apply: &dyn ApplyCommandFn) -> ExecResult {
    let mut argv = vec!["editor-scene-cli".to_string()];
    argv.extend(args);
    let cli = match Cli::try_parse_from(argv) {
        Ok(cli) => cli,
        Err(error) => {
            let rendered = error.render().to_string();
            return if error.use_stderr() {
                ExecResult {
                    exit_code: error.exit_code(),
                    stdout: String::new(),
                    stderr: rendered,
                }
            } else {
                ExecResult {
                    exit_code: error.exit_code(),
                    stdout: rendered,
                    stderr: String::new(),
                }
            };
        }
    };
    let command = cli.command.name();
    match run(cli, apply) {
        Ok(Outcome::Json(value)) => ExecResult {
            exit_code: 0,
            stdout: format!(
                "{}\n",
                serde_json::to_string(&value).expect("success envelope always serializes")
            ),
            stderr: String::new(),
        },
        Ok(Outcome::Raw(text)) => ExecResult {
            exit_code: 0,
            stdout: format!("{text}\n"),
            stderr: String::new(),
        },
        Err(error) => ExecResult {
            exit_code: error.exit_code(),
            stdout: String::new(),
            stderr: format!(
                "{}\n",
                serde_json::to_string(&error.to_json(command))
                    .expect("error envelope always serializes")
            ),
        },
    }
}
