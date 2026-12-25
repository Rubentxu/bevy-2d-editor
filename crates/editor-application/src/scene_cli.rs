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

use std::path::PathBuf;
use std::sync::Arc;

use crate::adapters::filesystem::{FilesystemProjectStore, SystemClock};
use crate::extension::asset_factory::{
    AssetFactory, AssetFactoryError, AssetKind, GenerateRequest, ImportEntry, cli_factory,
    load_recipe_registry, save_recipe_registry,
};
use crate::extension::generator::{
    GeneratorRegistry, PermissionGrants, describe_generator, install_generator_from_dir,
    list_generators, uninstall_generator,
};
use crate::design_lens::{
    DesignLensContext, DesignLensError, GddIndex, RefUniverse, builtin_design_lenses,
    builtin_lens, query_design_lens, rebuild_index_from_store,
};
use crate::extension::generator::read_installed_generators;
use crate::extension::kit::{
    KitError, ensure_source_within_project, install_kit, list_kits, read_installed_kits,
    uninstall_kit,
};
use crate::logic_animation::LogicGraphInfo;
use crate::rig_service::RigStoreError;
use crate::changeset_service::ChangeSetStoreError;
use crate::discovery::{CompositionPlan, DiscoveryQuery};
use crate::gallery::{
    GalleryError, GalleryInstantiateRequest, GalleryPreviewRequest, GalleryQuery,
    GalleryRemixRequest,
};
use crate::playground::{
    PlaygroundError, PlaygroundFlow, PlaygroundReport, PlaygroundSession,
};
use crate::selection_service::SelectionStoreError;
use crate::ports::project_store::StoreError;
use crate::scene_service::{SceneInfo, SceneService, SemanticError, parse_scene_document};
use crate::session::EditorSession;
use clap::{Parser, Subcommand};
use editor_model::animation_clip::{AnimationClip, AnimationMarker};
use editor_model::error_code::ErrorCode;
use editor_model::component::ComponentInstance;
use editor_model::logic_operation_log::LogicCommand;
use editor_model::ids::StableId;
use editor_model::principal::Principal;
use editor_model::rig_contract::{RigContractError, RigOp, RigOutcome, RigResponseMode};
use editor_model::operation_log::ApplyCommandFn;
use editor_model::pending_change_set::{PendingChangeSet, ProposalError};
use editor_model::semantic_selection::{NewAnnotation, Selection, SelectionError};
use editor_model::recipes::RecipeRegistry;
use editor_model::time::Timestamp;
use serde_json::{Value, json};

