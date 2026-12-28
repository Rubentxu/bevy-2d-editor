//! Kit/generator installation and design-lens commands (TASK-182/215/232). Parsing (the `ExtensionCommand` subcommand
//! enum), its command-name mapping and its handler live
//! here together (TASK-703); the shared envelope/error/
//! exit-code contract stays in `super` (mod.rs).

use crate::design_lens::{
    DesignLensContext, DesignLensError, GddIndex, RefUniverse, builtin_design_lenses, builtin_lens,
    query_design_lens, rebuild_index_from_store,
};
use crate::extension::generator::read_installed_generators;
use crate::extension::generator::{
    GeneratorRegistry, PermissionGrants, describe_generator, install_generator_from_dir,
    list_generators, uninstall_generator,
};
use crate::extension::kit::{
    ensure_source_within_project, install_kit, list_kits, read_installed_kits, uninstall_kit,
};
use crate::ports::project_store::StoreError;
use crate::scene_service::SemanticError;
use crate::session::EditorSession;
use clap::Subcommand;
use editor_model::ports::ExtensionRegistryPort;
use serde_json::{Value, json};
use std::path::PathBuf;

use super::{CliError, Outcome, invalid_input, kit_session};

#[derive(Debug, Subcommand)]
pub(super) enum ExtensionCommand {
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
}

impl ExtensionCommand {
    pub(super) fn name(&self) -> &'static str {
        match self {
            ExtensionCommand::KitInstall { .. } => "kit-install",
            ExtensionCommand::KitList { .. } => "kit-list",
            ExtensionCommand::KitUninstall { .. } => "kit-uninstall",
            ExtensionCommand::GeneratorInstall { .. } => "generator-install",
            ExtensionCommand::GeneratorList { .. } => "generator-list",
            ExtensionCommand::GeneratorDescribe { .. } => "generator-describe",
            ExtensionCommand::GeneratorUninstall { .. } => "generator-uninstall",
            ExtensionCommand::DesignIndex { .. } => "design-index",
            ExtensionCommand::DesignLens { .. } => "design-lens",
        }
    }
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

/// Lock the session extension registry (kit/generator arms). A
/// poisoned lock is an environmental store failure (exit 6).
fn lock_extension_registry<'a>(
    registry: &'a std::sync::Mutex<dyn ExtensionRegistryPort + 'static>,
) -> Result<std::sync::MutexGuard<'a, dyn ExtensionRegistryPort + 'static>, CliError> {
    registry.lock().map_err(|_| {
        CliError::Semantic(SemanticError::Store(StoreError::Io(
            "extension registry lock poisoned".to_string(),
        )))
    })
}

/// Kit/generator installation and design-lens commands (TASK-182/215/232).
///
/// Group handler for the TASK-279 dispatch table in `run`: owns
/// exactly these variants; arm bodies are unchanged from the
/// former single `run` match (observable output is identical).
pub(super) fn run_extension_command(command: ExtensionCommand) -> Result<Outcome, CliError> {
    match command {
        ExtensionCommand::KitInstall { project_dir, from } => {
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
            let mut guard = lock_extension_registry(&registry)?;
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
        ExtensionCommand::KitList { project_dir } => {
            let session = kit_session(&project_dir)?;
            let registry = session.extension_registry();
            let mut guard = lock_extension_registry(&registry)?;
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
        ExtensionCommand::KitUninstall { project_dir, id } => {
            let session = kit_session(&project_dir)?;
            let registry = session.extension_registry();
            let mut guard = lock_extension_registry(&registry)?;
            uninstall_kit(session.store(), &mut *guard, &id)?;
            drop(guard);
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "kit-uninstall",
                "id": id,
            })))
        }
        ExtensionCommand::GeneratorInstall {
            project_dir,
            from,
            grant_network,
            grant_write_assets,
        } => {
            let session = kit_session(&project_dir)?;
            let source = ensure_source_within_project(&project_dir, &from)?;
            let registry = session.extension_registry();
            let mut guard = lock_extension_registry(&registry)?;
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
        ExtensionCommand::GeneratorList { project_dir } => {
            let session = kit_session(&project_dir)?;
            let registry = session.extension_registry();
            let mut guard = lock_extension_registry(&registry)?;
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
        ExtensionCommand::GeneratorDescribe { project_dir, id } => {
            let session = kit_session(&project_dir)?;
            let registry = session.extension_registry();
            let mut guard = lock_extension_registry(&registry)?;
            let mut generators = GeneratorRegistry::with_builtins();
            let described = describe_generator(session.store(), &mut generators, &mut *guard, &id)?;
            drop(guard);
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "generator-describe",
                "generator": serde_json::to_value(&described).expect("description serializes"),
            })))
        }
        ExtensionCommand::GeneratorUninstall { project_dir, id } => {
            let session = kit_session(&project_dir)?;
            let registry = session.extension_registry();
            let mut guard = lock_extension_registry(&registry)?;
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
        ExtensionCommand::DesignIndex { project_dir } => {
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
        ExtensionCommand::DesignLens {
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
    }
}