/// Native, non-interactive CLI for editor scenes in a project directory.
#[derive(Debug, Parser)]
#[command(name = "editor-scene-cli", version, about, long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Create a new empty scene. Fails with `already_exists` (exit 4)
    /// if the path already holds a scene; nothing is overwritten.
    Create {
        /// Project directory holding the scene layout (e.g. `scenes/*.scene.json`).
        #[arg(long)]
        project_dir: PathBuf,
        /// Logical store path of the scene, e.g. `scenes/main.scene.json`.
        #[arg(long)]
        path: String,
        /// Stable identifier stored in the new scene document.
        #[arg(long)]
        scene_id: String,
        /// Human-readable scene name (defaults to the scene id).
        #[arg(long)]
        name: Option<String>,
    },
    /// Save a scene document from a JSON file into the project.
    /// With `--expected-revision`, refuses to write (exit 4,
    /// `revision_conflict`) when the stored scene has moved on.
    Save {
        /// Project directory holding the scene layout.
        #[arg(long)]
        project_dir: PathBuf,
        /// Logical store path of the scene, e.g. `scenes/main.scene.json`.
        #[arg(long)]
        path: String,
        /// JSON file holding the scene document to store.
        #[arg(long)]
        from: PathBuf,
        /// Expected current revision (SHA-256 hex from `open`/`get`).
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Reopen a scene and print its full document plus revision.
    Open {
        /// Project directory holding the scene layout.
        #[arg(long)]
        project_dir: PathBuf,
        /// Logical store path of the scene, e.g. `scenes/main.scene.json`.
        #[arg(long)]
        path: String,
    },
    /// Query scene metadata (id, name, version, entity count, revision)
    /// without the document body.
    Get {
        /// Project directory holding the scene layout.
        #[arg(long)]
        project_dir: PathBuf,
        /// Logical store path of the scene, e.g. `scenes/main.scene.json`.
        #[arg(long)]
        path: String,
    },
    /// List stored entries under a logical prefix.
    List {
        /// Project directory holding the scene layout.
        #[arg(long)]
        project_dir: PathBuf,
        /// Logical path prefix (default: the whole project).
        #[arg(long, default_value = "")]
        prefix: String,
    },
    /// Print the executable capability inventory (TASK-171 contract).
    Capabilities,
    /// Create an entity in a stored scene (TASK-192). `--components`
    /// is a JSON array of `{type_id, values}` objects; schema
    /// defaults are materialized by the service.
    EntityCreate {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        id: String,
        #[arg(long)]
        name: String,
        /// JSON array of component instances (default: none).
        #[arg(long)]
        components: Option<String>,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Rename an entity in a stored scene (TASK-192).
    EntityRename {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        id: String,
        #[arg(long)]
        new_name: String,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Delete an entity; its children move to the scene root (TASK-192).
    EntityDelete {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        id: String,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Read one entity from a stored scene (TASK-192).
    EntityGet {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        id: String,
    },
    /// List entity summaries of a stored scene (TASK-192).
    EntityList {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
    },
    /// Move an entity under a new parent; omit `--new-parent` for the
    /// scene root (TASK-192).
    EntityReparent {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        id: String,
        #[arg(long)]
        new_parent: Option<String>,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Rename the scene document's display name (TASK-192).
    SceneRename {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Attach a component to an entity (TASK-192). `--values` is a
    /// JSON object (default `{}`); schema defaults are materialized.
    ComponentAdd {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        entity_id: String,
        #[arg(long)]
        type_id: String,
        #[arg(long)]
        values: Option<String>,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Remove a component from an entity (TASK-192). Removing an
    /// absent component succeeds with `"removed": false`.
    ComponentRemove {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        entity_id: String,
        #[arg(long)]
        type_id: String,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Set one component field by dotted path, e.g.
    /// `--field-path translation.x` (TASK-192).
    ComponentSetField {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        entity_id: String,
        #[arg(long)]
        type_id: String,
        #[arg(long)]
        field_path: String,
        /// JSON value to store at the field.
        #[arg(long)]
        value: String,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Set the same field on several entities at once (TASK-192).
    /// `--entity-ids` is comma-separated.
    ComponentSetFieldMultiple {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long, value_delimiter = ',')]
        entity_ids: Vec<String>,
        #[arg(long)]
        type_id: String,
        #[arg(long)]
        field_path: String,
        #[arg(long)]
        value: String,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// List component schemas attachable in this project (TASK-192).
    SchemasList {
        #[arg(long)]
        project_dir: PathBuf,
    },
    /// Place a Scene Asset as a new Scene Instance (TASK-192).
    /// `--translation` is a JSON object (e.g. `{"x":1,"y":2}`).
    InstancePlace {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        /// Logical path of the Scene Asset, e.g. `characters/hero`.
        #[arg(long)]
        asset_ref: String,
        #[arg(long)]
        translation: Option<String>,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Remove a placed Scene Instance (TASK-192).
    InstanceRemove {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        instance_id: String,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Import a binary texture file into `resources/` of the project
    /// (TASK-192), writing its `.meta.json` sidecar.
    AssetImport {
        #[arg(long)]
        project_dir: PathBuf,
        /// File to import (read by this process).
        #[arg(long)]
        from: PathBuf,
        /// In-project asset name, e.g. `hero.png`.
        #[arg(long)]
        name: String,
        /// MIME type, e.g. `image/png`.
        #[arg(long)]
        mime_type: String,
    },
    /// Create an empty Scene Asset body plus catalog entry (TASK-192).
    AssetCreate {
        #[arg(long)]
        project_dir: PathBuf,
        /// Logical path, e.g. `characters/hero`.
        #[arg(long)]
        logical_path: String,
        /// Role: actor|fragment|screen|level|ui|effect.
        #[arg(long)]
        role: String,
    },
    /// List Scene Assets stored in the project (TASK-192).
    AssetList {
        #[arg(long)]
        project_dir: PathBuf,
    },
    /// Reopen a Scene Asset body (TASK-192).
    AssetOpen {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        logical_path: String,
    },
    /// Add an entity to a Scene Asset (TASK-192). `--components` is a
    /// JSON array of `{type_id, values}` objects.
    AssetAddEntity {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        logical_path: String,
        #[arg(long)]
        local_id: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        local_path: Option<String>,
        #[arg(long)]
        components: Option<String>,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Paint one tile on a Scene Asset TileLayer (TASK-192).
    AssetPaintTile {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        logical_path: String,
        #[arg(long)]
        layer_id: String,
        #[arg(long)]
        x: i32,
        #[arg(long)]
        y: i32,
        #[arg(long)]
        tileset_id: String,
        #[arg(long)]
        local_index: u32,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Erase one tile from a Scene Asset TileLayer (TASK-192).
    AssetEraseTile {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        logical_path: String,
        #[arg(long)]
        layer_id: String,
        #[arg(long)]
        x: i32,
        #[arg(long)]
        y: i32,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Create an empty Logic Graph body (TASK-193).
    LogicCreate {
        #[arg(long)]
        project_dir: PathBuf,
        /// Logical path, e.g. `logic/jump`.
        #[arg(long)]
        logical_path: String,
    },
    /// Reopen a Logic Graph body (TASK-193).
    LogicOpen {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        logical_path: String,
    },
    /// List stored Logic Graph bodies (TASK-193).
    LogicList {
        #[arg(long)]
        project_dir: PathBuf,
    },
    /// List authorable built-in node types with ports (TASK-193).
    LogicNodeTypes {
        #[arg(long)]
        project_dir: PathBuf,
    },
    /// Validate a stored Logic Graph; issues list is empty when valid (TASK-193).
    LogicValidate {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        logical_path: String,
    },
    /// Add a node of a known type to a Logic Graph (TASK-193).
    /// `--field-values` is a JSON object (default `{}`).
    LogicAddNode {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        logical_path: String,
        #[arg(long)]
        node_id: String,
        #[arg(long)]
        node_type_id: String,
        #[arg(long)]
        field_values: Option<String>,
        /// Required for `rust-controller` nodes.
        #[arg(long)]
        controller_id: Option<String>,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Remove a node (and its touching edges) from a Logic Graph (TASK-193).
    LogicRemoveNode {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        logical_path: String,
        #[arg(long)]
        node_id: String,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Set one node field by dotted path (TASK-193).
    LogicSetNodeField {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        logical_path: String,
        #[arg(long)]
        node_id: String,
        #[arg(long)]
        field_path: String,
        /// JSON value to store at the field.
        #[arg(long)]
        value: String,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Connect two ports; port-type and cycle validation apply (TASK-193).
    LogicConnect {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        logical_path: String,
        #[arg(long)]
        from_node: String,
        #[arg(long)]
        from_port: String,
        #[arg(long)]
        to_node: String,
        #[arg(long)]
        to_port: String,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Disconnect two ports; a missing edge succeeds with `"removed": false` (TASK-193).
    LogicDisconnect {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        logical_path: String,
        #[arg(long)]
        from_node: String,
        #[arg(long)]
        from_port: String,
        #[arg(long)]
        to_node: String,
        #[arg(long)]
        to_port: String,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Apply one raw model LogicCommand JSON (inverse replay for undo) (TASK-193).
    LogicApply {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        logical_path: String,
        /// JSON LogicCommand, e.g. `{"type":"RemoveNode","node_id":"n1"}`.
        #[arg(long)]
        command_json: String,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Bind a Logic Graph to a scene entity (TASK-193).
    LogicBind {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        entity_id: String,
        #[arg(long)]
        logical_path: String,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Remove an entity's logic binding (TASK-193).
    LogicUnbind {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        entity_id: String,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Create or replace one scene animation clip (TASK-193).
    /// `--clip` is a JSON AnimationClip object.
    AnimClipUpsert {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        clip: String,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Remove one scene animation clip by name (TASK-193).
    AnimClipRemove {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Rename one scene animation clip (TASK-193).
    AnimClipRename {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        old_name: String,
        #[arg(long)]
        new_name: String,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// List a scene's animation clips (TASK-193).
    AnimClipList {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
    },
    /// Add one timed marker to a clip (TASK-193).
    AnimMarkerAdd {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        clip_name: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        elapsed_ms: u32,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Remove one timed marker from a clip (TASK-193).
    AnimMarkerRemove {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        clip_name: String,
        #[arg(long)]
        marker_name: String,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Assign a clip to an entity's Sprite2D; omit `--clip-name` to clear (TASK-193).
    AnimAssign {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        entity_id: String,
        #[arg(long)]
        clip_name: Option<String>,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Summarize the rig studio state stored in a scene (TASK-238).
    /// `--expected-revision` is not taken: reads are unguarded.
    RigGet {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
    },
    /// Resolve a semantic selection (TASK-247) against a
    /// stored scene. `--selection` is a `Selection` JSON
    /// document whose refs carry the revision the caller
    /// observed; a stale ref fails with the typed
    /// `revision_conflict` error and resolves nothing. The
    /// operation is read-only: nothing is written.
    SelectionResolve {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        /// `Selection` JSON (`{"refs":[{target, observed_revision}]}`).
        #[arg(long)]
        selection: String,
    },
    /// Create an annotation over a selection (TASK-247).
    /// `--annotation` is a `NewAnnotation` JSON document; the
    /// annotation is returned in the envelope and is **not**
    /// persisted — creating it never modifies the project.
    SelectionAnnotate {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        /// `NewAnnotation` JSON.
        #[arg(long)]
        annotation: String,
    },
    /// Preview a transactional ChangeSet proposal (TASK-248) on a clone; stored scene never written.
    ChangeSetPreview {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        /// `PendingChangeSet` JSON.
        #[arg(long)]
        change_set: String,
    },
    /// Run a contextual discovery query (TASK-249) over a stored scene. Read-only.
    DiscoveryQuery {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        /// `DiscoveryQuery` JSON.
        #[arg(long)]
        query: String,
    },
    /// Apply a transactional ChangeSet proposal atomically (TASK-248); any failure leaves the stored scene byte-identical.
    ChangeSetApply {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        /// `PendingChangeSet` JSON.
        #[arg(long)]
        change_set: String,
    },
    /// Validate a composition plan (TASK-249); the report names blocked steps and executes nothing.
    DiscoveryPlan {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        /// `CompositionPlan` JSON.
        #[arg(long)]
        plan: String,
    },
    /// List compositions in the local gallery (TASK-255). Read-only.
    GalleryList {
        #[arg(long)]
        project_dir: PathBuf,
        /// Local gallery checkout root (default: the project dir);
        /// must live inside the project (TASK-182 rule).
        #[arg(long)]
        gallery_root: Option<PathBuf>,
        /// `GalleryQuery` JSON (default: everything, first page).
        #[arg(long)]
        query: Option<String>,
    },
    /// Describe one gallery composition with its resolution verdict (TASK-255). Read-only.
    GalleryDescribe {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        gallery_root: Option<PathBuf>,
        /// Gallery entry id, e.g. `gallery.composition-lab`.
        #[arg(long)]
        id: String,
    },
    /// Preview a gallery composition against this project (TASK-255); writes nothing.
    GalleryPreview {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        gallery_root: Option<PathBuf>,
        /// Gallery entry id.
        #[arg(long)]
        id: String,
        /// Parameter object JSON (default: schema defaults).
        #[arg(long)]
        params: Option<String>,
        /// Execution seed (required for generator entries).
        #[arg(long)]
        seed: Option<u64>,
        /// Scene target path (scene entries).
        #[arg(long)]
        target_path: Option<String>,
    },
    /// Instantiate a gallery composition into this project (TASK-255); a blocked preview refuses before any write.
    GalleryInstantiate {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        gallery_root: Option<PathBuf>,
        /// Gallery entry id.
        #[arg(long)]
        id: String,
        /// Parameter object JSON (default: schema defaults).
        #[arg(long)]
        params: Option<String>,
        /// Execution seed (required for generator entries).
        #[arg(long)]
        seed: Option<u64>,
        /// Scene target path (scene entries).
        #[arg(long)]
        target_path: Option<String>,
    },
    /// Remix a scene gallery composition as an independent copy with provenance (TASK-255).
    GalleryRemix {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        gallery_root: Option<PathBuf>,
        /// Gallery entry id (scene entries only).
        #[arg(long)]
        id: String,
        /// Store path the copy is written to.
        #[arg(long)]
        target_path: String,
        /// Scene id the copy carries.
        #[arg(long)]
        new_scene_id: String,
        /// Author wire string (`agent:<id>`, `user`, ...).
        #[arg(long, default_value = "agent:gallery")]
        author: String,
        /// Remix time, ms since the unix epoch (default: now).
        #[arg(long)]
        at_ms: Option<u64>,
        /// Why the remix exists.
        #[arg(long, default_value = "")]
        reason: String,
    },
    /// Run one playground composition flow (TASK-256) over a stored scene: discovery, experiment variants, publish/preview/annotate/approve, playtest — the same shared cores an SDK session runs. An incomplete flow exits non-zero with the full report in the error object.
    PlaygroundRun {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        /// `PlaygroundFlow` JSON.
        #[arg(long)]
        flow: String,
    },
    /// Playground workspace diagnosis (TASK-256): stored scene summary plus the (one-shot: empty) session books and declared NOT_RUN surfaces. Read-only.
    PlaygroundSnapshot {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
    },
    /// Reject a ChangeSet proposal (TASK-248) without writing anything.
    ChangeSetReject {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        /// `PendingChangeSet` JSON.
        #[arg(long)]
        change_set: String,
    },
    /// Create a rig from a template slug (TASK-238, slug form of
    /// `RigOp::CreateFromTemplateSlug`). `--seed` defaults to 42,
    /// like the GUI bridge. `--expected-revision` is the *rig*
    /// revision (`""` = expect no rig state yet), not the scene
    /// revision other authoring ops guard on — see `rig-get`.
    RigCreate {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        slug: String,
        #[arg(long)]
        size: f32,
        #[arg(long, default_value_t = 42)]
        seed: u64,
        #[arg(long)]
        expected_revision: Option<String>,
        /// Include the full next rig state as `rig_state` in the
        /// response (TASK-260 snapshot opt-in; default delta-only).
        #[arg(long)]
        include_snapshot: bool,
    },
    /// Set a bone's pose rotation override, radians (TASK-238).
    RigSetBoneRotation {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        bone: String,
        #[arg(long, allow_negative_numbers = true)]
        rotation_rad: f32,
        #[arg(long, default_value_t = 0.0)]
        snap_rad: f32,
        #[arg(long)]
        expected_revision: Option<String>,
        /// Include the full next rig state as `rig_state` in the
        /// response (TASK-260 snapshot opt-in; default delta-only).
        #[arg(long)]
        include_snapshot: bool,
    },
    /// Set a bone's pose translation override, parent space (TASK-238).
    RigSetBoneTranslation {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        bone: String,
        #[arg(long, allow_negative_numbers = true)]
        x: f32,
        #[arg(long, allow_negative_numbers = true)]
        y: f32,
        #[arg(long, default_value_t = 0.0)]
        snap_units: f32,
        #[arg(long)]
        expected_revision: Option<String>,
        /// Include the full next rig state as `rig_state` in the
        /// response (TASK-260 snapshot opt-in; default delta-only).
        #[arg(long)]
        include_snapshot: bool,
    },
    /// Move the IK goal target; the re-solved pose is committed and
    /// the solver report rides the envelope as `ik` (TASK-238).
    RigSetIkTarget {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long, allow_negative_numbers = true)]
        x: f32,
        #[arg(long, allow_negative_numbers = true)]
        y: f32,
        #[arg(long)]
        expected_revision: Option<String>,
        /// Include the full next rig state as `rig_state` in the
        /// response (TASK-260 snapshot opt-in; default delta-only).
        #[arg(long)]
        include_snapshot: bool,
    },
    /// Set one bone's raw influence on one vertex (renormalised) (TASK-238).
    RigSetVertexWeight {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        vertex: u32,
        #[arg(long)]
        bone: String,
        #[arg(long)]
        weight: f32,
        #[arg(long)]
        expected_revision: Option<String>,
        /// Include the full next rig state as `rig_state` in the
        /// response (TASK-260 snapshot opt-in; default delta-only).
        #[arg(long)]
        include_snapshot: bool,
    },
    /// Select the active skin by id (TASK-238).
    RigSetActiveSkin {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        skin: String,
        #[arg(long)]
        expected_revision: Option<String>,
        /// Include the full next rig state as `rig_state` in the
        /// response (TASK-260 snapshot opt-in; default delta-only).
        #[arg(long)]
        include_snapshot: bool,
    },
    /// Generate a walk cycle baked to a clip (loaded active) (TASK-238).
    RigGenerateWalkClip {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        clip_name: String,
        #[arg(long)]
        expected_revision: Option<String>,
        /// Include the full next rig state as `rig_state` in the
        /// response (TASK-260 snapshot opt-in; default delta-only).
        #[arg(long)]
        include_snapshot: bool,
    },
    /// Load a clip in the timeline; omit `--clip-name` to clear (TASK-238).
    RigSetActiveClip {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        clip_name: Option<String>,
        #[arg(long)]
        expected_revision: Option<String>,
        /// Include the full next rig state as `rig_state` in the
        /// response (TASK-260 snapshot opt-in; default delta-only).
        #[arg(long)]
        include_snapshot: bool,
    },
    /// Edit one rotation key's value in a clip (TASK-238).
    RigEditClipRotationKey {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        clip_name: String,
        #[arg(long)]
        bone: String,
        #[arg(long)]
        key_index: u32,
        #[arg(long, allow_negative_numbers = true)]
        rotation_rad: f32,
        #[arg(long)]
        expected_revision: Option<String>,
        /// Include the full next rig state as `rig_state` in the
        /// response (TASK-260 snapshot opt-in; default delta-only).
        #[arg(long)]
        include_snapshot: bool,
    },
    /// Add an instance of a registered definition (TASK-238).
    RigAddInstance {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        definition_id: String,
        #[arg(long)]
        instance_id: String,
        #[arg(long)]
        expected_revision: Option<String>,
        /// Include the full next rig state as `rig_state` in the
        /// response (TASK-260 snapshot opt-in; default delta-only).
        #[arg(long)]
        include_snapshot: bool,
    },
    /// Select an instance (TASK-238).
    RigSelectInstance {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        instance_id: String,
        #[arg(long)]
        expected_revision: Option<String>,
        /// Include the full next rig state as `rig_state` in the
        /// response (TASK-260 snapshot opt-in; default delta-only).
        #[arg(long)]
        include_snapshot: bool,
    },
    /// Set a bone rotation on any instance, selected or not (TASK-238).
    RigSetInstanceBoneRotation {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        instance_id: String,
        #[arg(long)]
        bone: String,
        #[arg(long, allow_negative_numbers = true)]
        rotation_rad: f32,
        #[arg(long, default_value_t = 0.0)]
        snap_rad: f32,
        #[arg(long)]
        expected_revision: Option<String>,
        /// Include the full next rig state as `rig_state` in the
        /// response (TASK-260 snapshot opt-in; default delta-only).
        #[arg(long)]
        include_snapshot: bool,
    },
    /// Install a kit package located inside the project directory
    /// (TASK-182). `--from` may be the kit directory (holding
    /// `kit.json`) or the manifest file itself. Incompatible kits
    /// are rejected with `incompatible_kit` and install nothing.
    KitInstall {
        /// Project directory holding the scene layout.
        #[arg(long)]
        project_dir: PathBuf,
        /// Kit directory or `kit.json` file inside the project.
        #[arg(long)]
        from: PathBuf,
    },
    /// List kits installed in the project (TASK-182).
    KitList {
        /// Project directory holding the scene layout.
        #[arg(long)]
        project_dir: PathBuf,
    },
    /// Uninstall a kit by id (TASK-182). Scenes created with the kit
    /// are ordinary documents and remain untouched.
    KitUninstall {
        /// Project directory holding the scene layout.
        #[arg(long)]
        project_dir: PathBuf,
        /// Installed kit id, e.g. `kit.platformer`.
        #[arg(long)]
        id: String,
    },
    /// Install a procedural generator package located inside the
    /// project directory (TASK-215). `--from` is the package
    /// directory holding `generator.json` (and the `.js` entry
    /// for sandbox generators). Declared permissions must be
    /// granted with `--grant-network` / `--grant-write-assets`
    /// or the install is denied.
    GeneratorInstall {
        /// Project directory holding the scene layout.
        #[arg(long)]
        project_dir: PathBuf,
        /// Generator package directory inside the project.
        #[arg(long)]
        from: PathBuf,
        /// Grant the declared network permission.
        #[arg(long)]
        grant_network: bool,
        /// Grant the declared write-assets permission.
        #[arg(long)]
        grant_write_assets: bool,
    },
    /// List procedural generators installed in the project,
    /// with budgets and declared permissions (TASK-215).
    GeneratorList {
        /// Project directory holding the scene layout.
        #[arg(long)]
        project_dir: PathBuf,
    },
    /// Describe one installed generator, including its
    /// serializable parameter schema (TASK-215 discovery).
    GeneratorDescribe {
        /// Project directory holding the scene layout.
        #[arg(long)]
        project_dir: PathBuf,
        /// Installed generator id, e.g. `gen.platformer.fragment`.
        #[arg(long)]
        id: String,
    },
    /// Uninstall a generator by id (TASK-215). Published
    /// candidates are plain C02 bytes and remain intact; the
    /// generator stops being executable/discoverable.
    GeneratorUninstall {
        /// Project directory holding the scene layout.
        #[arg(long)]
        project_dir: PathBuf,
        /// Installed generator id.
        #[arg(long)]
        id: String,
    },
    /// Build the derived GDD reference index for the project
    /// (TASK-232, C26): parses `docs/gdd.md` from the store,
    /// resolves every typed reference against installed kits,
    /// generators and scenes, and prints entries + diagnostics
    /// (dangling refs carry section and line). The index is
    /// derived on each run; nothing is persisted as authority.
    DesignIndex {
        /// Project directory holding the scene layout.
        #[arg(long)]
        project_dir: PathBuf,
    },
    /// Query one built-in design lens (TASK-232, C26) over the
    /// project's GDD index and installed kits/generators, with
    /// cursor pagination (`--cursor` = last target of the
    /// previous page). Rig/Lab/world sources are NOT_RUN in the
    /// CLI context and are declared in `notes`.
    DesignLens {
        /// Project directory holding the scene layout.
        #[arg(long)]
        project_dir: PathBuf,
        /// Lens id: design, rig, motion, assets or biome.
        #[arg(long)]
        id: String,
        /// Opaque cursor (last target delivered previously).
        #[arg(long)]
        cursor: Option<String>,
        /// Page size, 1..=100.
        #[arg(long, default_value_t = 20)]
        page_size: usize,
    },
    /// List Asset Factory providers with capabilities, budgets
    /// and credential references (never secrets) (TASK-228, C22).
    AssetProviderList {
        /// Project directory holding the scene layout.
        #[arg(long)]
        project_dir: PathBuf,
    },
    /// List Asset Factory candidates with provenance and review
    /// state (TASK-228, C22).
    AssetCandidateList {
        /// Project directory holding the scene layout.
        #[arg(long)]
        project_dir: PathBuf,
    },
    /// Generate one asset candidate via a provider. NEVER
    /// publishes: the candidate stays pending until
    /// `asset-approve` (TASK-228, C22). The real HTTP provider
    /// (`http.image`) registers only when `ASSET_FACTORY_HTTP_URL`
    /// is configured; credentials resolve from the environment,
    /// never from arguments or the project.
    AssetGenerate {
        /// Project directory holding the scene layout.
        #[arg(long)]
        project_dir: PathBuf,
        /// Provider id, e.g. `fake.image`, `procedural.audio`, `http.image`.
        #[arg(long)]
        provider: String,
        /// Asset kind: `image`, `audio` or `animation`.
        #[arg(long)]
        kind: String,
        /// Intended derivative id published to on approval.
        #[arg(long)]
        derivative: String,
        /// Mandatory seed (determinism anchor).
        #[arg(long)]
        seed: u64,
        /// Optional prompt recorded in provenance.
        #[arg(long)]
        prompt: Option<String>,
        /// Art profile name to apply (`pixel-art`, `retro-sfx`, `sprite-loop`, …).
        #[arg(long)]
        profile: Option<String>,
        /// Caller parameters as a JSON object (overlays the profile).
        #[arg(long)]
        parameters: Option<String>,
        /// Requesting author principal wire string (default `user`).
        #[arg(long)]
        author: Option<String>,
    },
    /// Approve a pending candidate and publish it atomically via
    /// C02 (TASK-228, C22). Generation alone never publishes.
    AssetApprove {
        /// Project directory holding the scene layout.
        #[arg(long)]
        project_dir: PathBuf,
        /// Candidate id to approve.
        #[arg(long)]
        candidate_id: String,
        /// Reviewer principal wire string (default `user`).
        #[arg(long)]
        reviewer: Option<String>,
        /// Expected C02 registry revision (optimistic gate).
        #[arg(long)]
        expected_revision: Option<u64>,
    },
    /// Reject a pending candidate with a recorded reason
    /// (terminal; never publishes) (TASK-228, C22).
    AssetReject {
        /// Project directory holding the scene layout.
        #[arg(long)]
        project_dir: PathBuf,
        /// Candidate id to reject.
        #[arg(long)]
        candidate_id: String,
        /// Recorded rejection reason (non-empty).
        #[arg(long)]
        reason: String,
        /// Reviewer principal wire string (default `user`).
        #[arg(long)]
        reviewer: Option<String>,
    },
    /// Batch-import a directory of existing asset files as
    /// pending candidates with content-hash dedup (TASK-228, C22).
    /// Reports processed/created/duplicates/errors; approval is a
    /// separate per-candidate step.
    AssetImportBatch {
        /// Project directory holding the scene layout.
        #[arg(long)]
        project_dir: PathBuf,
        /// Directory holding the source files (non-recursive).
        #[arg(long)]
        input_dir: PathBuf,
        /// Art profile applied to every imported candidate.
        #[arg(long)]
        profile: Option<String>,
        /// Importing author principal wire string (default `user`).
        #[arg(long)]
        author: Option<String>,
    },
    /// Batch-pack a directory of PNGs into atlas sheets (TASK-220,
    /// C14): writes `plan.json` + `atlas_<index>.png` files to the
    /// output directory and reports the outcome envelope. All image
    /// files are read from the input directory only.
    AtlasPack {
        /// Directory holding the source `.png` files (non-recursive).
        #[arg(long)]
        input_dir: PathBuf,
        /// Output directory for `plan.json` and sheet PNGs.
        #[arg(long)]
        output_dir: PathBuf,
        /// Packing algorithm: `maxrects` (default) or `grid`.
        #[arg(long)]
        algorithm: Option<String>,
        /// Rotation policy: `only_if_needed` (default), `try_both`
        /// or `never`.
        #[arg(long)]
        rotation: Option<String>,
        /// Bin capacity width in px (default 2048).
        #[arg(long)]
        max_width: Option<u32>,
        /// Bin capacity height in px (default 2048).
        #[arg(long)]
        max_height: Option<u32>,
        /// Padding ring around every frame in px (default 2).
        #[arg(long)]
        padding: Option<u32>,
        /// Edge-replication extrusion width in px (default 0,
        /// must be <= padding).
        #[arg(long)]
        extrude: Option<u32>,
        /// Round sheet sizes up to a power of two.
        #[arg(long)]
        power_of_two: bool,
        /// Disable alpha trimming (pack full frames).
        #[arg(long)]
        no_trim: bool,
    },
    /// Batch-pack an associated texture set (TASK-221, C15): one
    /// directory of PNGs per map, packed once (shared distribution)
    /// and composed per map under `<output-dir>/<map>/`.
    AtlasPackSet {
        /// Root holding one subdirectory per map slug
        /// (`color/`, `normal/`, `emissive/`, `custom_<name>/`).
        /// Ignored when `--map` entries are given.
        #[arg(long)]
        set_dir: Option<PathBuf>,
        /// Map directory override, repeatable: `color=<path>`.
        #[arg(long = "map")]
        maps: Vec<String>,
        /// Output directory for `plan.json` and per-map sheets.
        #[arg(long)]
        output_dir: PathBuf,
        /// Texture set name (default: set-dir name or `texture-set`).
        #[arg(long)]
        name: Option<String>,
        /// Packing algorithm: `maxrects` (default), `grid` or
        /// `bitmap` (mask-aware occupancy).
        #[arg(long)]
        algorithm: Option<String>,
        /// Rotation policy: `only_if_needed` (default), `try_both`
        /// or `never`.
        #[arg(long)]
        rotation: Option<String>,
        /// Bin capacity width in px (default 2048).
        #[arg(long)]
        max_width: Option<u32>,
        /// Bin capacity height in px (default 2048).
        #[arg(long)]
        max_height: Option<u32>,
        /// Padding ring around every frame in px (default 2).
        #[arg(long)]
        padding: Option<u32>,
        /// Edge-replication extrusion width in px (rect modes;
        /// must be 0 for `bitmap`).
        #[arg(long)]
        extrude: Option<u32>,
        /// Round sheet sizes up to a power of two.
        #[arg(long)]
        power_of_two: bool,
        /// Disable alpha trimming (trim authority = color map).
        #[arg(long)]
        no_trim: bool,
        /// Resolution variant, repeatable: `name:scale`
        /// (e.g. `1x:1`, `0.5x:0.5`).
        #[arg(long = "variant")]
        variants: Vec<String>,
        /// Memory cap: max untrimmed px per expanded frame.
        #[arg(long)]
        max_px_per_sheet: Option<u64>,
        /// Memory cap: max estimated decoded bytes of the set.
        #[arg(long)]
        max_bytes_per_set: Option<u64>,
    },
    /// Split one PNG into cell PNGs (TASK-221, C15): grid cells or
    /// fixed tiles, row-major stable ids.
    AtlasSplit {
        /// Source PNG to split.
        #[arg(long)]
        input_file: PathBuf,
        /// Output directory for `<base>_<row>_<col>.png` cells.
        #[arg(long)]
        output_dir: PathBuf,
        /// Grid columns (with `--rows`).
        #[arg(long)]
        cols: Option<u32>,
        /// Grid rows (with `--cols`).
        #[arg(long)]
        rows: Option<u32>,
        /// Tile width in px (with `--tile-height`).
        #[arg(long)]
        tile_width: Option<u32>,
        /// Tile height in px (with `--tile-width`).
        #[arg(long)]
        tile_height: Option<u32>,
        /// Cell id base (default: input file stem).
        #[arg(long)]
        base: Option<String>,
    },
    /// Generate aligned normal/emissive maps from a colour
    /// directory and pack the texture set (TASK-224, C18): heights
    /// are derived from colour pixels, normals converted, and the
    /// SAME shared C15 distribution packs color/normal/emissive.
    IlluminatorPackSet {
        /// Directory holding the colour `.png` files.
        #[arg(long)]
        color_dir: PathBuf,
        /// Directory holding matching emissive `.png` files
        /// (default: generate black emissive maps).
        #[arg(long)]
        emissive_dir: Option<PathBuf>,
        /// Output directory for `plan.json` and per-map sheets.
        #[arg(long)]
        output_dir: PathBuf,
        /// Texture set name (default: `illuminated-set`).
        #[arg(long)]
        name: Option<String>,
        /// Packing algorithm: `maxrects` (default) or `grid`.
        #[arg(long)]
        algorithm: Option<String>,
        /// Rotation policy: `only_if_needed` (default), `try_both`
        /// or `never`.
        #[arg(long)]
        rotation: Option<String>,
        /// Bin capacity width in px (default 2048).
        #[arg(long)]
        max_width: Option<u32>,
        /// Bin capacity height in px (default 2048).
        #[arg(long)]
        max_height: Option<u32>,
        /// Padding ring around every frame in px (default 2).
        #[arg(long)]
        padding: Option<u32>,
        /// Edge-replication extrusion width in px (default 0).
        #[arg(long)]
        extrude: Option<u32>,
        /// Round sheet sizes up to a power of two.
        #[arg(long)]
        power_of_two: bool,
        /// Disable alpha trimming (trim authority = color map).
        #[arg(long)]
        no_trim: bool,
        /// Normal-map gradient strength (default 2).
        #[arg(long)]
        normal_strength: Option<f32>,
        /// Gradient operator: `sobel` (default) or `central`.
        #[arg(long)]
        gradient: Option<String>,
        /// Normal convention: `opengl` (default) or `directx`.
        #[arg(long)]
        convention: Option<String>,
        /// Height seeding: `luminance`, `alpha` or
        /// `luminance_times_alpha` (default).
        #[arg(long)]
        height_source: Option<String>,
        /// Tile mode: wrap-aware gradients along the seams.
        #[arg(long)]
        tile: bool,
        /// Resolution variant, repeatable: `name:scale`.
        #[arg(long = "variant")]
        variants: Vec<String>,
        /// Memory cap: max untrimmed px per expanded frame.
        #[arg(long)]
        max_px_per_sheet: Option<u64>,
        /// Memory cap: max estimated decoded bytes of the set.
        #[arg(long)]
        max_bytes_per_set: Option<u64>,
    },
    /// Export a sprite sidecar JSON to a sheet PNG + sidecar pair
    /// (TASK-222, C16): the PNG is the flattened sheet, the sidecar
    /// carries every layer/metadata unchanged.
    SpriteExport {
        /// Source sidecar JSON (the sprite document).
        #[arg(long)]
        from: PathBuf,
        /// Output sheet PNG path.
        #[arg(long)]
        png_out: PathBuf,
        /// Output sidecar path (default: `<png stem>.sprite.json`
        /// beside the PNG).
        #[arg(long)]
        sidecar_out: Option<PathBuf>,
    },
    /// Import a sprite (TASK-222, C16): with `--sidecar`, imports
    /// the lossless PNG+sidecar pair (cross-checked pixel-exactly);
    /// without it, imports a bare sheet PNG via `--cols`/`--rows`
    /// with declared defaults. Writes the document sidecar JSON to
    /// `--out`.
    SpriteImport {
        /// Source sheet PNG.
        #[arg(long)]
        png: PathBuf,
        /// Source sidecar JSON (pair import when given).
        #[arg(long)]
        sidecar: Option<PathBuf>,
        /// Grid columns (sheet-only import; with `--rows`).
        #[arg(long)]
        cols: Option<u32>,
        /// Grid rows (sheet-only import; with `--cols`).
        #[arg(long)]
        rows: Option<u32>,
        /// Default fps for sheet-only import (default 12).
        #[arg(long)]
        fps: Option<u32>,
        /// Output sidecar JSON path.
        #[arg(long)]
        out: PathBuf,
    },
    /// Apply one atomic batch transform to a sprite sidecar in
    /// place (TASK-222, C16): `flip-h`, `flip-v`, `rotate-cw90`,
    /// `rotate-ccw90` or `rotate-180` over `--all` frames, an
    /// inclusive `--frames 0-2` / comma list, or a `--tag` range
    /// (exactly one selector required).
    SpriteBatch {
        /// Sprite sidecar JSON (read, transformed, rewritten).
        #[arg(long)]
        sprite: PathBuf,
        /// Transform slug.
        #[arg(long)]
        op: String,
        /// Frame selector: inclusive range `a-b` or list `a,b,c`.
        #[arg(long)]
        frames: Option<String>,
        /// Tag name selector (the tag's inclusive frame range).
        #[arg(long)]
        tag: Option<String>,
        /// Apply to every frame.
        #[arg(long)]
        all: bool,
    },
}

impl Command {
    fn name(&self) -> &'static str {
        match self {
            Command::Create { .. } => "create",
            Command::Save { .. } => "save",
            Command::Open { .. } => "open",
            Command::Get { .. } => "get",
            Command::List { .. } => "list",
            Command::Capabilities => "capabilities",
            Command::EntityCreate { .. } => "entity-create",
            Command::EntityRename { .. } => "entity-rename",
            Command::EntityDelete { .. } => "entity-delete",
            Command::EntityGet { .. } => "entity-get",
            Command::EntityList { .. } => "entity-list",
            Command::EntityReparent { .. } => "entity-reparent",
            Command::SceneRename { .. } => "scene-rename",
            Command::ComponentAdd { .. } => "component-add",
            Command::ComponentRemove { .. } => "component-remove",
            Command::ComponentSetField { .. } => "component-set-field",
            Command::ComponentSetFieldMultiple { .. } => "component-set-field-multiple",
            Command::SchemasList { .. } => "schemas-list",
            Command::InstancePlace { .. } => "instance-place",
            Command::InstanceRemove { .. } => "instance-remove",
            Command::AssetImport { .. } => "asset-import",
            Command::AssetCreate { .. } => "asset-create",
            Command::AssetList { .. } => "asset-list",
            Command::AssetOpen { .. } => "asset-open",
            Command::AssetAddEntity { .. } => "asset-add-entity",
            Command::AssetPaintTile { .. } => "asset-paint-tile",
            Command::AssetEraseTile { .. } => "asset-erase-tile",
            Command::LogicCreate { .. } => "logic-create",
            Command::LogicOpen { .. } => "logic-open",
            Command::LogicList { .. } => "logic-list",
            Command::LogicNodeTypes { .. } => "logic-node-types",
            Command::LogicValidate { .. } => "logic-validate",
            Command::LogicAddNode { .. } => "logic-add-node",
            Command::LogicRemoveNode { .. } => "logic-remove-node",
            Command::LogicSetNodeField { .. } => "logic-set-node-field",
            Command::LogicConnect { .. } => "logic-connect",
            Command::LogicDisconnect { .. } => "logic-disconnect",
            Command::LogicApply { .. } => "logic-apply",
            Command::LogicBind { .. } => "logic-bind",
            Command::LogicUnbind { .. } => "logic-unbind",
            Command::AnimClipUpsert { .. } => "anim-clip-upsert",
            Command::AnimClipRemove { .. } => "anim-clip-remove",
            Command::AnimClipRename { .. } => "anim-clip-rename",
            Command::AnimClipList { .. } => "anim-clip-list",
            Command::AnimMarkerAdd { .. } => "anim-marker-add",
            Command::AnimMarkerRemove { .. } => "anim-marker-remove",
            Command::AnimAssign { .. } => "anim-assign",
            Command::RigGet { .. } => "rig-get",
            Command::SelectionResolve { .. } => "selection-resolve",
            Command::SelectionAnnotate { .. } => "selection-annotate",
            Command::ChangeSetPreview { .. } => "change-set-preview",
            Command::ChangeSetApply { .. } => "change-set-apply",
            Command::ChangeSetReject { .. } => "change-set-reject",
            Command::DiscoveryQuery { .. } => "discovery-query",
            Command::DiscoveryPlan { .. } => "discovery-plan",
            Command::GalleryList { .. } => "gallery-list",
            Command::GalleryDescribe { .. } => "gallery-describe",
            Command::GalleryPreview { .. } => "gallery-preview",
            Command::GalleryInstantiate { .. } => "gallery-instantiate",
            Command::GalleryRemix { .. } => "gallery-remix",
            Command::PlaygroundRun { .. } => "playground-run",
            Command::PlaygroundSnapshot { .. } => "playground-snapshot",
            Command::RigCreate { .. } => "rig-create",
            Command::RigSetBoneRotation { .. } => "rig-set-bone-rotation",
            Command::RigSetBoneTranslation { .. } => "rig-set-bone-translation",
            Command::RigSetIkTarget { .. } => "rig-set-ik-target",
            Command::RigSetVertexWeight { .. } => "rig-set-vertex-weight",
            Command::RigSetActiveSkin { .. } => "rig-set-active-skin",
            Command::RigGenerateWalkClip { .. } => "rig-generate-walk-clip",
            Command::RigSetActiveClip { .. } => "rig-set-active-clip",
            Command::RigEditClipRotationKey { .. } => "rig-edit-clip-rotation-key",
            Command::RigAddInstance { .. } => "rig-add-instance",
            Command::RigSelectInstance { .. } => "rig-select-instance",
            Command::RigSetInstanceBoneRotation { .. } => "rig-set-instance-bone-rotation",
            Command::KitInstall { .. } => "kit-install",
            Command::KitList { .. } => "kit-list",
            Command::KitUninstall { .. } => "kit-uninstall",
            Command::GeneratorInstall { .. } => "generator-install",
            Command::GeneratorList { .. } => "generator-list",
            Command::GeneratorDescribe { .. } => "generator-describe",
            Command::GeneratorUninstall { .. } => "generator-uninstall",
            Command::DesignIndex { .. } => "design-index",
            Command::DesignLens { .. } => "design-lens",
            Command::AssetProviderList { .. } => "asset-provider-list",
            Command::AssetCandidateList { .. } => "asset-candidate-list",
            Command::AssetGenerate { .. } => "asset-generate",
            Command::AssetApprove { .. } => "asset-approve",
            Command::AssetReject { .. } => "asset-reject",
            Command::AssetImportBatch { .. } => "asset-import-batch",
            Command::AtlasPack { .. } => "atlas-pack",
            Command::AtlasPackSet { .. } => "atlas-pack-set",
            Command::AtlasSplit { .. } => "atlas-split",
            Command::IlluminatorPackSet { .. } => "illuminator-pack-set",
            Command::SpriteExport { .. } => "sprite-export",
            Command::SpriteImport { .. } => "sprite-import",
            Command::SpriteBatch { .. } => "sprite-batch",
        }
    }
}

/// Errors reported to the caller as structured JSON with a stable code.
/// Scene errors are the shared service's [`SemanticError`]; only the
/// CLI-only kit codes (`incompatible_kit`, `permission_denied`) are
/// defined here, keeping their exit-5 mapping.
enum CliError {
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
    /// Playground flow stopped at a failed step (TASK-256):
    /// carries the full report so the caller sees exactly
    /// which steps committed before the typed failure.
    PlaygroundIncomplete(PlaygroundReport),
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
                crate::design_lens::ComposeError::Conflicts(conflicts) => {
                    CliError::Semantic(SemanticError::InvalidInput(format!(
                        "kit composition conflict: {conflicts:?}"
                    )))
                }
                crate::design_lens::ComposeError::Kit(error) => CliError::from(error),
            },
        }
    }
}

impl From<DesignLensError> for CliError {
    fn from(error: DesignLensError) -> Self {
        match error {
            DesignLensError::GddNotFound(path) => {
                CliError::Semantic(SemanticError::NotFound(path))
            }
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
            CliError::Selection(error) => error.error_object(),
            CliError::Proposal(error) => error.error_object(),
            CliError::Playground(error) => error.error_object(),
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
                    error["failed_step"] = serde_json::to_value(failure)
                        .expect("step failure serializes");
                }
                error
            }
        };
        json!({ "ok": false, "command": command, "error": error })
    }
}

/// Adapter for the service error constructor used by kit arms.
fn invalid_input(message: String) -> CliError {
    CliError::Semantic(SemanticError::InvalidInput(message))
}

/// Open the shared authoring service over a project directory.
/// Success envelope for a rig mutation (TASK-238): shared scene
/// summary fields (scene `revision` included) plus the rig result —
/// `rig_revision` (after), the service `delta`, and `ik` on IK ops
/// in the bridge's own field shape (`wasm_rig_studio::ok_response`
/// subset: status/error/achieved/target). TASK-260: the reply is
/// delta + confirmation by default; `--include-snapshot` opts in
/// to the full next state under `rig_state`.
fn rig_envelope(
    info: &SceneInfo,
    command: &str,
    outcome: &RigOutcome,
    include_snapshot: bool,
) -> Value {
    let mut extra = json!({
        "rig_revision": outcome.delta.after_revision,
        "delta": outcome.delta.to_json(),
    });
    if RigResponseMode::from_include_snapshot(include_snapshot).includes_snapshot() {
        extra["rig_state"] = serde_json::to_value(&outcome.state).expect("rig state serializes");
    }
    if let Some(report) = &outcome.ik_report {
        extra["ik"] = json!({
            "status": format!("{:?}", report.status),
            "error": report.error,
            "achieved_x": report.achieved.x,
            "achieved_y": report.achieved.y,
            "target_x": report.target.x,
            "target_y": report.target.y,
        });
    }
    scene_envelope(info, command, extra)
}

/// Resolve the gallery root for one command (TASK-255):
/// the explicit `--gallery-root` or the project dir itself,
/// canonicalized and required to live inside the project —
/// the same source-authorization rule `kit-install` applies
/// (TASK-182). The SDK surface takes the root as a caller-
/// authorized path; the CLI enforces containment here.
fn gallery_root(
    project_dir: &PathBuf,
    gallery_root: &Option<PathBuf>,
) -> Result<PathBuf, CliError> {
    let root = gallery_root.clone().unwrap_or_else(|| project_dir.clone());
    Ok(ensure_source_within_project(project_dir, &root)?)
}

fn optional_json_arg(raw: &Option<String>, label: &str) -> Result<Option<Value>, CliError> {
    match raw {
        Some(raw) => Ok(Some(parse_json_arg(raw, label)?)),
        None => Ok(None),
    }
}

fn authoring_service(project_dir: &PathBuf) -> Result<SceneService, CliError> {
    Ok(SceneService::open_project(project_dir)?)
}

/// Parse a JSON argument value; malformed JSON is `invalid_input`.
fn parse_json_arg(raw: &str, label: &str) -> Result<Value, CliError> {
    serde_json::from_str(raw)
        .map_err(|e| invalid_input(format!("--{label} is not valid JSON: {e}")))
}

/// Parse an optional JSON array of component instances (TASK-192).
fn parse_components(raw: Option<String>) -> Result<Vec<ComponentInstance>, CliError> {
    match raw {
        None => Ok(Vec::new()),
        Some(text) => serde_json::from_str(&text)
            .map_err(|e| invalid_input(format!("--components is not a JSON component array: {e}"))),
    }
}

/// Success envelope for a scene mutation: shared summary fields plus
/// operation-specific extras, with `ok`/`command` keys.
fn scene_envelope(info: &SceneInfo, command: &str, extra: Value) -> Value {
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
fn graph_envelope(info: &LogicGraphInfo, command: &str, extra: Value) -> Value {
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

enum Outcome {
    Json(Value),
    Raw(String),
}

/// Open a native session rooted at `project_dir` with the built-in
/// extension registry, for kit install/list/uninstall (TASK-182).
/// Kit dependencies may resolve against built-in extensions, so this
/// uses `EditorSession::with_builtins`. Scene operations go through
/// the shared [`SceneService`] instead (TASK-191).
/// C26 CLI context (TASK-232): universe and derived GDD index
/// rebuilt from the project store on every invocation —
/// installed kits/generators, scene file stems under `scenes/`,
/// and the GDD text at `docs/gdd.md`. Nothing is persisted.
fn design_cli_context(
    session: &EditorSession,
) -> Result<
    (
        RefUniverse,
        Vec<crate::extension::kit::KitManifest>,
        Vec<String>,
        GddIndex,
    ),
    CliError,
> {
    let store = session.store();
    let kits = read_installed_kits(store)?;
    let generator_ids: Vec<String> = read_installed_generators(store)?
        .into_iter()
        .map(|record| record.manifest.id)
        .collect();
    let scene_ids: Vec<String> = store
        .list("scenes/")
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| {
                    let file = entry.path.rsplit('/').next()?;
                    let stem = file
                        .strip_suffix(".scene.json")
                        .unwrap_or_else(|| file.rsplit_once('.').map_or(file, |(head, _)| head));
                    (!stem.is_empty()).then(|| stem.to_string())
                })
                .collect()
        })
        .map_err(DesignLensError::from)?;
    let universe = RefUniverse::new()
        .with_kits(&kits)
        .with_generators(&generator_ids)
        .with_scenes(&scene_ids);
    let index = rebuild_index_from_store(store, &universe)?;
    Ok((universe, kits, generator_ids, index))
}

fn kit_session(project_dir: &PathBuf) -> Result<EditorSession, CliError> {
    let store = Arc::new(
        FilesystemProjectStore::new(project_dir)
            .map_err(|e| CliError::Semantic(SemanticError::from_store(e)))?,
    );
    Ok(EditorSession::with_builtins(store, Arc::new(SystemClock)))
}

/// Wall-clock milliseconds for Asset Factory provenance stamps.
fn asset_factory_now() -> Timestamp {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    Timestamp(ms)
}

/// Parse an author/reviewer principal wire string (default `user`).
fn asset_principal(raw: &Option<String>) -> Result<Principal, CliError> {
    let wire = raw.as_deref().unwrap_or("user");
    Principal::parse(wire).map_err(|e| invalid_input(format!("invalid principal {wire:?}: {e}")))
}

/// Load the Asset Factory + C02 recipe registry from the project
/// store (TASK-228). Providers are host wiring (`cli_factory()`);
/// candidates/ledger/profiles/recipes hydrate from the store.
fn load_asset_factory(session: &EditorSession) -> Result<(AssetFactory, RecipeRegistry), CliError> {
    let mut factory = cli_factory();
    factory.load_from_store(session.store())?;
    let recipes = load_recipe_registry(session.store())?;
    Ok((factory, recipes))
}

/// Persist factory + C02 registry after a mutating Asset Factory
/// command (TASK-228).
fn save_asset_factory(
    session: &EditorSession,
    factory: &AssetFactory,
    recipes: &RecipeRegistry,
) -> Result<(), CliError> {
    factory.save_to_store(session.store())?;
    save_recipe_registry(session.store(), recipes)?;
    Ok(())
}

/// Asset Factory command arms (TASK-228), extracted from `run`
/// for stack hygiene (see the intercept in `run`).
fn run_asset_factory_command(command: Command) -> Result<Outcome, CliError> {
    match command {
        Command::AssetProviderList { project_dir } => {
            let session = kit_session(&project_dir)?;
            let (factory, _recipes) = load_asset_factory(&session)?;
            let providers = factory.list_providers();
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "asset-provider-list",
                "count": providers.len(),
                "providers": serde_json::to_value(&providers).expect("summaries serialize"),
                "profiles": serde_json::to_value(factory.list_profiles()).expect("profiles serialize"),
                "offline_policy": factory.offline_policy(),
            })))
        }
        Command::AssetCandidateList { project_dir } => {
            let session = kit_session(&project_dir)?;
            let (factory, recipes) = load_asset_factory(&session)?;
            let candidates = factory.candidate_summaries();
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "asset-candidate-list",
                "count": candidates.len(),
                "candidates": candidates,
                "ledger": serde_json::to_value(factory.ledger()).expect("ledger serializes"),
                "recipes_revision": recipes.revision(),
            })))
        }
        Command::AssetGenerate {
            project_dir,
            provider,
            kind,
            derivative,
            seed,
            prompt,
            profile,
            parameters,
            author,
        } => {
            let session = kit_session(&project_dir)?;
            let (mut factory, recipes) = load_asset_factory(&session)?;
            let kind = AssetKind::parse(&kind).ok_or_else(|| {
                invalid_input(format!(
                    "--kind must be image, audio or animation, got {kind:?}"
                ))
            })?;
            let parameters = match &parameters {
                Some(raw) => parse_json_arg(raw, "parameters")?,
                None => json!({}),
            };
            let candidate = factory.generate(GenerateRequest {
                provider_id: provider,
                kind,
                derivative_id: derivative,
                prompt,
                seed: Some(seed),
                parameters,
                profile,
                author: asset_principal(&author)?,
                created_at: asset_factory_now(),
            })?;
            // Generation is candidate-only: persist the pending
            // candidate; publication requires asset-approve.
            save_asset_factory(&session, &factory, &recipes)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "asset-generate",
                "candidate": candidate.summary(),
                "published": false,
            })))
        }
        Command::AssetApprove {
            project_dir,
            candidate_id,
            reviewer,
            expected_revision,
        } => {
            let session = kit_session(&project_dir)?;
            let (mut factory, mut recipes) = load_asset_factory(&session)?;
            let outcome = factory.approve(
                &candidate_id,
                &mut recipes,
                asset_principal(&reviewer)?,
                asset_factory_now(),
                expected_revision,
            )?;
            save_asset_factory(&session, &factory, &recipes)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "asset-approve",
                "candidate_id": outcome.candidate_id,
                "derivative_id": outcome.derivative_id.as_str(),
                "fingerprint": outcome.fingerprint,
                "revision": outcome.publish.revision,
                "already_fresh": outcome.publish.already_fresh,
            })))
        }
        Command::AssetReject {
            project_dir,
            candidate_id,
            reason,
            reviewer,
        } => {
            let session = kit_session(&project_dir)?;
            let (mut factory, recipes) = load_asset_factory(&session)?;
            let rejected = factory.reject(
                &candidate_id,
                asset_principal(&reviewer)?,
                asset_factory_now(),
                &reason,
            )?;
            save_asset_factory(&session, &factory, &recipes)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "asset-reject",
                "candidate": rejected.summary(),
            })))
        }
        Command::AssetImportBatch {
            project_dir,
            input_dir,
            profile,
            author,
        } => {
            let session = kit_session(&project_dir)?;
            let (mut factory, recipes) = load_asset_factory(&session)?;
            let mut paths: Vec<PathBuf> = Vec::new();
            let read_dir = std::fs::read_dir(&input_dir).map_err(|e| {
                invalid_input(format!(
                    "cannot read --input-dir {}: {e}",
                    input_dir.display()
                ))
            })?;
            for entry in read_dir {
                let entry = entry.map_err(|e| {
                    invalid_input(format!("cannot read input directory entry: {e}"))
                })?;
                if entry.path().is_file() {
                    paths.push(entry.path());
                }
            }
            paths.sort();
            let mut entries = Vec::with_capacity(paths.len());
            for path in &paths {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| path.display().to_string());
                // A read failure is a CLI-layer IO error (canonical
                // `invalid_input`, exit 5, same as the `read_dir`
                // failure above): an unreadable file must never
                // masquerade as a valid empty file in the importer's
                // per-entry report. A genuinely empty file still
                // reads as zero bytes and keeps that contract.
                let bytes = std::fs::read(path).map_err(|e| {
                    invalid_input(format!("cannot read input file {}: {e}", path.display()))
                })?;
                entries.push(ImportEntry { name, bytes });
            }
            let report = factory.import_batch(
                entries,
                profile.as_deref(),
                asset_principal(&author)?,
                asset_factory_now(),
            )?;
            save_asset_factory(&session, &factory, &recipes)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "asset-import-batch",
                "report": serde_json::to_value(&report).expect("report serializes"),
            })))
        }
        _ => Err(invalid_input(
            "run_asset_factory_command called with a non-asset command".to_string(),
        )),
    }
}

/// Scene-document commands: create/save/open/get/list plus the capability inventory.
///
/// Group handler for the TASK-279 dispatch table in `run`: owns
/// exactly these variants; arm bodies are unchanged from the
/// former single `run` match (observable output is identical).
fn run_scene_command(command: Command) -> Result<Outcome, CliError> {
    match command {
        Command::Create {
            project_dir,
            path,
            scene_id,
            name,
        } => {
            let service = SceneService::open_project(&project_dir)?;
            let info = service.create(&path, &scene_id, name)?;
            let mut out = info.to_json();
            out["ok"] = json!(true);
            out["command"] = json!("create");
            Ok(Outcome::Json(out))
        }
        Command::Save {
            project_dir,
            path,
            from,
            expected_revision,
        } => {
            let input = std::fs::read(&from).map_err(|e| {
                invalid_input(format!("cannot read --from {}: {e}", from.display()))
            })?;
            let doc = parse_scene_document(&input).map_err(|e| {
                invalid_input(format!(
                    "scene {} is not valid editor JSON: {e}",
                    from.display()
                ))
            })?;
            let service = SceneService::open_project(&project_dir)?;
            let info = service.save(&path, &doc, expected_revision.as_deref())?;
            let mut out = info.to_json();
            out["ok"] = json!(true);
            out["command"] = json!("save");
            Ok(Outcome::Json(out))
        }
        Command::Open { project_dir, path } => {
            let service = SceneService::open_project(&project_dir)?;
            let (info, doc) = service.open(&path)?;
            let mut out = info.to_json();
            out["ok"] = json!(true);
            out["command"] = json!("open");
            out["scene"] = serde_json::to_value(&doc).expect("a SceneDocument always serializes");
            Ok(Outcome::Json(out))
        }
        Command::Get { project_dir, path } => {
            let service = SceneService::open_project(&project_dir)?;
            let info = service.get(&path)?;
            let mut out = info.to_json();
            out["ok"] = json!(true);
            out["command"] = json!("get");
            Ok(Outcome::Json(out))
        }
        Command::List {
            project_dir,
            prefix,
        } => {
            let service = SceneService::open_project(&project_dir)?;
            let entries = service.list(&prefix)?;
            let listed: Vec<Value> = entries
                .iter()
                .map(|e| {
                    json!({
                        "path": e.path,
                        "size_bytes": e.size,
                        "modified_ms": e.modified_ms,
                    })
                })
                .collect();
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "list",
                "prefix": prefix,
                "count": listed.len(),
                "entries": listed,
            })))
        }
        Command::Capabilities => Ok(Outcome::Raw(editor_protocol::inventory_json())),
        other => unreachable!("run_scene_command received a command owned by another handler: {other:?}"),
    }
}

/// Entity commands and scene rename (TASK-192).
///
/// Group handler for the TASK-279 dispatch table in `run`: owns
/// exactly these variants; arm bodies are unchanged from the
/// former single `run` match (observable output is identical).
fn run_entity_command(command: Command) -> Result<Outcome, CliError> {
    match command {
        Command::EntityCreate {
            project_dir,
            path,
            id,
            name,
            components,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let components = parse_components(components)?;
            let (info, entity) = service.create_entity(
                &path,
                &id,
                &name,
                components,
                expected_revision.as_deref(),
            )?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "entity-create",
                json!({ "entity": serde_json::to_value(&entity).expect("entity serializes") }),
            )))
        }
        Command::EntityRename {
            project_dir,
            path,
            id,
            new_name,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let (info, entity) =
                service.rename_entity(&path, &id, &new_name, expected_revision.as_deref())?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "entity-rename",
                json!({ "entity": serde_json::to_value(&entity).expect("entity serializes") }),
            )))
        }
        Command::EntityDelete {
            project_dir,
            path,
            id,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let (info, entity) = service.delete_entity(&path, &id, expected_revision.as_deref())?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "entity-delete",
                json!({ "entity": serde_json::to_value(&entity).expect("entity serializes") }),
            )))
        }
        Command::EntityGet {
            project_dir,
            path,
            id,
        } => {
            let service = authoring_service(&project_dir)?;
            let entity = service.get_entity(&path, &id)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "entity-get",
                "path": path,
                "entity": serde_json::to_value(&entity).expect("entity serializes"),
            })))
        }
        Command::EntityList { project_dir, path } => {
            let service = authoring_service(&project_dir)?;
            let entities = service.list_entities(&path)?;
            let listed: Vec<Value> = entities
                .iter()
                .map(|e| serde_json::to_value(e).expect("summary serializes"))
                .collect();
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "entity-list",
                "path": path,
                "count": listed.len(),
                "entities": listed,
            })))
        }
        Command::EntityReparent {
            project_dir,
            path,
            id,
            new_parent,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let (info, entity) = service.reparent_entity(
                &path,
                &id,
                new_parent.as_deref(),
                expected_revision.as_deref(),
            )?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "entity-reparent",
                json!({ "entity": serde_json::to_value(&entity).expect("entity serializes") }),
            )))
        }
        Command::SceneRename {
            project_dir,
            path,
            name,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let info = service.rename_scene(&path, &name, expected_revision.as_deref())?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "scene-rename",
                json!({}),
            )))
        }
        other => unreachable!("run_entity_command received a command owned by another handler: {other:?}"),
    }
}

/// Component edits and the component-schema catalog (TASK-192).
///
/// Group handler for the TASK-279 dispatch table in `run`: owns
/// exactly these variants; arm bodies are unchanged from the
/// former single `run` match (observable output is identical).
fn run_component_command(command: Command) -> Result<Outcome, CliError> {
    match command {
        Command::ComponentAdd {
            project_dir,
            path,
            entity_id,
            type_id,
            values,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let values = match &values {
                Some(text) => parse_json_arg(text, "values")?,
                None => json!({}),
            };
            let (info, component) = service.add_component(
                &path,
                &entity_id,
                &editor_model::schema::ComponentTypeId::new(type_id.as_str()),
                values,
                expected_revision.as_deref(),
            )?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "component-add",
                json!({ "component": serde_json::to_value(&component).expect("component serializes") }),
            )))
        }
        Command::ComponentRemove {
            project_dir,
            path,
            entity_id,
            type_id,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let (info, removed) = service.remove_component(
                &path,
                &entity_id,
                &editor_model::schema::ComponentTypeId::new(type_id.as_str()),
                expected_revision.as_deref(),
            )?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "component-remove",
                json!({ "removed": removed }),
            )))
        }
        Command::ComponentSetField {
            project_dir,
            path,
            entity_id,
            type_id,
            field_path,
            value,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let value = parse_json_arg(&value, "value")?;
            let (info, old_value) = service.set_component_field(
                &path,
                &entity_id,
                &editor_model::schema::ComponentTypeId::new(type_id.as_str()),
                &field_path,
                value,
                expected_revision.as_deref(),
            )?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "component-set-field",
                json!({ "old_value": old_value }),
            )))
        }
        Command::ComponentSetFieldMultiple {
            project_dir,
            path,
            entity_ids,
            type_id,
            field_path,
            value,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let value = parse_json_arg(&value, "value")?;
            let (info, updated_count) = service.set_component_field_on_multiple(
                &path,
                &entity_ids,
                &editor_model::schema::ComponentTypeId::new(type_id.as_str()),
                &field_path,
                value,
                expected_revision.as_deref(),
            )?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "component-set-field-multiple",
                json!({ "updated_count": updated_count }),
            )))
        }
        Command::SchemasList { project_dir } => {
            let service = authoring_service(&project_dir)?;
            let schemas = service.list_component_schemas()?;
            let listed: Vec<Value> = schemas
                .iter()
                .map(|s| serde_json::to_value(s).expect("schema serializes"))
                .collect();
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "schemas-list",
                "count": listed.len(),
                "schemas": listed,
            })))
        }
        other => unreachable!("run_component_command received a command owned by another handler: {other:?}"),
    }
}

/// Instance placement and scene-asset file commands (TASK-192).
///
/// Group handler for the TASK-279 dispatch table in `run`: owns
/// exactly these variants; arm bodies are unchanged from the
/// former single `run` match (observable output is identical).
fn run_scene_asset_command(command: Command) -> Result<Outcome, CliError> {
    match command {
        Command::InstancePlace {
            project_dir,
            path,
            asset_ref,
            translation,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let translation = match &translation {
                Some(text) => Some(parse_json_arg(text, "translation")?),
                None => None,
            };
            let (info, instance) = service.place_instance(
                &path,
                &asset_ref,
                translation,
                expected_revision.as_deref(),
            )?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "instance-place",
                json!({ "instance": serde_json::to_value(&instance).expect("instance serializes") }),
            )))
        }
        Command::InstanceRemove {
            project_dir,
            path,
            instance_id,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let (info, instance) =
                service.remove_instance(&path, &instance_id, expected_revision.as_deref())?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "instance-remove",
                json!({ "instance": serde_json::to_value(&instance).expect("instance serializes") }),
            )))
        }
        Command::AssetImport {
            project_dir,
            from,
            name,
            mime_type,
        } => {
            let bytes = std::fs::read(&from).map_err(|e| {
                invalid_input(format!("cannot read --from {}: {e}", from.display()))
            })?;
            let service = authoring_service(&project_dir)?;
            let info = service.import_asset_file(&name, &mime_type, &bytes)?;
            let mut out = serde_json::to_value(&info).expect("asset file info serializes");
            out["ok"] = json!(true);
            out["command"] = json!("asset-import");
            Ok(Outcome::Json(out))
        }
        Command::AssetCreate {
            project_dir,
            logical_path,
            role,
        } => {
            let service = authoring_service(&project_dir)?;
            let info = service.create_scene_asset(&logical_path, &role)?;
            let mut out = serde_json::to_value(&info).expect("scene asset info serializes");
            out["ok"] = json!(true);
            out["command"] = json!("asset-create");
            Ok(Outcome::Json(out))
        }
        Command::AssetList { project_dir } => {
            let service = authoring_service(&project_dir)?;
            let assets = service.list_scene_assets()?;
            let listed: Vec<Value> = assets
                .iter()
                .map(|a| serde_json::to_value(a).expect("catalog row serializes"))
                .collect();
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "asset-list",
                "count": listed.len(),
                "assets": listed,
            })))
        }
        Command::AssetOpen {
            project_dir,
            logical_path,
        } => {
            let service = authoring_service(&project_dir)?;
            let (info, doc) = service.open_scene_asset(&logical_path)?;
            let mut out = serde_json::to_value(&info).expect("scene asset info serializes");
            out["ok"] = json!(true);
            out["command"] = json!("asset-open");
            out["asset"] = serde_json::to_value(&doc).expect("asset doc serializes");
            Ok(Outcome::Json(out))
        }
        Command::AssetAddEntity {
            project_dir,
            logical_path,
            local_id,
            name,
            local_path,
            components,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let components = parse_components(components)?;
            let (info, entity) = service.add_scene_asset_entity(
                &logical_path,
                &local_id,
                &name,
                local_path.as_deref(),
                components,
                expected_revision.as_deref(),
            )?;
            let mut out = serde_json::to_value(&info).expect("scene asset info serializes");
            out["ok"] = json!(true);
            out["command"] = json!("asset-add-entity");
            out["entity"] = serde_json::to_value(&entity).expect("asset entity serializes");
            Ok(Outcome::Json(out))
        }
        Command::AssetPaintTile {
            project_dir,
            logical_path,
            layer_id,
            x,
            y,
            tileset_id,
            local_index,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let info = service.paint_tile(
                &logical_path,
                &layer_id,
                x,
                y,
                &tileset_id,
                local_index,
                expected_revision.as_deref(),
            )?;
            let mut out = serde_json::to_value(&info).expect("scene asset info serializes");
            out["ok"] = json!(true);
            out["command"] = json!("asset-paint-tile");
            Ok(Outcome::Json(out))
        }
        Command::AssetEraseTile {
            project_dir,
            logical_path,
            layer_id,
            x,
            y,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let info =
                service.erase_tile(&logical_path, &layer_id, x, y, expected_revision.as_deref())?;
            let mut out = serde_json::to_value(&info).expect("scene asset info serializes");
            out["ok"] = json!(true);
            out["command"] = json!("asset-erase-tile");
            Ok(Outcome::Json(out))
        }
        other => unreachable!("run_scene_asset_command received a command owned by another handler: {other:?}"),
    }
}

/// Logic Graph authoring commands (TASK-193).
///
/// Group handler for the TASK-279 dispatch table in `run`: owns
/// exactly these variants; arm bodies are unchanged from the
/// former single `run` match (observable output is identical).
fn run_logic_command(command: Command) -> Result<Outcome, CliError> {
    match command {
        Command::LogicCreate {
            project_dir,
            logical_path,
        } => {
            let service = authoring_service(&project_dir)?;
            let info = service.create_logic_graph(&logical_path)?;
            Ok(Outcome::Json(graph_envelope(
                &info,
                "logic-create",
                json!({}),
            )))
        }
        Command::LogicOpen {
            project_dir,
            logical_path,
        } => {
            let service = authoring_service(&project_dir)?;
            let (info, doc) = service.open_logic_graph(&logical_path)?;
            Ok(Outcome::Json(graph_envelope(
                &info,
                "logic-open",
                json!({ "graph": serde_json::to_value(&doc).expect("graph serializes") }),
            )))
        }
        Command::LogicList { project_dir } => {
            let service = authoring_service(&project_dir)?;
            let graphs = service.list_logic_graphs()?;
            let listed: Vec<Value> = graphs
                .iter()
                .map(|g| serde_json::to_value(g).expect("graph row serializes"))
                .collect();
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "logic-list",
                "count": listed.len(),
                "graphs": listed,
            })))
        }
        Command::LogicNodeTypes { project_dir } => {
            let service = authoring_service(&project_dir)?;
            let types = service.list_logic_node_types();
            let listed: Vec<Value> = types
                .iter()
                .map(|t| serde_json::to_value(t).expect("descriptor serializes"))
                .collect();
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "logic-node-types",
                "count": listed.len(),
                "node_types": listed,
            })))
        }
        Command::LogicValidate {
            project_dir,
            logical_path,
        } => {
            let service = authoring_service(&project_dir)?;
            let issues = service.validate_logic_graph(&logical_path)?;
            let listed: Vec<Value> = issues
                .iter()
                .map(|i| serde_json::to_value(i).expect("issue serializes"))
                .collect();
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "logic-validate",
                "logical_path": logical_path,
                "valid": listed.is_empty(),
                "issues": listed,
            })))
        }
        Command::LogicAddNode {
            project_dir,
            logical_path,
            node_id,
            node_type_id,
            field_values,
            controller_id,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let field_values = match &field_values {
                Some(text) => parse_json_arg(text, "field-values")?,
                None => json!({}),
            };
            let (info, node, inverse) = service.add_logic_node(
                &logical_path,
                &node_id,
                &node_type_id,
                field_values,
                controller_id.as_deref(),
                expected_revision.as_deref(),
            )?;
            Ok(Outcome::Json(graph_envelope(
                &info,
                "logic-add-node",
                json!({
                    "node": serde_json::to_value(&node).expect("node serializes"),
                    "inverse": serde_json::to_value(&inverse).expect("inverse serializes"),
                }),
            )))
        }
        Command::LogicRemoveNode {
            project_dir,
            logical_path,
            node_id,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let (info, removed, inverse) =
                service.remove_logic_node(&logical_path, &node_id, expected_revision.as_deref())?;
            Ok(Outcome::Json(graph_envelope(
                &info,
                "logic-remove-node",
                json!({
                    "removed_node": serde_json::to_value(&removed).expect("node serializes"),
                    "inverse": serde_json::to_value(&inverse).expect("inverse serializes"),
                }),
            )))
        }
        Command::LogicSetNodeField {
            project_dir,
            logical_path,
            node_id,
            field_path,
            value,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let value = parse_json_arg(&value, "value")?;
            let (info, old_value, inverse) = service.set_logic_node_field(
                &logical_path,
                &node_id,
                &field_path,
                value,
                expected_revision.as_deref(),
            )?;
            Ok(Outcome::Json(graph_envelope(
                &info,
                "logic-set-node-field",
                json!({
                    "old_value": old_value,
                    "inverse": serde_json::to_value(&inverse).expect("inverse serializes"),
                }),
            )))
        }
        Command::LogicConnect {
            project_dir,
            logical_path,
            from_node,
            from_port,
            to_node,
            to_port,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let (info, inverse) = service.connect_logic_ports(
                &logical_path,
                &from_node,
                &from_port,
                &to_node,
                &to_port,
                expected_revision.as_deref(),
            )?;
            Ok(Outcome::Json(graph_envelope(
                &info,
                "logic-connect",
                json!({ "inverse": serde_json::to_value(&inverse).expect("inverse serializes") }),
            )))
        }
        Command::LogicDisconnect {
            project_dir,
            logical_path,
            from_node,
            from_port,
            to_node,
            to_port,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let (info, removed, inverse) = service.disconnect_logic_ports(
                &logical_path,
                &from_node,
                &from_port,
                &to_node,
                &to_port,
                expected_revision.as_deref(),
            )?;
            Ok(Outcome::Json(graph_envelope(
                &info,
                "logic-disconnect",
                json!({
                    "removed": removed,
                    "inverse": serde_json::to_value(&inverse).expect("inverse serializes"),
                }),
            )))
        }
        Command::LogicApply {
            project_dir,
            logical_path,
            command_json,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let command: LogicCommand = serde_json::from_str(&command_json)
                .map_err(|e| invalid_input(format!("--command-json is not a LogicCommand: {e}")))?;
            let (info, inverse) = service.apply_logic_command(
                &logical_path,
                &command,
                expected_revision.as_deref(),
            )?;
            Ok(Outcome::Json(graph_envelope(
                &info,
                "logic-apply",
                json!({ "inverse": serde_json::to_value(&inverse).expect("inverse serializes") }),
            )))
        }
        Command::LogicBind {
            project_dir,
            path,
            entity_id,
            logical_path,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let (info, component, previous) = service.bind_logic_to_entity(
                &path,
                &entity_id,
                &logical_path,
                expected_revision.as_deref(),
            )?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "logic-bind",
                json!({
                    "component": serde_json::to_value(&component).expect("component serializes"),
                    "previous_component": serde_json::to_value(&previous).expect("previous serializes"),
                }),
            )))
        }
        Command::LogicUnbind {
            project_dir,
            path,
            entity_id,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let (info, removed) = service.unbind_logic_from_entity(
                &path,
                &entity_id,
                expected_revision.as_deref(),
            )?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "logic-unbind",
                json!({ "removed_components": serde_json::to_value(&removed).expect("removed serializes") }),
            )))
        }
        other => unreachable!("run_logic_command received a command owned by another handler: {other:?}"),
    }
}

/// Animation clip and marker commands (TASK-195).
///
/// Group handler for the TASK-279 dispatch table in `run`: owns
/// exactly these variants; arm bodies are unchanged from the
/// former single `run` match (observable output is identical).
fn run_animation_command(command: Command) -> Result<Outcome, CliError> {
    match command {
        Command::AnimClipUpsert {
            project_dir,
            path,
            clip,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let clip: AnimationClip = serde_json::from_str(&clip)
                .map_err(|e| invalid_input(format!("--clip is not an AnimationClip: {e}")))?;
            let (info, stored, previous) =
                service.upsert_animation_clip(&path, clip, expected_revision.as_deref())?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "anim-clip-upsert",
                json!({
                    "clip": serde_json::to_value(&stored).expect("clip serializes"),
                    "previous_clip": serde_json::to_value(&previous).expect("previous serializes"),
                }),
            )))
        }
        Command::AnimClipRemove {
            project_dir,
            path,
            name,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let (info, removed) =
                service.remove_animation_clip(&path, &name, expected_revision.as_deref())?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "anim-clip-remove",
                json!({ "clip": serde_json::to_value(&removed).expect("clip serializes") }),
            )))
        }
        Command::AnimClipRename {
            project_dir,
            path,
            old_name,
            new_name,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let (info, renamed) = service.rename_animation_clip(
                &path,
                &old_name,
                &new_name,
                expected_revision.as_deref(),
            )?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "anim-clip-rename",
                json!({ "renamed": renamed }),
            )))
        }
        Command::AnimClipList { project_dir, path } => {
            let service = authoring_service(&project_dir)?;
            let clips = service.list_animation_clips(&path)?;
            let listed: Vec<Value> = clips
                .iter()
                .map(|c| serde_json::to_value(c).expect("clip serializes"))
                .collect();
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "anim-clip-list",
                "path": path,
                "count": listed.len(),
                "clips": listed,
            })))
        }
        Command::AnimMarkerAdd {
            project_dir,
            path,
            clip_name,
            name,
            elapsed_ms,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let marker = AnimationMarker { name, elapsed_ms };
            let (info, clip) = service.add_animation_marker(
                &path,
                &clip_name,
                marker,
                expected_revision.as_deref(),
            )?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "anim-marker-add",
                json!({ "clip": serde_json::to_value(&clip).expect("clip serializes") }),
            )))
        }
        Command::AnimMarkerRemove {
            project_dir,
            path,
            clip_name,
            marker_name,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let (info, clip) = service.remove_animation_marker(
                &path,
                &clip_name,
                &marker_name,
                expected_revision.as_deref(),
            )?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "anim-marker-remove",
                json!({ "clip": serde_json::to_value(&clip).expect("clip serializes") }),
            )))
        }
        Command::AnimAssign {
            project_dir,
            path,
            entity_id,
            clip_name,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let (info, previous, current) = service.assign_animation_clip(
                &path,
                &entity_id,
                clip_name.as_deref(),
                expected_revision.as_deref(),
            )?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "anim-assign",
                json!({ "previous_clip": previous, "clip": current }),
            )))
        }
        other => unreachable!("run_animation_command received a command owned by another handler: {other:?}"),
    }
}

/// Selection, ChangeSet and discovery proposal commands (TASK-247/248/249).
///
/// Group handler for the TASK-279 dispatch table in `run`: owns
/// exactly these variants; arm bodies are unchanged from the
/// former single `run` match (observable output is identical).
fn run_proposal_command(
    command: Command,
    apply: &dyn ApplyCommandFn,
) -> Result<Outcome, CliError> {
    match command {
        Command::SelectionResolve {
            project_dir,
            path,
            selection,
        } => {
            let service = authoring_service(&project_dir)?;
            let selection: Selection = serde_json::from_str(&selection)
                .map_err(|e| invalid_input(format!("--selection is not a Selection: {e}")))?;
            let resolved = service.resolve_selection_at(&path, &selection)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "selection-resolve",
                "resolved": serde_json::to_value(&resolved).expect("resolved refs serialize"),
            })))
        }
        Command::SelectionAnnotate {
            project_dir,
            path,
            annotation,
        } => {
            let service = authoring_service(&project_dir)?;
            let new_annotation: NewAnnotation = serde_json::from_str(&annotation)
                .map_err(|e| invalid_input(format!("--annotation is not a NewAnnotation: {e}")))?;
            let created = service.annotate_at(&path, &new_annotation)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "selection-annotate",
                "annotation": serde_json::to_value(&created).expect("annotation serializes"),
            })))
        }
        Command::ChangeSetPreview {
            project_dir,
            path,
            change_set,
        } => {
            let service = authoring_service(&project_dir)?;
            let cs: PendingChangeSet = serde_json::from_str(&change_set)
                .map_err(|e| invalid_input(format!("--change-set is not a PendingChangeSet: {e}")))?;
            let preview = service.preview_change_set_at(&path, &cs, apply)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "change-set-preview",
                "change_id": preview.change_id,
                "base_revision": preview.base_revision,
                "preview_revision": preview.preview_revision,
                "diff": serde_json::to_value(&preview.diff).expect("diff serializes"),
            })))
        }
        Command::ChangeSetApply {
            project_dir,
            path,
            change_set,
        } => {
            let service = authoring_service(&project_dir)?;
            let cs: PendingChangeSet = serde_json::from_str(&change_set)
                .map_err(|e| invalid_input(format!("--change-set is not a PendingChangeSet: {e}")))?;
            let (info, applied) = service.apply_change_set_at(&path, &cs, apply)?;
            let recorded = service.change_set_history().get_log_size();
            Ok(Outcome::Json(scene_envelope(
                &info,
                "change-set-apply",
                json!({
                    "change_id": applied.change_id,
                    "base_revision": applied.base_revision,
                    "new_revision": applied.new_revision,
                    "diff": serde_json::to_value(&applied.diff).expect("diff serializes"),
                    "op_count": applied.ops.len(),
                    // TASK-263: the applied proposal is recorded in the
                    // shared OperationLog history on this path too;
                    // the count proves the recording happened.
                    "recorded_history_entries": recorded,
                }),
            )))
        }
        Command::ChangeSetReject {
            project_dir,
            path,
            change_set,
        } => {
            let service = authoring_service(&project_dir)?;
            let cs: PendingChangeSet = serde_json::from_str(&change_set)
                .map_err(|e| invalid_input(format!("--change-set is not a PendingChangeSet: {e}")))?;
            let (info, rejected_id) = service.reject_change_set_at(&path, &cs)?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "change-set-reject",
                json!({ "rejected": true, "change_id": rejected_id }),
            )))
        }
        Command::DiscoveryQuery {
            project_dir,
            path,
            query,
        } => {
            let service = authoring_service(&project_dir)?;
            let query: DiscoveryQuery = serde_json::from_str(&query)
                .map_err(|e| invalid_input(format!("--query is not a DiscoveryQuery: {e}")))?;
            let result = service.discover_at(&path, &query)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "discovery-query",
                "result": serde_json::to_value(&result).expect("discovery result serializes"),
            })))
        }
        Command::DiscoveryPlan {
            project_dir,
            path,
            plan,
        } => {
            let service = authoring_service(&project_dir)?;
            let plan: CompositionPlan = serde_json::from_str(&plan)
                .map_err(|e| invalid_input(format!("--plan is not a CompositionPlan: {e}")))?;
            let report = service.plan_at(&path, &plan)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "discovery-plan",
                "report": serde_json::to_value(&report).expect("plan report serializes"),
            })))
        }
        other => unreachable!("run_proposal_command received a command owned by another handler: {other:?}"),
    }
}

/// Gallery composition and playground flow commands (TASK-255/256).
///
/// Group handler for the TASK-279 dispatch table in `run`: owns
/// exactly these variants; arm bodies are unchanged from the
/// former single `run` match (observable output is identical).
fn run_gallery_command(
    command: Command,
    apply: &dyn ApplyCommandFn,
) -> Result<Outcome, CliError> {
    match command {
        Command::GalleryList {
            project_dir,
            gallery_root: root_arg,
            query,
        } => {
            let service = authoring_service(&project_dir)?;
            let root = gallery_root(&project_dir, &root_arg)?;
            let query: GalleryQuery = match &query {
                Some(raw) => serde_json::from_str(raw)
                    .map_err(|e| invalid_input(format!("--query is not a GalleryQuery: {e}")))?,
                None => GalleryQuery::default(),
            };
            let result = service.gallery_list(&root, &query)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "gallery-list",
                "result": serde_json::to_value(&result).expect("gallery list serializes"),
            })))
        }
        Command::GalleryDescribe {
            project_dir,
            gallery_root: root_arg,
            id,
        } => {
            let service = authoring_service(&project_dir)?;
            let root = gallery_root(&project_dir, &root_arg)?;
            let entry = service.gallery_describe(&root, &id)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "gallery-describe",
                "entry": serde_json::to_value(&entry).expect("gallery entry serializes"),
            })))
        }
        Command::GalleryPreview {
            project_dir,
            gallery_root: root_arg,
            id,
            params,
            seed,
            target_path,
        } => {
            let service = authoring_service(&project_dir)?;
            let root = gallery_root(&project_dir, &root_arg)?;
            let request = GalleryPreviewRequest {
                params: optional_json_arg(&params, "--params")?,
                seed,
                target_path,
            };
            let preview = service.gallery_preview(&root, &id, &request)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "gallery-preview",
                "preview": serde_json::to_value(&preview).expect("gallery preview serializes"),
            })))
        }
        Command::GalleryInstantiate {
            project_dir,
            gallery_root: root_arg,
            id,
            params,
            seed,
            target_path,
        } => {
            let service = authoring_service(&project_dir)?;
            let root = gallery_root(&project_dir, &root_arg)?;
            let request = GalleryInstantiateRequest {
                entry_id: id,
                preview: GalleryPreviewRequest {
                    params: optional_json_arg(&params, "--params")?,
                    seed,
                    target_path,
                },
            };
            let outcome = service.gallery_instantiate(&root, &request)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "gallery-instantiate",
                "outcome": serde_json::to_value(&outcome).expect("gallery outcome serializes"),
            })))
        }
        Command::GalleryRemix {
            project_dir,
            gallery_root: root_arg,
            id,
            target_path,
            new_scene_id,
            author,
            at_ms,
            reason,
        } => {
            let service = authoring_service(&project_dir)?;
            let root = gallery_root(&project_dir, &root_arg)?;
            let at_ms = at_ms.unwrap_or_else(|| {
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0)
            });
            let request = GalleryRemixRequest {
                entry_id: id,
                target_path,
                new_scene_id,
                author,
                at_ms,
                reason,
            };
            let outcome = service.gallery_remix(&root, &request)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "gallery-remix",
                "remix": serde_json::to_value(&outcome).expect("gallery remix serializes"),
            })))
        }
        Command::PlaygroundRun {
            project_dir,
            path,
            flow,
        } => {
            let service = authoring_service(&project_dir)?;
            let flow: PlaygroundFlow = serde_json::from_str(&flow)
                .map_err(|e| invalid_input(format!("--flow is not a PlaygroundFlow: {e}")))?;
            // One-shot surface: the session books live for this
            // invocation only, but the whole flow runs inside it
            // — the same cores and semantics as an SDK session.
            let session = PlaygroundSession::new();
            let report = service.playground_run_at(&path, &flow, &session, apply)?;
            if report.completed {
                Ok(Outcome::Json(json!({
                    "ok": true,
                    "command": "playground-run",
                    "report": serde_json::to_value(&report).expect("report serializes"),
                })))
            } else {
                Err(CliError::PlaygroundIncomplete(report))
            }
        }
        Command::PlaygroundSnapshot { project_dir, path } => {
            let service = authoring_service(&project_dir)?;
            let session = PlaygroundSession::new();
            let snapshot = service.playground_snapshot_at(&path, &session)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "playground-snapshot",
                "snapshot": serde_json::to_value(&snapshot).expect("snapshot serializes"),
            })))
        }
        other => unreachable!("run_gallery_command received a command owned by another handler: {other:?}"),
    }
}

/// Rig studio commands (TASK-238/260).
///
/// Group handler for the TASK-279 dispatch table in `run`: owns
/// exactly these variants; arm bodies are unchanged from the
/// former single `run` match (observable output is identical).
fn run_rig_command(command: Command) -> Result<Outcome, CliError> {
    match command {
        Command::RigGet { project_dir, path } => {
            let service = authoring_service(&project_dir)?;
            let rig = service.get_rig(&path)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "rig-get",
                "rig": serde_json::to_value(&rig).expect("rig info serializes"),
            })))
        }
        Command::RigCreate {
            project_dir,
            path,
            slug,
            size,
            seed,
            expected_revision,
            include_snapshot,
        } => {
            let service = authoring_service(&project_dir)?;
            let op = RigOp::CreateFromTemplateSlug { slug, size, seed };
            let (info, outcome) =
                service.apply_rig_op(&path, &op, expected_revision.as_deref())?;
            Ok(Outcome::Json(rig_envelope(
                &info,
                "rig-create",
                &outcome,
                include_snapshot,
            )))
        }
        Command::RigSetBoneRotation {
            project_dir,
            path,
            bone,
            rotation_rad,
            snap_rad,
            expected_revision,
            include_snapshot,
        } => {
            let service = authoring_service(&project_dir)?;
            let op = RigOp::SetBoneRotation {
                bone: StableId::new(bone),
                rotation_rad,
                snap_rad,
            };
            let (info, outcome) =
                service.apply_rig_op(&path, &op, expected_revision.as_deref())?;
            Ok(Outcome::Json(rig_envelope(
                &info,
                "rig-set-bone-rotation",
                &outcome,
                include_snapshot,
            )))
        }
        Command::RigSetBoneTranslation {
            project_dir,
            path,
            bone,
            x,
            y,
            snap_units,
            expected_revision,
            include_snapshot,
        } => {
            let service = authoring_service(&project_dir)?;
            let op = RigOp::SetBoneTranslation {
                bone: StableId::new(bone),
                x,
                y,
                snap_units,
            };
            let (info, outcome) =
                service.apply_rig_op(&path, &op, expected_revision.as_deref())?;
            Ok(Outcome::Json(rig_envelope(
                &info,
                "rig-set-bone-translation",
                &outcome,
                include_snapshot,
            )))
        }
        Command::RigSetIkTarget {
            project_dir,
            path,
            x,
            y,
            expected_revision,
            include_snapshot,
        } => {
            let service = authoring_service(&project_dir)?;
            let op = RigOp::SetIkTarget { x, y };
            let (info, outcome) =
                service.apply_rig_op(&path, &op, expected_revision.as_deref())?;
            Ok(Outcome::Json(rig_envelope(
                &info,
                "rig-set-ik-target",
                &outcome,
                include_snapshot,
            )))
        }
        Command::RigSetVertexWeight {
            project_dir,
            path,
            vertex,
            bone,
            weight,
            expected_revision,
            include_snapshot,
        } => {
            let service = authoring_service(&project_dir)?;
            let op = RigOp::SetVertexWeight {
                vertex,
                bone: StableId::new(bone),
                weight,
            };
            let (info, outcome) =
                service.apply_rig_op(&path, &op, expected_revision.as_deref())?;
            Ok(Outcome::Json(rig_envelope(
                &info,
                "rig-set-vertex-weight",
                &outcome,
                include_snapshot,
            )))
        }
        Command::RigSetActiveSkin {
            project_dir,
            path,
            skin,
            expected_revision,
            include_snapshot,
        } => {
            let service = authoring_service(&project_dir)?;
            let op = RigOp::SetActiveSkin {
                skin: StableId::new(skin),
            };
            let (info, outcome) =
                service.apply_rig_op(&path, &op, expected_revision.as_deref())?;
            Ok(Outcome::Json(rig_envelope(
                &info,
                "rig-set-active-skin",
                &outcome,
                include_snapshot,
            )))
        }
        Command::RigGenerateWalkClip {
            project_dir,
            path,
            clip_name,
            expected_revision,
            include_snapshot,
        } => {
            let service = authoring_service(&project_dir)?;
            let op = RigOp::GenerateWalkClip { clip_name };
            let (info, outcome) =
                service.apply_rig_op(&path, &op, expected_revision.as_deref())?;
            Ok(Outcome::Json(rig_envelope(
                &info,
                "rig-generate-walk-clip",
                &outcome,
                include_snapshot,
            )))
        }
        Command::RigSetActiveClip {
            project_dir,
            path,
            clip_name,
            expected_revision,
            include_snapshot,
        } => {
            let service = authoring_service(&project_dir)?;
            let op = RigOp::SetActiveClip { clip_name };
            let (info, outcome) =
                service.apply_rig_op(&path, &op, expected_revision.as_deref())?;
            Ok(Outcome::Json(rig_envelope(
                &info,
                "rig-set-active-clip",
                &outcome,
                include_snapshot,
            )))
        }
        Command::RigEditClipRotationKey {
            project_dir,
            path,
            clip_name,
            bone,
            key_index,
            rotation_rad,
            expected_revision,
            include_snapshot,
        } => {
            let service = authoring_service(&project_dir)?;
            let op = RigOp::EditClipRotationKey {
                clip_name,
                bone: StableId::new(bone),
                key_index,
                rotation_rad,
            };
            let (info, outcome) =
                service.apply_rig_op(&path, &op, expected_revision.as_deref())?;
            Ok(Outcome::Json(rig_envelope(
                &info,
                "rig-edit-clip-rotation-key",
                &outcome,
                include_snapshot,
            )))
        }
        Command::RigAddInstance {
            project_dir,
            path,
            definition_id,
            instance_id,
            expected_revision,
            include_snapshot,
        } => {
            let service = authoring_service(&project_dir)?;
            let op = RigOp::AddInstance {
                definition_id: StableId::new(definition_id),
                instance_id: StableId::new(instance_id),
            };
            let (info, outcome) =
                service.apply_rig_op(&path, &op, expected_revision.as_deref())?;
            Ok(Outcome::Json(rig_envelope(
                &info,
                "rig-add-instance",
                &outcome,
                include_snapshot,
            )))
        }
        Command::RigSelectInstance {
            project_dir,
            path,
            instance_id,
            expected_revision,
            include_snapshot,
        } => {
            let service = authoring_service(&project_dir)?;
            let op = RigOp::SelectInstance {
                instance_id: StableId::new(instance_id),
            };
            let (info, outcome) =
                service.apply_rig_op(&path, &op, expected_revision.as_deref())?;
            Ok(Outcome::Json(rig_envelope(
                &info,
                "rig-select-instance",
                &outcome,
                include_snapshot,
            )))
        }
        Command::RigSetInstanceBoneRotation {
            project_dir,
            path,
            instance_id,
            bone,
            rotation_rad,
            snap_rad,
            expected_revision,
            include_snapshot,
        } => {
            let service = authoring_service(&project_dir)?;
            let op = RigOp::SetInstanceBoneRotation {
                instance_id: StableId::new(instance_id),
                bone: StableId::new(bone),
                rotation_rad,
                snap_rad,
            };
            let (info, outcome) =
                service.apply_rig_op(&path, &op, expected_revision.as_deref())?;
            Ok(Outcome::Json(rig_envelope(
                &info,
                "rig-set-instance-bone-rotation",
                &outcome,
                include_snapshot,
            )))
        }
        other => unreachable!("run_rig_command received a command owned by another handler: {other:?}"),
    }
}

/// Kit/generator installation and design-lens commands (TASK-182/215/232).
///
/// Group handler for the TASK-279 dispatch table in `run`: owns
/// exactly these variants; arm bodies are unchanged from the
/// former single `run` match (observable output is identical).
fn run_extension_command(command: Command) -> Result<Outcome, CliError> {
    match command {
        Command::KitInstall { project_dir, from } => {
            let session = kit_session(&project_dir)?;
            let source = ensure_source_within_project(&project_dir, &from)?;
            let manifest_path = if source.is_dir() {
                source.join("kit.json")
            } else {
                source
            };
            let bytes = std::fs::read(&manifest_path).map_err(|e| {
                invalid_input(format!(
                    "cannot read kit manifest {}: {e}",
                    manifest_path.display()
                ))
            })?;
            let registry = session.extension_registry();
            let mut guard = registry.lock().map_err(|_| {
                CliError::Semantic(SemanticError::Store(StoreError::Io(
                    "extension registry lock poisoned".to_string(),
                )))
            })?;
            let summary = install_kit(session.store(), &mut *guard, &bytes)?;
            drop(guard);
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "kit-install",
                "id": summary.id,
                "version": summary.version,
                "format_version": summary.format_version,
                "required_domain_version": summary.required_domain_version,
            })))
        }
        Command::KitList { project_dir } => {
            let session = kit_session(&project_dir)?;
            let registry = session.extension_registry();
            let mut guard = registry.lock().map_err(|_| {
                CliError::Semantic(SemanticError::Store(StoreError::Io(
                    "extension registry lock poisoned".to_string(),
                )))
            })?;
            let kits = list_kits(session.store(), &mut *guard)?;
            drop(guard);
            let listed: Vec<Value> = kits
                .iter()
                .map(|k| {
                    json!({
                        "id": k.id,
                        "version": k.version,
                        "format_version": k.format_version,
                        "required_domain_version": k.required_domain_version,
                    })
                })
                .collect();
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "kit-list",
                "count": listed.len(),
                "kits": listed,
            })))
        }
        Command::KitUninstall { project_dir, id } => {
            let session = kit_session(&project_dir)?;
            let registry = session.extension_registry();
            let mut guard = registry.lock().map_err(|_| {
                CliError::Semantic(SemanticError::Store(StoreError::Io(
                    "extension registry lock poisoned".to_string(),
                )))
            })?;
            uninstall_kit(session.store(), &mut *guard, &id)?;
            drop(guard);
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "kit-uninstall",
                "id": id,
            })))
        }
        Command::GeneratorInstall {
            project_dir,
            from,
            grant_network,
            grant_write_assets,
        } => {
            let session = kit_session(&project_dir)?;
            let source = ensure_source_within_project(&project_dir, &from)?;
            let registry = session.extension_registry();
            let mut guard = registry.lock().map_err(|_| {
                CliError::Semantic(SemanticError::Store(StoreError::Io(
                    "extension registry lock poisoned".to_string(),
                )))
            })?;
            let mut generators = GeneratorRegistry::with_builtins();
            let summary = install_generator_from_dir(
                session.store(),
                &mut *guard,
                &mut generators,
                &source,
                PermissionGrants {
                    network: grant_network,
                    write_assets: grant_write_assets,
                },
            )?;
            drop(guard);
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "generator-install",
                "generator": serde_json::to_value(&summary).expect("summary serializes"),
            })))
        }
        Command::GeneratorList { project_dir } => {
            let session = kit_session(&project_dir)?;
            let registry = session.extension_registry();
            let mut guard = registry.lock().map_err(|_| {
                CliError::Semantic(SemanticError::Store(StoreError::Io(
                    "extension registry lock poisoned".to_string(),
                )))
            })?;
            let mut generators = GeneratorRegistry::with_builtins();
            let listed = list_generators(session.store(), &mut generators, &mut *guard)?;
            drop(guard);
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "generator-list",
                "count": listed.len(),
                "generators": serde_json::to_value(&listed).expect("summaries serialize"),
            })))
        }
        Command::GeneratorDescribe { project_dir, id } => {
            let session = kit_session(&project_dir)?;
            let registry = session.extension_registry();
            let mut guard = registry.lock().map_err(|_| {
                CliError::Semantic(SemanticError::Store(StoreError::Io(
                    "extension registry lock poisoned".to_string(),
                )))
            })?;
            let mut generators = GeneratorRegistry::with_builtins();
            let described = describe_generator(session.store(), &mut generators, &mut *guard, &id)?;
            drop(guard);
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "generator-describe",
                "generator": serde_json::to_value(&described).expect("description serializes"),
            })))
        }
        Command::GeneratorUninstall { project_dir, id } => {
            let session = kit_session(&project_dir)?;
            let registry = session.extension_registry();
            let mut guard = registry.lock().map_err(|_| {
                CliError::Semantic(SemanticError::Store(StoreError::Io(
                    "extension registry lock poisoned".to_string(),
                )))
            })?;
            let mut generators = GeneratorRegistry::with_builtins();
            // A CLI process holds no persisted C02 registry (it is
            // session-local state), so the affected-derivative
            // list computed here is empty by construction; the
            // library API takes the live registry from callers
            // that have one.
            let removed = uninstall_generator(
                session.store(),
                &mut *guard,
                &mut generators,
                &editor_model::recipes::RecipeRegistry::new(),
                &id,
            )?;
            drop(guard);
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "generator-uninstall",
                "id": removed.id,
                "affected_derivative_ids": removed.affected_derivative_ids.iter().map(|d| d.as_str()).collect::<Vec<_>>(),
            })))
        }
        Command::DesignIndex { project_dir } => {
            let session = kit_session(&project_dir)?;
            let (_universe, _kits, _generators, index) = design_cli_context(&session)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "design-index",
                "count": index.entries.len(),
                "entries": serde_json::to_value(&index.entries).expect("index entries serialize"),
                "diagnostics": serde_json::to_value(index.diagnostics()).expect("diagnostics serialize"),
            })))
        }
        Command::DesignLens {
            project_dir,
            id,
            cursor,
            page_size,
        } => {
            let available: Vec<String> = builtin_design_lenses()
                .into_iter()
                .map(|def| def.id)
                .collect();
            let def = builtin_lens(&id).ok_or_else(|| {
                CliError::Semantic(SemanticError::InvalidInput(format!(
                    "unknown design lens '{id}'; available: {}",
                    available.join(", ")
                )))
            })?;
            let session = kit_session(&project_dir)?;
            let (_universe, kits, generator_ids, index) = design_cli_context(&session)?;
            let ctx = DesignLensContext {
                gdd_index: Some(&index),
                kits: &kits,
                generator_ids: &generator_ids,
                ..Default::default()
            };
            let result = query_design_lens(&def, &ctx, cursor.as_deref(), page_size)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "design-lens",
                "lens_id": result.lens_id,
                "total": result.page.total,
                "items": serde_json::to_value(&result.page.items).expect("lens items serialize"),
                "next_cursor": result.page.next_cursor,
                "notes": result.notes,
            })))
        }
        other => unreachable!("run_extension_command received a command owned by another handler: {other:?}"),
    }
}

/// Atlas packing and sprite sheet commands (TASK-220).
///
/// Group handler for the TASK-279 dispatch table in `run`: owns
/// exactly these variants; arm bodies are unchanged from the
/// former single `run` match (observable output is identical).
fn run_atlas_sprite_command(command: Command) -> Result<Outcome, CliError> {
    match command {
        Command::AtlasPack {
            input_dir,
            output_dir,
            algorithm,
            rotation,
            max_width,
            max_height,
            padding,
            extrude,
            power_of_two,
            no_trim,
        } => {
            use editor_model::atlas::{PackAlgorithm, PackOptions, RotationPolicy};
            let algorithm = match algorithm.as_deref() {
                None | Some("maxrects") => PackAlgorithm::MaxRects,
                Some("grid") => PackAlgorithm::Grid,
                Some("bitmap") => PackAlgorithm::BitmapOccupancy,
                Some(other) => {
                    return Err(invalid_input(format!(
                        "--algorithm must be maxrects, grid or bitmap, got {other:?}"
                    )));
                }
            };
            let rotation = match rotation.as_deref() {
                None | Some("only_if_needed") => RotationPolicy::OnlyIfNeeded,
                Some("try_both") => RotationPolicy::TryBoth,
                Some("never") => RotationPolicy::Never,
                Some(other) => {
                    return Err(invalid_input(format!(
                        "--rotation must be only_if_needed, try_both or never, got {other:?}"
                    )));
                }
            };
            let mut options = PackOptions {
                algorithm,
                rotation,
                power_of_two,
                ..PackOptions::default()
            };
            if let Some(v) = max_width {
                options.max_width = v;
            }
            if let Some(v) = max_height {
                options.max_height = v;
            }
            if let Some(v) = padding {
                options.padding = v;
            }
            if let Some(v) = extrude {
                options.extrude = v;
            }
            let outcome =
                crate::atlas_cli::pack_directory(&input_dir, &output_dir, &options, !no_trim)
                    .map_err(|e| invalid_input(e.to_string()))?;
            let plan = &outcome.plan;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "atlas-pack",
                "plan_path": outcome.plan_path.display().to_string(),
                "fingerprint": plan.fingerprint,
                "frames": plan.frames.len(),
                "occupancy": plan.occupancy(),
                "sheets": plan.sheets.iter().map(|s| json!({
                    "index": s.index,
                    "width": s.width,
                    "height": s.height,
                    "file": outcome.sheet_paths.get(s.index as usize)
                        .map(|p| p.display().to_string())
                        .unwrap_or_default(),
                })).collect::<Vec<_>>(),
            })))
        }
        Command::AtlasPackSet {
            set_dir,
            maps,
            output_dir,
            name,
            algorithm,
            rotation,
            max_width,
            max_height,
            padding,
            extrude,
            power_of_two,
            no_trim,
            variants,
            max_px_per_sheet,
            max_bytes_per_set,
        } => {
            use editor_model::atlas::{PackAlgorithm, PackOptions, RotationPolicy};
            use editor_model::texture_set::{MapKind, TextureSetLimits, VariantSpec};
            let algorithm = match algorithm.as_deref() {
                None | Some("maxrects") => PackAlgorithm::MaxRects,
                Some("grid") => PackAlgorithm::Grid,
                Some("bitmap") => PackAlgorithm::BitmapOccupancy,
                Some(other) => {
                    return Err(invalid_input(format!(
                        "--algorithm must be maxrects, grid or bitmap, got {other:?}"
                    )));
                }
            };
            let rotation = match rotation.as_deref() {
                None | Some("only_if_needed") => RotationPolicy::OnlyIfNeeded,
                Some("try_both") => RotationPolicy::TryBoth,
                Some("never") => RotationPolicy::Never,
                Some(other) => {
                    return Err(invalid_input(format!(
                        "--rotation must be only_if_needed, try_both or never, got {other:?}"
                    )));
                }
            };
            let mut map_dirs: Vec<(MapKind, PathBuf)> = Vec::new();
            if !maps.is_empty() {
                for entry in &maps {
                    let (slug, path) = entry.split_once('=').ok_or_else(|| {
                        invalid_input(format!("--map must be <slug>=<path>, got {entry:?}"))
                    })?;
                    let kind = MapKind::from_slug(slug)
                        .ok_or_else(|| invalid_input(format!("unknown map slug {slug:?}")))?;
                    map_dirs.push((kind, PathBuf::from(path)));
                }
            } else if let Some(root) = &set_dir {
                let rank = |kind: &MapKind| match kind {
                    MapKind::Color => (0u8, String::new()),
                    MapKind::Normal => (1, String::new()),
                    MapKind::Emissive => (2, String::new()),
                    MapKind::Custom(n) => (3, n.clone()),
                };
                let entries = std::fs::read_dir(root).map_err(|e| {
                    invalid_input(format!("cannot read set dir {}: {e}", root.display()))
                })?;
                for entry in entries.flatten() {
                    let path = entry.path();
                    if !path.is_dir() {
                        continue;
                    }
                    if let Some(kind) = path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .and_then(MapKind::from_slug)
                    {
                        map_dirs.push((kind, path));
                    }
                }
                map_dirs.sort_by_key(|(kind, _)| rank(kind));
                if map_dirs.is_empty() {
                    return Err(invalid_input(format!(
                        "no map directories (color/normal/emissive/custom_<name>) under {}",
                        root.display()
                    )));
                }
            } else {
                return Err(invalid_input(
                    "--set-dir or at least one --map <slug>=<path> is required".to_string(),
                ));
            }
            let mut variant_specs: Vec<VariantSpec> = Vec::new();
            for entry in &variants {
                let (vname, scale) = entry.split_once(':').ok_or_else(|| {
                    invalid_input(format!("--variant must be <name>:<scale>, got {entry:?}"))
                })?;
                let scale: f32 = scale.parse().map_err(|_| {
                    invalid_input(format!("--variant scale must be a number, got {entry:?}"))
                })?;
                variant_specs.push(VariantSpec::new(vname.to_string(), scale));
            }
            let mut options = PackOptions {
                algorithm,
                rotation,
                power_of_two,
                ..PackOptions::default()
            };
            if let Some(v) = max_width {
                options.max_width = v;
            }
            if let Some(v) = max_height {
                options.max_height = v;
            }
            if let Some(v) = padding {
                options.padding = v;
            }
            if let Some(v) = extrude {
                options.extrude = v;
            }
            let limits = TextureSetLimits {
                max_px_per_sheet,
                max_bytes_per_set,
            };
            let set_name = name.unwrap_or_else(|| {
                set_dir
                    .as_ref()
                    .and_then(|d| d.file_name())
                    .and_then(|s| s.to_str())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "texture-set".to_string())
            });
            let outcome = crate::atlas_cli::pack_texture_set_directory(
                &map_dirs,
                &output_dir,
                &set_name,
                &options,
                &limits,
                &variant_specs,
                !no_trim,
            )
            .map_err(|e| invalid_input(e.to_string()))?;
            let sheet_files: serde_json::Map<String, serde_json::Value> = outcome
                .sheet_paths
                .iter()
                .map(|(kind, paths)| {
                    (
                        kind.slug(),
                        json!(
                            paths
                                .iter()
                                .map(|p| p.display().to_string())
                                .collect::<Vec<_>>()
                        ),
                    )
                })
                .collect();
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "atlas-pack-set",
                "plan_path": outcome.plan_path.display().to_string(),
                "kind": outcome.plan.slug(),
                "frames": outcome.plan.frame_count(),
                "maps": map_dirs.iter().map(|(k, _)| k.slug()).collect::<Vec<_>>(),
                "sheets": outcome.plan.sheets().iter().map(|s| json!({
                    "index": s.index,
                    "width": s.width,
                    "height": s.height,
                })).collect::<Vec<_>>(),
                "sheet_files": sheet_files,
            })))
        }
        Command::AtlasSplit {
            input_file,
            output_dir,
            cols,
            rows,
            tile_width,
            tile_height,
            base,
        } => {
            use editor_model::texture_set::SplitSpec;
            let spec = if cols.is_some() || rows.is_some() {
                match (cols, rows) {
                    (Some(cols), Some(rows)) => SplitSpec::Grid { cols, rows },
                    _ => {
                        return Err(invalid_input(
                            "--cols and --rows must be given together".to_string(),
                        ));
                    }
                }
            } else if tile_width.is_some() || tile_height.is_some() {
                match (tile_width, tile_height) {
                    (Some(width), Some(height)) => SplitSpec::Tile { width, height },
                    _ => {
                        return Err(invalid_input(
                            "--tile-width and --tile-height must be given together".to_string(),
                        ));
                    }
                }
            } else {
                return Err(invalid_input(
                    "either --cols/--rows or --tile-width/--tile-height is required".to_string(),
                ));
            };
            let outcomes = crate::atlas_cli::split_image_file(
                &input_file,
                &output_dir,
                &spec,
                base.as_deref(),
            )
            .map_err(|e| invalid_input(e.to_string()))?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "atlas-split",
                "cells": outcomes.iter().map(|o| json!({
                    "id": o.cell.id.to_string(),
                    "row": o.cell.row,
                    "col": o.cell.col,
                    "path": o.path.display().to_string(),
                })).collect::<Vec<_>>(),
                "count": outcomes.len(),
            })))
        }
        Command::IlluminatorPackSet {
            color_dir,
            emissive_dir,
            output_dir,
            name,
            algorithm,
            rotation,
            max_width,
            max_height,
            padding,
            extrude,
            power_of_two,
            no_trim,
            normal_strength,
            gradient,
            convention,
            height_source,
            tile,
            variants,
            max_px_per_sheet,
            max_bytes_per_set,
        } => {
            use editor_model::atlas::{PackAlgorithm, PackOptions, RotationPolicy};
            use editor_model::sprite_illuminator::{
                GradientMethod, HeightSource, NormalConvention, NormalParams,
            };
            use editor_model::texture_set::{MapKind, TextureSetLimits, VariantSpec};
            let algorithm = match algorithm.as_deref() {
                None | Some("maxrects") => PackAlgorithm::MaxRects,
                Some("grid") => PackAlgorithm::Grid,
                Some(other) => {
                    return Err(invalid_input(format!(
                        "--algorithm must be maxrects or grid, got {other:?}"
                    )));
                }
            };
            let rotation = match rotation.as_deref() {
                None | Some("only_if_needed") => RotationPolicy::OnlyIfNeeded,
                Some("try_both") => RotationPolicy::TryBoth,
                Some("never") => RotationPolicy::Never,
                Some(other) => {
                    return Err(invalid_input(format!(
                        "--rotation must be only_if_needed, try_both or never, got {other:?}"
                    )));
                }
            };
            let method = match gradient.as_deref() {
                None | Some("sobel") => GradientMethod::Sobel,
                Some("central") => GradientMethod::Central,
                Some(other) => {
                    return Err(invalid_input(format!(
                        "--gradient must be sobel or central, got {other:?}"
                    )));
                }
            };
            let conv = match convention.as_deref() {
                None | Some("opengl") => NormalConvention::OpenGl,
                Some("directx") => NormalConvention::DirectX,
                Some(other) => {
                    return Err(invalid_input(format!(
                        "--convention must be opengl or directx, got {other:?}"
                    )));
                }
            };
            let source = match height_source.as_deref() {
                None | Some("luminance_times_alpha") => HeightSource::LuminanceTimesAlpha,
                Some("luminance") => HeightSource::Luminance,
                Some("alpha") => HeightSource::Alpha,
                Some(other) => {
                    return Err(invalid_input(format!(
                        "--height-source must be luminance, alpha or luminance_times_alpha, got {other:?}"
                    )));
                }
            };
            let mut variant_specs: Vec<VariantSpec> = Vec::new();
            for entry in &variants {
                let (vname, scale) = entry.split_once(':').ok_or_else(|| {
                    invalid_input(format!("--variant must be <name>:<scale>, got {entry:?}"))
                })?;
                let scale: f32 = scale.parse().map_err(|_| {
                    invalid_input(format!("--variant scale must be a number, got {entry:?}"))
                })?;
                variant_specs.push(VariantSpec::new(vname.to_string(), scale));
            }
            let mut options = PackOptions {
                algorithm,
                rotation,
                power_of_two,
                ..PackOptions::default()
            };
            if let Some(v) = max_width {
                options.max_width = v;
            }
            if let Some(v) = max_height {
                options.max_height = v;
            }
            if let Some(v) = padding {
                options.padding = v;
            }
            if let Some(v) = extrude {
                options.extrude = v;
            }
            let limits = TextureSetLimits { max_px_per_sheet, max_bytes_per_set };
            let batch = crate::atlas_cli::IlluminatorBatchOptions {
                normal: NormalParams {
                    strength: normal_strength.unwrap_or(2.0),
                    method,
                    convention: conv,
                },
                height_source: source,
                tile,
            };
            let outcome = crate::atlas_cli::pack_illuminated_set_directory(
                &color_dir,
                emissive_dir.as_deref(),
                &output_dir,
                &name.unwrap_or_else(|| "illuminated-set".to_string()),
                &options,
                &limits,
                &variant_specs,
                !no_trim,
                &batch,
            )
            .map_err(|e| invalid_input(e.to_string()))?;
            let sheet_files: serde_json::Map<String, serde_json::Value> = outcome
                .sheet_paths
                .iter()
                .map(|(kind, paths)| {
                    (
                        kind.slug(),
                        json!(paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>()),
                    )
                })
                .collect();
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "illuminator-pack-set",
                "plan_path": outcome.plan_path.display().to_string(),
                "frames": outcome.plan.plan.frames.len(),
                "maps": [MapKind::Color.slug(), MapKind::Normal.slug(), MapKind::Emissive.slug()],
                "map_spaces": {
                    "color": "srgb",
                    "normal": "linear-data",
                    "emissive": "linear-data",
                },
                "sheets": outcome.plan.plan.sheets.iter().map(|s| json!({
                    "index": s.index,
                    "width": s.width,
                    "height": s.height,
                })).collect::<Vec<_>>(),
                "sheet_files": sheet_files,
            })))
        }
        Command::SpriteExport {
            from,
            png_out,
            sidecar_out,
        } => {
            let doc =
                crate::sprite_cli::load_sprite_sidecar(&from).map_err(|e| invalid_input(e.to_string()))?;
            let sidecar_path = sidecar_out.unwrap_or_else(|| {
                let stem = png_out
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "sprite".to_string());
                png_out.with_file_name(format!("{stem}.sprite.json"))
            });
            let outcome = crate::sprite_cli::export_sprite(&doc, &png_out, &sidecar_path)
                .map_err(|e| invalid_input(e.to_string()))?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "sprite-export",
                "png_path": outcome.png_path.display().to_string(),
                "sidecar_path": outcome.sidecar_path.display().to_string(),
                "sheet_width": outcome.sheet_width,
                "sheet_height": outcome.sheet_height,
                "cols": outcome.cols,
                "rows": outcome.rows,
                "frames": doc.frames.len(),
            })))
        }
        Command::SpriteImport {
            png,
            sidecar,
            cols,
            rows,
            fps,
            out,
        } => {
            let doc = match (&sidecar, cols, rows) {
                (Some(sidecar_path), _, _) => {
                    crate::sprite_cli::import_sprite_pair(&png, sidecar_path)
                        .map_err(|e| invalid_input(e.to_string()))?
                }
                (None, Some(cols), Some(rows)) => crate::sprite_cli::import_sprite_sheet_file(
                    &png,
                    cols,
                    rows,
                    fps.unwrap_or(editor_model::sprite::DEFAULT_SPRITE_FPS),
                )
                .map_err(|e| invalid_input(e.to_string()))?,
                (None, _, _) => {
                    return Err(invalid_input(
                        "either --sidecar (pair import) or --cols/--rows (sheet import) is required"
                            .to_string(),
                    ));
                }
            };
            crate::sprite_cli::save_sprite_sidecar(&doc, &out)
                .map_err(|e| invalid_input(e.to_string()))?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "sprite-import",
                "out_path": out.display().to_string(),
                "width": doc.width,
                "height": doc.height,
                "frames": doc.frames.len(),
            })))
        }
        Command::SpriteBatch {
            sprite,
            op,
            frames,
            tag,
            all,
        } => {
            use editor_model::sprite::{BatchTransform, batch_transform_op};
            let transform = match op.as_str() {
                "flip-h" => BatchTransform::FlipH,
                "flip-v" => BatchTransform::FlipV,
                "rotate-cw90" => BatchTransform::RotateCw90,
                "rotate-ccw90" => BatchTransform::RotateCcw90,
                "rotate-180" => BatchTransform::Rotate180,
                other => {
                    return Err(invalid_input(format!(
                        "--op must be flip-h, flip-v, rotate-cw90, rotate-ccw90 or rotate-180, got {other:?}"
                    )));
                }
            };
            let selectors = [frames.is_some(), tag.is_some(), all]
                .into_iter()
                .filter(|b| *b)
                .count();
            if selectors != 1 {
                return Err(invalid_input(
                    "exactly one of --frames, --tag or --all is required".to_string(),
                ));
            }
            let mut doc =
                crate::sprite_cli::load_sprite_sidecar(&sprite).map_err(|e| invalid_input(e.to_string()))?;
            let indices: Vec<usize> = if all {
                (0..doc.frames.len()).collect()
            } else if let Some(tag_name) = &tag {
                doc.tag_frames(tag_name).map_err(|e| invalid_input(e.to_string()))?
            } else {
                let spec = frames.as_deref().unwrap_or_default();
                parse_frame_selector(spec).map_err(invalid_input)?
            };
            let batch = batch_transform_op(&indices, transform);
            crate::sprite_cli::apply_batch_op(&mut doc, &batch)
                .map_err(|e| invalid_input(e.to_string()))?;
            crate::sprite_cli::save_sprite_sidecar(&doc, &sprite)
                .map_err(|e| invalid_input(e.to_string()))?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "sprite-batch",
                "op": op,
                "frames": indices.len(),
                "sprite_path": sprite.display().to_string(),
            })))
        }
        other => unreachable!("run_atlas_sprite_command received a command owned by another handler: {other:?}"),
    }
}

/// Thin dispatcher (TASK-279): routes each command to exactly
/// one group handler. Adding a command touches this table plus
/// its group handler (and the `Command`/`name()` tables); the
/// compiler rejects any variant missing from both matches.
/// Grouping by domain also keeps each dispatch frame small —
/// the Asset Factory commands were already split out for tokio
/// worker stacks (TASK-228) and `execute` runs dispatch on a
/// generously stacked thread.
fn run(cli: Cli, apply: &dyn ApplyCommandFn) -> Result<Outcome, CliError> {
    match cli.command {
        command @ (Command::Create { .. }
            | Command::Save { .. }
            | Command::Open { .. }
            | Command::Get { .. }
            | Command::List { .. }
            | Command::Capabilities) => run_scene_command(command),
        command @ (Command::EntityCreate { .. }
            | Command::EntityRename { .. }
            | Command::EntityDelete { .. }
            | Command::EntityGet { .. }
            | Command::EntityList { .. }
            | Command::EntityReparent { .. }
            | Command::SceneRename { .. }) => run_entity_command(command),
        command @ (Command::ComponentAdd { .. }
            | Command::ComponentRemove { .. }
            | Command::ComponentSetField { .. }
            | Command::ComponentSetFieldMultiple { .. }
            | Command::SchemasList { .. }) => run_component_command(command),
        command @ (Command::InstancePlace { .. }
            | Command::InstanceRemove { .. }
            | Command::AssetImport { .. }
            | Command::AssetCreate { .. }
            | Command::AssetList { .. }
            | Command::AssetOpen { .. }
            | Command::AssetAddEntity { .. }
            | Command::AssetPaintTile { .. }
            | Command::AssetEraseTile { .. }) => run_scene_asset_command(command),
        command @ (Command::LogicCreate { .. }
            | Command::LogicOpen { .. }
            | Command::LogicList { .. }
            | Command::LogicNodeTypes { .. }
            | Command::LogicValidate { .. }
            | Command::LogicAddNode { .. }
            | Command::LogicRemoveNode { .. }
            | Command::LogicSetNodeField { .. }
            | Command::LogicConnect { .. }
            | Command::LogicDisconnect { .. }
            | Command::LogicApply { .. }
            | Command::LogicBind { .. }
            | Command::LogicUnbind { .. }) => run_logic_command(command),
        command @ (Command::AnimClipUpsert { .. }
            | Command::AnimClipRemove { .. }
            | Command::AnimClipRename { .. }
            | Command::AnimClipList { .. }
            | Command::AnimMarkerAdd { .. }
            | Command::AnimMarkerRemove { .. }
            | Command::AnimAssign { .. }) => run_animation_command(command),
        command @ (Command::SelectionResolve { .. }
            | Command::SelectionAnnotate { .. }
            | Command::ChangeSetPreview { .. }
            | Command::ChangeSetApply { .. }
            | Command::ChangeSetReject { .. }
            | Command::DiscoveryQuery { .. }
            | Command::DiscoveryPlan { .. }) => run_proposal_command(command, apply),
        command @ (Command::GalleryList { .. }
            | Command::GalleryDescribe { .. }
            | Command::GalleryPreview { .. }
            | Command::GalleryInstantiate { .. }
            | Command::GalleryRemix { .. }
            | Command::PlaygroundRun { .. }
            | Command::PlaygroundSnapshot { .. }) => run_gallery_command(command, apply),
        command @ (Command::RigGet { .. }
            | Command::RigCreate { .. }
            | Command::RigSetBoneRotation { .. }
            | Command::RigSetBoneTranslation { .. }
            | Command::RigSetIkTarget { .. }
            | Command::RigSetVertexWeight { .. }
            | Command::RigSetActiveSkin { .. }
            | Command::RigGenerateWalkClip { .. }
            | Command::RigSetActiveClip { .. }
            | Command::RigEditClipRotationKey { .. }
            | Command::RigAddInstance { .. }
            | Command::RigSelectInstance { .. }
            | Command::RigSetInstanceBoneRotation { .. }) => run_rig_command(command),
        command @ (Command::KitInstall { .. }
            | Command::KitList { .. }
            | Command::KitUninstall { .. }
            | Command::GeneratorInstall { .. }
            | Command::GeneratorList { .. }
            | Command::GeneratorDescribe { .. }
            | Command::GeneratorUninstall { .. }
            | Command::DesignIndex { .. }
            | Command::DesignLens { .. }) => run_extension_command(command),
        command @ (Command::AssetProviderList { .. }
            | Command::AssetCandidateList { .. }
            | Command::AssetGenerate { .. }
            | Command::AssetApprove { .. }
            | Command::AssetReject { .. }
            | Command::AssetImportBatch { .. }) => run_asset_factory_command(command),
        command @ (Command::AtlasPack { .. }
            | Command::AtlasPackSet { .. }
            | Command::AtlasSplit { .. }
            | Command::IlluminatorPackSet { .. }
            | Command::SpriteExport { .. }
            | Command::SpriteImport { .. }
            | Command::SpriteBatch { .. }) => run_atlas_sprite_command(command),
    }
}

/// Parse a `--frames` selector: inclusive range `a-b` or comma
/// list `a,b,c` (whitespace tolerated, indices must parse).
fn parse_frame_selector(spec: &str) -> Result<Vec<usize>, String> {
    let spec = spec.trim();
    if spec.is_empty() {
        return Err("--frames must not be empty".to_string());
    }
    if let Some((a, b)) = spec.split_once('-') {
        let a: usize = a
            .trim()
            .parse()
            .map_err(|_| format!("invalid --frames range {spec:?}"))?;
        let b: usize = b
            .trim()
            .parse()
            .map_err(|_| format!("invalid --frames range {spec:?}"))?;
        if a > b {
            return Err(format!("invalid --frames range {spec:?}: start after end"));
        }
        return Ok((a..=b).collect());
    }
    spec.split(',')
        .map(|p| {
            p.trim()
                .parse::<usize>()
                .map_err(|_| format!("invalid --frames entry {p:?}"))
        })
        .collect()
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
