//! Local composition gallery (TASK-255, proposal PG09).
//!
//! ## A derived view, never a parallel registry
//!
//! The gallery *discovers* compositions that already exist in
//! this repository — installable kits (C09, `kits/<id>`),
//! installable generators (C09, `kits/generators/<id>`) and
//! playable example scenes (`examples/composition-lab`) — and
//! presents each one as a manifest carrying what an author or
//! agent needs to use it without reading its sources first:
//! parameters (typed schema), license, recipe, preview facts
//! and the test that exercises it. A gallery manifest
//! (`<root>/gallery/<id>.gallery.json`) is a *view* over those
//! existing packages: it registers nothing, installs nothing
//! by itself, and is verified against the source package on
//! every resolution ([`resolve_entry`]) — a manifest whose
//! source moved, changed id/version, or lost its test file
//! resolves `false` with notes naming the drift, never as if
//! it still worked. Installing still goes through the C09
//! registries ([`install_kit_checked`](crate::design_lens::install_kit_checked),
//! [`install_generator_from_dir`]), conflict detection still
//! belongs to `design_lens` (TASK-232), remix provenance still
//! belongs to `editor_model::remix` (TASK-251), and discovery
//! queries stay `crate::discovery` (TASK-249). There is no
//! marketplace, no network surface and no second catalog: the
//! gallery root is a local directory (a repository checkout)
//! the caller authorizes explicitly.
//!
//! ## Each entry is four artifacts at once
//!
//! - an **editable composition**: instantiating a scene entry
//!   copies its `SceneDocument` into the project, where every
//!   authoring surface can edit it; instantiating a kit or
//!   generator entry installs the real C09 package;
//! - a **recipe**: [`GalleryManifest::recipe`] names the
//!   recipes / generator / Lab scenario the composition is
//!   built from, cross-checked against the source package;
//! - an **example command**: [`GalleryManifest::example`] is a
//!   runnable CLI/Rust invocation of the same core surfaces
//!   (TASK-629: renamed from the historical `sdk_example` key — the
//!   values were always CLI commands, never TypeScript SDK evidence;
//!   the old key still parses via serde alias for stored projects);
//! - a **test scenario**: [`GalleryManifest::test_ref`] names
//!   the committed test file and command that exercise the
//!   entry; resolution fails when that file is gone.
//!
//! ## Preview before instantiate (TASK-248 discipline)
//!
//! [`preview_gallery_entry`] is pure: it validates parameters
//! against the source schema (the generator validator of
//! TASK-215, reused verbatim), checks dependencies against
//! what the target project actually has installed, runs the
//! TASK-232 kit-conflict detection against the installed
//! kits, and checks scene target collisions — mutating
//! nothing. [`instantiate_gallery_entry`] re-runs that
//! preview and refuses with the named blockers *before* any
//! write when it is not ready, so a dependency conflict or a
//! kit conflict leaves the project byte-identical. This is
//! the preview/reject stance of TASK-248 applied to gallery
//! entries; applying the work itself stays with the C09
//! install paths and the store's canonical scene bytes.
//!
//! ## Remix
//!
//! [`remix_gallery_entry`] derives an independent copy of an
//! instantiated scene entry under a new identity, stamping
//! the TASK-251 provenance record ([`RemixProvenance`]) into
//! its extension bag: source identity and path, a SHA-256
//! fingerprint of the source document at remix time, the
//! source's declared license copied verbatim (never
//! invented), author, timestamp and reason. Scene documents
//! carry domain-string versions (`"0.1"`), so
//! `source_version` is the strict `u32` parse of that string
//! or `0` when it has no `u32` form — declared here rather
//! than silently reinterpreted. Linked-variant remix of
//! gallery scenes is **NOT_RUN**: entries instantiate as
//! documents, and a linked variant needs a catalog asset
//! (the TASK-251 `SceneAssetDocument` path), which example
//! scenes are not.
//!
//! ## Surfaces and NOT_RUN
//!
//! One core, reached through `SceneService::gallery_*`
//! (SDK), the `gallery-list` / `gallery-describe` /
//! `gallery-preview` / `gallery-instantiate` /
//! `gallery-remix` scene-CLI commands, and — through the
//! generic MCP dispatch over that same CLI core — the
//! `gallery.list` / `gallery.describe` / `gallery.preview` /
//! `gallery.instantiate` / `gallery.remix` MCP tools (the
//! TASK-249 pattern), so SDK, CLI and MCP answers are
//! identical by construction. Passports declare
//! `[Cli, Sdk, Mcp, CodeMode]`.
//!
//! **NOT_RUN**: remix on the browser lane, and kit/generator
//! instantiate from the panel (TASK-370 wired the read lane —
//! `scene_gallery_list` / `scene_gallery_describe` /
//! `scene_gallery_preview` in `editor-wasm` over
//! [`resolve_entry_from_source_bytes`]: manifests and source
//! packages arrive as bytes, so the source
//! identity/version/schema verdicts match native resolution
//! while the test-file and preview-artifact existence probes
//! and full `SceneDocument` validation are NOT_RUN there and
//! declared in the entry notes). Example-scene instantiate IS
//! wired on the browser lane since TASK-375: the panel proposes
//! a typed `CreateGallerySceneFile` ChangeSet op (destination +
//! exact document, fingerprint-guarded inverse) and the
//! Workbench approves it through the same processor/CAS path as
//! every other op. Kit/generator *installation* stays
//! native-only from the panel: installing them registers C09
//! packages in the extension/generator registries (conflict
//! detection, permission grants, native-entry dispatch),
//! session state a document ChangeSet cannot invert safely —
//! their install path remains [`instantiate_gallery_entry`]
//! here (CLI/SDK/MCP), and the panel declares that limit
//! instead of a fake button. TASK-785 adds the distinct
//! *generation* step for character kits: preview EXECUTES the
//! Rust blueprint generator and returns the recipe plus output
//! fingerprint, and the panel generates an origin-stamped
//! editable instance into the open document through the rig
//! bridge (`RigOp::InstantiateCharacterRecipe`) — a document
//! write with the usual undo envelope, not a registry install.
//! grant escalation at instantiate time (installs use
//! deny-all default grants; an entry whose package declares
//! permissions fails typed at install and is reported, not
//! silently granted), and linked-variant gallery remix
//! (above). Untrusted code execution is not engaged: native
//! generator entries are in-process implementors behind the
//! registry dispatch key (TASK-215 trust decision recorded
//! at install), sandbox entries keep the OpenSandbox lane
//! of the registry itself.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use editor_model::character_blueprint::{
    CHARACTER_GENERATOR_ID, CREATURE_GENERATOR_ID, CharacterRecipe, generate_character_blueprint,
};
use editor_model::remix::{
    LICENSE_EXTENSION_KEY, REMIX_PROVENANCE_KEY, RemixKind, RemixProvenance, fingerprint_json,
};
use editor_model::rig_templates::RigTemplateKind;
use editor_protocol::lenses::{DEFAULT_LENS_LIMIT, MAX_LENS_LIMIT};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::design_lens::{ComposeError, find_kit_conflicts, install_kit_checked};
use crate::extension::ExtensionRegistry;
use crate::extension::generator::rig_templates::parse_rig_template_params;
use crate::extension::generator::{
    GeneratorError, GeneratorRegistry, parse_generator_manifest, read_installed_generators,
    validate_and_apply_defaults,
};
// `install_generator_from_dir` is native-only (local package
// directories); its only gallery call site sits under the same
// gate (TASK-269: unblocks the wasm32 build, which imported it
// ungated and failed E0432 against the stale bindings).
#[cfg(not(target_arch = "wasm32"))]
use crate::extension::generator::install_generator_from_dir;
use crate::extension::kit::{
    KitDependency, KitError, KitManifest, parse_kit_manifest, read_installed_kits, validate_id,
};
use crate::ports::project_store::{ProjectStore, StoreError};

/// Gallery-manifest format version understood by this host.
pub const SUPPORTED_GALLERY_FORMAT_VERSION: u32 = 1;

/// What kind of existing package a gallery entry presents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GalleryKind {
    /// An installable C09 kit (`kit.json` package).
    Kit,
    /// An installable C09 generator (`generator.json` package).
    Generator,
    /// A committed example scene document (editable composition).
    ExampleScene,
}

impl GalleryKind {
    /// Stable wire name of the kind.
    pub fn as_str(self) -> &'static str {
        match self {
            GalleryKind::Kit => "kit",
            GalleryKind::Generator => "generator",
            GalleryKind::ExampleScene => "example_scene",
        }
    }
}

/// Pointer from a gallery manifest to the existing package it
/// presents. The path is relative to the gallery root and may
/// never escape it; `expected_id` is the identity the source
/// package must still declare at resolution time (kit id,
/// generator id, or scene id).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GallerySource {
    /// Root-relative package path (`kits/platformer`,
    /// `examples/composition-lab/scenes/composition-lab.scene.json`).
    pub path: String,
    /// Identity the source must declare (`kit.platformer`,
    /// `gen.character.creature`, `composition-lab`).
    pub expected_id: String,
}

/// The recipe(s) a composition is built from, as declared by
/// the gallery manifest and cross-checked at resolution:
/// kit entries name the recipes the kit reuses, generator
/// entries name the generator id whose C02 recipe executes,
/// scene entries name the Lab scenario scripts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GalleryRecipeRef {
    /// Recipe family: `kit_recipes`, `generator` or
    /// `lab_scenario`.
    pub kind: String,
    /// Recipe / scenario names, verbatim from the source.
    #[serde(default)]
    pub ids: Vec<String>,
}

/// Preview material carried by the manifest: a one-paragraph
/// summary plus repo-relative artifact paths (scene exports,
/// scripts, package docs) a consumer can open. Derived facts
/// (entity counts, package contents) are computed at
/// resolution and appended, never hand-copied here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GalleryPreviewSpec {
    /// Human/agent summary of what the composition does.
    pub summary: String,
    /// Root-relative supporting artifacts, when any.
    #[serde(default)]
    pub artifacts: Vec<String>,
}

/// The committed test that exercises the entry: the same
/// entry doubles as a test scenario, and resolution fails
/// when the named file no longer exists under the root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GalleryTestRef {
    /// Root-relative test file (`crates/.../tests/gallery.rs`).
    pub file: String,
    /// Test name(s) inside the file, for navigation.
    pub name: String,
    /// The exact command that runs the focal test.
    pub command: String,
}

/// One gallery manifest (`<root>/gallery/<id>.gallery.json`):
/// a view over an existing kit, generator or example scene,
/// carrying parameters, license, recipe, preview and test
/// reference. Serialized plainly so the shipped manifests are
/// reviewable data, like design-lens definitions (TASK-232).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GalleryManifest {
    /// Manifest format version (see
    /// [`SUPPORTED_GALLERY_FORMAT_VERSION`]).
    pub format_version: u32,
    /// Gallery entry id (`gallery.platformer-kit`). This is
    /// the gallery's own name for the composition; the
    /// package identity stays in [`Self::source`].
    pub id: String,
    /// Human-readable title.
    pub title: String,
    /// One-paragraph description.
    #[serde(default)]
    pub description: String,
    /// Source package kind.
    pub kind: GalleryKind,
    /// Entry version. For kit/generator entries it must match
    /// the source package version at resolution; scene entries
    /// version the gallery presentation independently.
    pub version: String,
    /// Declared license of the composition, verbatim, or
    /// `None` when the source declares none — never invented
    /// (the TASK-251 rule). Shipped entries record the
    /// repository's dual `MIT OR Apache-2.0` licensing, whose
    /// texts live at the root; package manifests that declare
    /// a license of their own win when present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    /// Existing package this entry presents.
    pub source: GallerySource,
    /// Typed parameter schema (the generator subset of TASK-215:
    /// object with declared properties/defaults/bounds). For
    /// generator entries it must equal the source schema at
    /// resolution — on drift the source schema wins and the
    /// drift is named in the entry notes. Kit/scene entries
    /// declare `{}` (no parameters) unless they accept any.
    #[serde(default)]
    pub parameters_schema: Value,
    /// Extra dependencies the gallery entry itself requires on
    /// top of the source package's own (checked at preview in
    /// addition to them).
    #[serde(default)]
    pub dependencies: Vec<KitDependency>,
    /// Recipe(s) the composition is built from.
    pub recipe: GalleryRecipeRef,
    /// Preview summary and artifacts.
    pub preview: GalleryPreviewSpec,
    /// Committed test exercising the entry.
    pub test_ref: GalleryTestRef,
    /// Runnable example command (CLI or Rust consumer) using the
    /// same core. Historical key `sdk_example` still parses
    /// (TASK-629 rename; values were never TypeScript SDK calls).
    #[serde(default, alias = "sdk_example")]
    pub example: String,
    /// Store path a scene entry instantiates to by default
    /// (`scenes/composition-lab.scene.json`); required for
    /// scene entries unless the caller passes a target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_target_path: Option<String>,
    /// Discovery tags.
    #[serde(default)]
    pub tags: Vec<String>,
}

/// Gallery failures. Blocked previews are
/// [`GalleryError::Blocked`], never a panic, and every
/// failure path leaves the target project untouched: preview
/// writes nothing, and instantiate validates fully before
/// its first write.
#[derive(Debug, thiserror::Error)]
pub enum GalleryError {
    /// No gallery entry (or gallery directory) with that
    /// identity under the root.
    #[error("gallery entry not found: {0}")]
    NotFound(String),
    /// Malformed manifest or request (bad path, unsupported
    /// format version, invalid parameters, wrong kind…).
    #[error("invalid gallery input: {0}")]
    Invalid(String),
    /// Preview is not ready; instantiate/refuse names every
    /// blocker. Nothing was written.
    #[error("gallery preview blocked: {0:?}")]
    Blocked(Vec<String>),
    /// The underlying project store failed.
    #[error("gallery store error: {0}")]
    Store(StoreError),
    /// The C09 kit registry rejected the install.
    #[error("gallery kit install failed: {0}")]
    Kit(#[from] KitError),
    /// The C09 generator registry rejected the install.
    #[error("gallery generator install failed: {0}")]
    Generator(#[from] GeneratorError),
    /// Kit composition conflict (TASK-232) at install time.
    #[error("gallery kit composition failed: {0}")]
    Compose(#[from] ComposeError),
}

impl From<StoreError> for GalleryError {
    fn from(error: StoreError) -> Self {
        GalleryError::Store(error)
    }
}

fn is_root_relative(path: &str) -> bool {
    !path.is_empty()
        && !Path::new(path).is_absolute()
        && Path::new(path)
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

impl GalleryManifest {
    /// Structural validation of the manifest data itself.
    /// Whether the *source* still matches is resolution's
    /// job ([`resolve_entry`]); this checks only that the
    /// manifest is well-formed enough to resolve.
    pub fn validate(&self) -> Result<(), GalleryError> {
        if self.format_version != SUPPORTED_GALLERY_FORMAT_VERSION {
            return Err(GalleryError::Invalid(format!(
                "gallery manifest '{}' has format_version {} (supported: {})",
                self.id, self.format_version, SUPPORTED_GALLERY_FORMAT_VERSION
            )));
        }
        validate_id(&self.id)
            .map_err(|e| GalleryError::Invalid(format!("gallery id '{}': {e}", self.id)))?;
        if self.title.trim().is_empty() {
            return Err(GalleryError::Invalid(format!(
                "gallery manifest '{}' has an empty title",
                self.id
            )));
        }
        if self.version.trim().is_empty() {
            return Err(GalleryError::Invalid(format!(
                "gallery manifest '{}' has an empty version",
                self.id
            )));
        }
        if let Some(license) = &self.license
            && (license.trim().is_empty() || license.len() > 80 || license.contains('\n'))
        {
            return Err(GalleryError::Invalid(format!(
                "gallery manifest '{}' license must be a short one-line declaration or absent",
                self.id
            )));
        }
        if !is_root_relative(&self.source.path) {
            return Err(GalleryError::Invalid(format!(
                "gallery manifest '{}' source path '{}' must be root-relative without '..'",
                self.id, self.source.path
            )));
        }
        if self.source.expected_id.trim().is_empty() {
            return Err(GalleryError::Invalid(format!(
                "gallery manifest '{}' source expected_id must be non-empty",
                self.id
            )));
        }
        if !self.parameters_schema.is_object() {
            return Err(GalleryError::Invalid(format!(
                "gallery manifest '{}' parameters_schema must be a JSON object",
                self.id
            )));
        }
        if self.recipe.kind.trim().is_empty() {
            return Err(GalleryError::Invalid(format!(
                "gallery manifest '{}' recipe kind must be non-empty",
                self.id
            )));
        }
        if !is_root_relative(&self.test_ref.file) {
            return Err(GalleryError::Invalid(format!(
                "gallery manifest '{}' test_ref.file must be root-relative without '..'",
                self.id
            )));
        }
        if let Some(target) = &self.default_target_path
            && !is_root_relative(target)
        {
            return Err(GalleryError::Invalid(format!(
                "gallery manifest '{}' default_target_path must be a store-relative path",
                self.id
            )));
        }
        Ok(())
    }
}

/// Parse one gallery manifest's bytes.
pub fn parse_gallery_manifest(bytes: &[u8]) -> Result<GalleryManifest, GalleryError> {
    let manifest: GalleryManifest = serde_json::from_slice(bytes)
        .map_err(|e| GalleryError::Invalid(format!("not a valid gallery manifest: {e}")))?;
    manifest.validate()?;
    Ok(manifest)
}

/// Load every `<root>/gallery/*.gallery.json` manifest,
/// sorted by file name. A missing gallery directory is a
/// typed [`GalleryError::NotFound`] naming the expected
/// path; duplicate entry ids fail naming both files. Loads
/// data only — whether each entry still resolves against
/// its source is [`resolve_entry`]'s verdict.
#[cfg(not(target_arch = "wasm32"))]
pub fn load_gallery_manifests(root: &Path) -> Result<Vec<GalleryManifest>, GalleryError> {
    let dir = root.join("gallery");
    let read_dir = std::fs::read_dir(&dir).map_err(|e| {
        GalleryError::NotFound(format!(
            "gallery directory '{}' is not readable: {e} (expected <root>/gallery/*.gallery.json)",
            dir.display()
        ))
    })?;
    let mut files: Vec<PathBuf> = Vec::new();
    for entry in read_dir {
        let entry = entry.map_err(|e| {
            GalleryError::Invalid(format!("cannot read gallery directory entry: {e}"))
        })?;
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "json")
            && path
                .file_name()
                .is_some_and(|name| name.to_string_lossy().ends_with(".gallery.json"))
        {
            files.push(path);
        }
    }
    files.sort();
    let mut manifests: Vec<GalleryManifest> = Vec::new();
    let mut seen: BTreeMap<String, PathBuf> = BTreeMap::new();
    for file in files {
        let bytes = std::fs::read(&file).map_err(|e| {
            GalleryError::Invalid(format!(
                "cannot read gallery manifest '{}': {e}",
                file.display()
            ))
        })?;
        let manifest = parse_gallery_manifest(&bytes).map_err(|e| {
            GalleryError::Invalid(format!("gallery manifest '{}': {e}", file.display()))
        })?;
        if let Some(previous) = seen.insert(manifest.id.clone(), file.clone()) {
            return Err(GalleryError::Invalid(format!(
                "duplicate gallery entry id '{}' in '{}' and '{}'",
                manifest.id,
                previous.display(),
                file.display()
            )));
        }
        manifests.push(manifest);
    }
    manifests.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(manifests)
}

/// One manifest resolved against its live source package:
/// the manifest verbatim plus facts derived from the source
/// right now (package contents, scene entities, the source
/// parameter schema and dependencies). `resolves` is true
/// only when the source exists, still declares the expected
/// identity (and version, for kit/generator entries), and
/// the entry's test file exists. Drift is reported in
/// `notes`, never hidden.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GalleryEntry {
    /// The manifest as loaded.
    pub manifest: GalleryManifest,
    /// Verified against the live source during resolution.
    pub resolves: bool,
    /// Source package version observed, when the source
    /// parsed (`None` for scene entries and broken sources).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_version: Option<String>,
    /// Parameter schema observed in the source package
    /// (generator entries); preview validates against this,
    /// not the manifest copy, so drift cannot smuggle
    /// parameters past the real schema.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_parameters_schema: Option<Value>,
    /// Dependencies observed in the source package (kit and
    /// generator manifests); preview checks these in
    /// addition to the manifest's own.
    #[serde(default)]
    pub source_dependencies: Vec<KitDependency>,
    /// Derived preview facts (counts and names from the
    /// source, computed now — not copied from the manifest).
    #[serde(default)]
    pub derived_facts: Vec<String>,
    /// Drift and limit notes (`NOT_RUN` sources, mismatches).
    #[serde(default)]
    pub notes: Vec<String>,
}

/// Resolve one manifest against the packages under `root`.
/// Pure read: parses the source package the manifest names
/// and compares identities/versions. A source that cannot
/// be read or parsed yields `resolves: false` with the
/// reason in `notes` — resolution itself never fails.
#[cfg(not(target_arch = "wasm32"))]
pub fn resolve_entry(root: &Path, manifest: &GalleryManifest) -> GalleryEntry {
    let mut entry = GalleryEntry {
        manifest: manifest.clone(),
        resolves: false,
        source_version: None,
        source_parameters_schema: None,
        source_dependencies: Vec::new(),
        derived_facts: Vec::new(),
        notes: Vec::new(),
    };
    let source_path = root.join(&manifest.source.path);
    let mut source_ok = false;
    match manifest.kind {
        GalleryKind::Kit => {
            let manifest_path = source_path.join("kit.json");
            match std::fs::read(&manifest_path)
                .map_err(|e| e.to_string())
                .and_then(|bytes| parse_kit_manifest(&bytes).map_err(|e| e.to_string()))
            {
                Ok(kit) => {
                    entry.source_version = Some(kit.version.clone());
                    entry.source_dependencies = kit.dependencies.clone();
                    entry.derived_facts.push(format!(
                        "kit {} v{}: {} functions, {} recipes, {} assets",
                        kit.id,
                        kit.version,
                        kit.content.functions.len(),
                        kit.content.recipes.len(),
                        kit.content.assets.len()
                    ));
                    if kit.id != manifest.source.expected_id {
                        entry.notes.push(format!(
                            "source kit id '{}' does not match expected '{}'",
                            kit.id, manifest.source.expected_id
                        ));
                    } else if kit.version != manifest.version {
                        entry.notes.push(format!(
                            "source kit version '{}' does not match gallery version '{}'",
                            kit.version, manifest.version
                        ));
                    } else if !manifest.recipe.ids.is_empty()
                        && manifest
                            .recipe
                            .ids
                            .iter()
                            .any(|r| !kit.content.recipes.contains(r))
                    {
                        entry.notes.push(format!(
                            "declared recipes {:?} are not all reused by kit '{}' {:?}",
                            manifest.recipe.ids, kit.id, kit.content.recipes
                        ));
                    } else {
                        source_ok = true;
                    }
                }
                Err(reason) => entry.notes.push(format!(
                    "kit source '{}' does not resolve: {reason}",
                    manifest_path.display()
                )),
            }
        }
        GalleryKind::Generator => {
            let manifest_path = source_path.join("generator.json");
            match std::fs::read(&manifest_path)
                .map_err(|e| e.to_string())
                .and_then(|bytes| parse_generator_manifest(&bytes).map_err(|e| e.to_string()))
            {
                Ok(generator) => {
                    entry.source_version = Some(generator.version.clone());
                    entry.source_dependencies = generator.dependencies.clone();
                    entry.source_parameters_schema = Some(generator.parameters_schema.clone());
                    entry.derived_facts.push(format!(
                        "generator {} v{} ({:?}, entry '{}', seed_sensitive={})",
                        generator.id,
                        generator.version,
                        generator.class,
                        generator.entry,
                        generator.seed_sensitive
                    ));
                    if generator.id != manifest.source.expected_id {
                        entry.notes.push(format!(
                            "source generator id '{}' does not match expected '{}'",
                            generator.id, manifest.source.expected_id
                        ));
                    } else if generator.version != manifest.version {
                        entry.notes.push(format!(
                            "source generator version '{}' does not match gallery version '{}'",
                            generator.version, manifest.version
                        ));
                    } else {
                        source_ok = true;
                        if manifest.parameters_schema != generator.parameters_schema {
                            entry.notes.push(
                                "parameters_schema drift between gallery manifest and \
                                 generator.json; the source schema wins at preview"
                                    .to_string(),
                            );
                        }
                    }
                }
                Err(reason) => entry.notes.push(format!(
                    "generator source '{}' does not resolve: {reason}",
                    manifest_path.display()
                )),
            }
        }
        GalleryKind::ExampleScene => {
            match std::fs::read(&source_path)
                .map_err(|e| e.to_string())
                .and_then(|bytes| {
                    crate::scene_service::parse_scene_document(&bytes).map_err(|e| e.to_string())
                }) {
                Ok(doc) => {
                    let names: Vec<&str> = doc.entities.iter().map(|e| e.name.as_str()).collect();
                    entry.derived_facts.push(format!(
                        "scene '{}' ({} entities: {})",
                        doc.scene_id,
                        doc.entities.len(),
                        names.join(", ")
                    ));
                    if doc.scene_id != manifest.source.expected_id {
                        entry.notes.push(format!(
                            "source scene id '{}' does not match expected '{}'",
                            doc.scene_id, manifest.source.expected_id
                        ));
                    } else {
                        source_ok = true;
                    }
                }
                Err(reason) => entry.notes.push(format!(
                    "scene source '{}' does not resolve: {reason}",
                    source_path.display()
                )),
            }
        }
    }
    // The test claim is part of resolution: an entry whose
    // test file vanished does not resolve, however good its
    // source still looks.
    let test_path = root.join(&manifest.test_ref.file);
    let test_ok = test_path.is_file();
    if !test_ok {
        entry.notes.push(format!(
            "test_ref file '{}' does not exist under the gallery root",
            test_path.display()
        ));
    }
    for artifact in &manifest.preview.artifacts {
        if !root.join(artifact).exists() {
            entry.notes.push(format!(
                "preview artifact '{artifact}' does not exist under the gallery root"
            ));
        }
    }
    entry.resolves = source_ok && test_ok;
    entry
}

/// Parse many gallery manifests from JSON values (the WASM
/// bridge lane, TASK-370): each value is parsed and validated
/// exactly like [`parse_gallery_manifest`], duplicate entry
/// ids fail naming both positions, and the result is sorted
/// by entry id like [`load_gallery_manifests`].
pub fn parse_gallery_manifest_values(
    values: &[Value],
) -> Result<Vec<GalleryManifest>, GalleryError> {
    let mut manifests: Vec<GalleryManifest> = Vec::with_capacity(values.len());
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for (index, value) in values.iter().enumerate() {
        let manifest: GalleryManifest = serde_json::from_value(value.clone()).map_err(|e| {
            GalleryError::Invalid(format!(
                "manifests[{index}] is not a valid gallery manifest: {e}"
            ))
        })?;
        manifest
            .validate()
            .map_err(|e| GalleryError::Invalid(format!("manifests[{index}]: {e}")))?;
        if let Some(previous) = seen.insert(manifest.id.clone(), index) {
            return Err(GalleryError::Invalid(format!(
                "duplicate gallery entry id '{}' in manifests[{previous}] and manifests[{index}]",
                manifest.id
            )));
        }
        manifests.push(manifest);
    }
    manifests.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(manifests)
}

/// Resolve one manifest against source-package *bytes* (the
/// browser lane, TASK-370; twin of [`resolve_entry`], which
/// stays the authoritative native path over a filesystem
/// root). Kit and generator sources go through the same
/// parsers and identity/version/recipe checks as native
/// resolution; `source_bytes: None` means the caller could
/// not supply the package (probe NOT_RUN, declared in
/// `notes`, `resolves: false`).
///
/// Declared lane differences, each named in `notes` instead
/// of hidden: scene entries read `scene_id`/entity names
/// from JSON only (full `SceneDocument` validation is
/// NOT_RUN here); `test_file_exists: None` skips the
/// test-file probe without blocking `resolves` (`Some(false)`
/// blocks, exactly like native); preview-artifact existence
/// is never probed on this lane.
pub fn resolve_entry_from_source_bytes(
    manifest: &GalleryManifest,
    source_bytes: Option<&[u8]>,
    test_file_exists: Option<bool>,
) -> GalleryEntry {
    let mut entry = GalleryEntry {
        manifest: manifest.clone(),
        resolves: false,
        source_version: None,
        source_parameters_schema: None,
        source_dependencies: Vec::new(),
        derived_facts: Vec::new(),
        notes: Vec::new(),
    };
    let mut source_ok = false;
    match manifest.kind {
        GalleryKind::Kit => {
            let source_label = format!("{}/kit.json", manifest.source.path);
            match source_bytes {
                None => entry.notes.push(format!(
                    "kit source '{source_label}' was not probed (no source bytes supplied)"
                )),
                Some(bytes) => match parse_kit_manifest(bytes).map_err(|e| e.to_string()) {
                    Ok(kit) => {
                        entry.source_version = Some(kit.version.clone());
                        entry.source_dependencies = kit.dependencies.clone();
                        entry.derived_facts.push(format!(
                            "kit {} v{}: {} functions, {} recipes, {} assets",
                            kit.id,
                            kit.version,
                            kit.content.functions.len(),
                            kit.content.recipes.len(),
                            kit.content.assets.len()
                        ));
                        if kit.id != manifest.source.expected_id {
                            entry.notes.push(format!(
                                "source kit id '{}' does not match expected '{}'",
                                kit.id, manifest.source.expected_id
                            ));
                        } else if kit.version != manifest.version {
                            entry.notes.push(format!(
                                "source kit version '{}' does not match gallery version '{}'",
                                kit.version, manifest.version
                            ));
                        } else if !manifest.recipe.ids.is_empty()
                            && manifest
                                .recipe
                                .ids
                                .iter()
                                .any(|r| !kit.content.recipes.contains(r))
                        {
                            entry.notes.push(format!(
                                "declared recipes {:?} are not all reused by kit '{}' {:?}",
                                manifest.recipe.ids, kit.id, kit.content.recipes
                            ));
                        } else {
                            source_ok = true;
                        }
                    }
                    Err(reason) => entry.notes.push(format!(
                        "kit source '{source_label}' does not resolve: {reason}"
                    )),
                },
            }
        }
        GalleryKind::Generator => {
            let source_label = format!("{}/generator.json", manifest.source.path);
            match source_bytes {
                None => entry.notes.push(format!(
                    "generator source '{source_label}' was not probed (no source bytes supplied)"
                )),
                Some(bytes) => match parse_generator_manifest(bytes).map_err(|e| e.to_string()) {
                    Ok(generator) => {
                        entry.source_version = Some(generator.version.clone());
                        entry.source_dependencies = generator.dependencies.clone();
                        entry.source_parameters_schema = Some(generator.parameters_schema.clone());
                        entry.derived_facts.push(format!(
                            "generator {} v{} ({:?}, entry '{}', seed_sensitive={})",
                            generator.id,
                            generator.version,
                            generator.class,
                            generator.entry,
                            generator.seed_sensitive
                        ));
                        if generator.id != manifest.source.expected_id {
                            entry.notes.push(format!(
                                "source generator id '{}' does not match expected '{}'",
                                generator.id, manifest.source.expected_id
                            ));
                        } else if generator.version != manifest.version {
                            entry.notes.push(format!(
                                "source generator version '{}' does not match gallery version '{}'",
                                generator.version, manifest.version
                            ));
                        } else {
                            source_ok = true;
                            if manifest.parameters_schema != generator.parameters_schema {
                                entry.notes.push(
                                    "parameters_schema drift between gallery manifest and \
                                         generator.json; the source schema wins at preview"
                                        .to_string(),
                                );
                            }
                        }
                    }
                    Err(reason) => entry.notes.push(format!(
                        "generator source '{source_label}' does not resolve: {reason}"
                    )),
                },
            }
        }
        GalleryKind::ExampleScene => match source_bytes {
            None => entry.notes.push(format!(
                "scene source '{}' was not probed (no source bytes supplied)",
                manifest.source.path
            )),
            Some(bytes) => {
                match serde_json::from_slice::<Value>(bytes).map_err(|e| e.to_string()) {
                    Ok(doc) => {
                        let scene_id = doc
                            .get("scene_id")
                            .and_then(Value::as_str)
                            .unwrap_or_default();
                        let names: Vec<String> = doc
                            .get("entities")
                            .and_then(Value::as_array)
                            .map(|entities| {
                                entities
                                    .iter()
                                    .map(|entity| {
                                        entity
                                            .get("name")
                                            .and_then(Value::as_str)
                                            .unwrap_or_default()
                                            .to_string()
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        entry.derived_facts.push(format!(
                            "scene '{}' ({} entities: {})",
                            scene_id,
                            names.len(),
                            names.join(", ")
                        ));
                        if scene_id != manifest.source.expected_id {
                            entry.notes.push(format!(
                                "source scene id '{}' does not match expected '{}'",
                                scene_id, manifest.source.expected_id
                            ));
                        } else {
                            source_ok = true;
                        }
                        entry.notes.push(
                            "scene document structure was not validated on this path \
                             (scene_id/entities read from JSON; native resolution \
                             parses the full SceneDocument)"
                                .to_string(),
                        );
                    }
                    Err(reason) => entry.notes.push(format!(
                        "scene source '{}' does not resolve: {reason}",
                        manifest.source.path
                    )),
                }
            }
        },
    }
    // The test claim is part of native resolution; on this
    // lane it blocks only when the caller actually probed it.
    match test_file_exists {
        Some(true) => {}
        Some(false) => entry.notes.push(format!(
            "test_ref file '{}' does not exist under the gallery root",
            manifest.test_ref.file
        )),
        None => entry.notes.push(format!(
            "test_ref existence was not probed on this path (NOT_RUN): '{}'",
            manifest.test_ref.file
        )),
    }
    if !manifest.preview.artifacts.is_empty() {
        entry.notes.push(format!(
            "preview artifacts were not probed on this path (NOT_RUN): {}",
            manifest.preview.artifacts.join(", ")
        ));
    }
    entry.resolves = source_ok && test_file_exists.unwrap_or(true);
    entry
}

/// Resolve every manifest from per-entry source bytes keyed
/// by gallery entry id (missing key = source not probed).
/// Test-file existence is not probed on this lane
/// (`resolve_entry_from_source_bytes` with `None`).
pub fn resolve_gallery_entries_from_bytes(
    manifests: &[GalleryManifest],
    sources: &BTreeMap<String, Vec<u8>>,
) -> Vec<GalleryEntry> {
    manifests
        .iter()
        .map(|manifest| {
            resolve_entry_from_source_bytes(
                manifest,
                sources.get(&manifest.id).map(|bytes| bytes.as_slice()),
                None,
            )
        })
        .collect()
}

/// Selective gallery query: substring over id/title/tags and
/// an optional kind filter, paginated like discovery
/// (offset/limit clamped to the lens bounds).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GalleryQuery {
    /// Case-insensitive substring over entry id, title and
    /// tags.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_contains: Option<String>,
    /// Only entries of this kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<GalleryKind>,
    /// Zero-based offset.
    #[serde(default)]
    pub offset: usize,
    /// Page size; `0` means the discovery default, clamped
    /// to the discovery maximum.
    #[serde(default)]
    pub limit: usize,
}

impl GalleryQuery {
    /// Effective (clamped) page size, discovery-style.
    pub fn effective_limit(&self) -> usize {
        if self.limit == 0 {
            DEFAULT_LENS_LIMIT
        } else {
            self.limit.min(MAX_LENS_LIMIT)
        }
    }

    fn matches(&self, manifest: &GalleryManifest) -> bool {
        if let Some(kind) = &self.kind
            && manifest.kind != *kind
        {
            return false;
        }
        if let Some(needle) = &self.name_contains {
            let needle = needle.to_lowercase();
            let haystacks = [
                manifest.id.to_lowercase(),
                manifest.title.to_lowercase(),
                manifest.tags.join(" ").to_lowercase(),
            ];
            if !haystacks.iter().any(|h| h.contains(&needle)) {
                return false;
            }
        }
        true
    }
}

/// Lightweight listing row: identity and resolution state
/// without the full manifest body.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GallerySummary {
    /// Gallery entry id.
    pub id: String,
    /// Human-readable title.
    pub title: String,
    /// Source package kind.
    pub kind: GalleryKind,
    /// Gallery entry version.
    pub version: String,
    /// Declared license, verbatim, when any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    /// Verified against its live source at listing time.
    pub resolves: bool,
}

/// Result of one gallery listing: a bounded page plus the
/// total and honest notes (broken entries are listed with
/// `resolves: false` and counted, never hidden).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GalleryListResult {
    /// Matching entries before pagination.
    pub total: usize,
    /// The requested page.
    pub entries: Vec<GallerySummary>,
    /// Offset of the next page, when more remain.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_offset: Option<usize>,
    /// Limits and exclusions declared instead of hidden.
    pub notes: Vec<String>,
}

/// Filter and paginate resolved entries. Pure over the
/// borrowed slice; ordering is the manifests' id order.
pub fn list_gallery(entries: &[GalleryEntry], query: &GalleryQuery) -> GalleryListResult {
    let matched: Vec<&GalleryEntry> = entries
        .iter()
        .filter(|entry| query.matches(&entry.manifest))
        .collect();
    let total = matched.len();
    let limit = query.effective_limit();
    let start = query.offset.min(total);
    let end = start.saturating_add(limit).min(total);
    let mut notes = Vec::new();
    let unresolved = matched.iter().filter(|e| !e.resolves).count();
    if unresolved > 0 {
        notes.push(format!(
            "{unresolved} listed entr{} do not resolve against their source (see describe)",
            if unresolved == 1 { "y" } else { "ies" }
        ));
    }
    GalleryListResult {
        total,
        entries: matched[start..end]
            .iter()
            .map(|entry| GallerySummary {
                id: entry.manifest.id.clone(),
                title: entry.manifest.title.clone(),
                kind: entry.manifest.kind,
                version: entry.manifest.version.clone(),
                license: entry.manifest.license.clone(),
                resolves: entry.resolves,
            })
            .collect(),
        next_offset: if end < total { Some(end) } else { None },
        notes,
    }
}

/// Find one entry by gallery id among loaded manifests,
/// resolving it against the root. Unknown ids fail typed,
/// naming the available entries.
#[cfg(not(target_arch = "wasm32"))]
pub fn describe_gallery_entry(
    root: &Path,
    manifests: &[GalleryManifest],
    id: &str,
) -> Result<GalleryEntry, GalleryError> {
    match manifests.iter().find(|m| m.id == id) {
        Some(manifest) => Ok(resolve_entry(root, manifest)),
        None => {
            let available: Vec<&str> = manifests.iter().map(|m| m.id.as_str()).collect();
            Err(GalleryError::NotFound(format!(
                "gallery entry '{id}' not found; available: {}",
                available.join(", ")
            )))
        }
    }
}

/// Parameters for one preview/instantiate attempt. `params`
/// absent means the empty object (schema defaults apply);
/// `seed` is mandatory for generator entries (TASK-215
/// execution is seed-mandatory) and ignored — with a note —
/// for the other kinds.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GalleryPreviewRequest {
    /// Parameter object to validate against the schema.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
    /// Execution seed (generator entries).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u64>,
    /// Store target path (scene entries; falls back to the
    /// manifest default).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_path: Option<String>,
}

/// Outcome of previewing one entry against one project's
/// current state. Pure data: previewing writes nothing —
/// `ready` gates [`instantiate_gallery_entry`], which
/// re-runs this same check before its first write.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GalleryPreview {
    /// Gallery entry id that was previewed.
    pub entry_id: String,
    /// Whether instantiation would proceed right now.
    pub ready: bool,
    /// Every reason it would not, naming the dependency,
    /// conflict or drift that blocks it.
    pub blockers: Vec<String>,
    /// What instantiation will do, one line per effect.
    pub planned_effects: Vec<String>,
    /// Parameters after schema defaults/validation (the
    /// caller's object when validation failed).
    pub effective_parameters: Value,
    /// Seed that would be used, when any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u64>,
    /// Resolved scene target path, when applicable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_path: Option<String>,
    /// Character blueprint execution facts (TASK-785): present
    /// only for ready character-generator previews, where the
    /// preview actually ran the Rust blueprint generator (pure,
    /// writes nothing) and carries the exact
    /// [`CharacterRecipe`] the generate step must forward.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub character_preview: Option<CharacterPreviewInfo>,
    /// Limits and drift declared instead of hidden.
    pub notes: Vec<String>,
}

/// Executed character-blueprint facts for one ready generator
/// preview (TASK-785): the high-level recipe plus derived counts
/// from the generated candidate and its verifiable output
/// fingerprint (canonical-JSON SHA-256 of the standalone
/// blueprint state — regenerating the recipe must reproduce it).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CharacterPreviewInfo {
    /// The one high-level recipe (installed kit + version,
    /// template, effective parameters, seed, gallery entry).
    /// Forwarded unchanged into
    /// `RigOp::InstantiateCharacterRecipe`.
    pub recipe: CharacterRecipe,
    /// Template slug (`biped` / `quadruped`).
    pub template: String,
    /// Skeleton bone count of the generated candidate.
    pub bones: usize,
    /// Appearance slot count of the generated candidate.
    pub slots: usize,
    /// Skin ids carried by the generated slot rig.
    pub skins: Vec<String>,
    /// Baked clip names on the generated instance.
    pub clips: Vec<String>,
    /// Composed physics colliders bound to the candidate bones.
    pub colliders: usize,
    /// Seeded palette index the generator chose.
    pub palette_index: usize,
    /// `rig_revision` of the standalone generated candidate.
    pub output_fingerprint: String,
}

/// Template a character generator kit provides, by kit id.
/// Identity is the id alone — display names/titles never
/// resolve a template (TASK-785 AC3).
pub fn character_template_for_kit(kit_id: &str) -> Option<RigTemplateKind> {
    match kit_id {
        CHARACTER_GENERATOR_ID => Some(RigTemplateKind::Biped),
        CREATURE_GENERATOR_ID => Some(RigTemplateKind::Quadruped),
        _ => None,
    }
}

/// Build the [`CharacterRecipe`] for one resolved character
/// generator entry from its describe facts (source kit id +
/// observed version), the preview's effective parameters and
/// the mandatory seed. This is the single construction site:
/// preview, native instantiation tests and the browser bridge
/// all consume recipes built here, so the kit/version/seed/
/// inputs recorded in the origin always match the validated
/// preview. Non-character entries fail typed.
pub fn character_recipe_for_entry(
    entry: &GalleryEntry,
    effective_parameters: &Value,
    seed: u64,
) -> Result<CharacterRecipe, GalleryError> {
    let manifest = &entry.manifest;
    let template = character_template_for_kit(&manifest.source.expected_id).ok_or_else(|| {
        GalleryError::Invalid(format!(
            "gallery entry '{}' source kit '{}' is not a character generator kit",
            manifest.id, manifest.source.expected_id
        ))
    })?;
    let kit_version = entry
        .source_version
        .clone()
        .unwrap_or_else(|| manifest.version.clone());
    let rig_params = parse_rig_template_params(template, effective_parameters);
    let mut recipe = match template {
        RigTemplateKind::Biped => CharacterRecipe::biped(&kit_version, seed, rig_params),
        RigTemplateKind::Quadruped => CharacterRecipe::creature(&kit_version, seed, rig_params),
        other => {
            return Err(GalleryError::Invalid(format!(
                "character kit '{}' provides unsupported template '{}'",
                manifest.source.expected_id,
                other.slug()
            )));
        }
    };
    recipe.gallery_entry_id = Some(manifest.id.clone());
    recipe
        .validate()
        .map_err(|e| GalleryError::Invalid(e.to_string()))?;
    Ok(recipe)
}

fn version_satisfies(available: &str, minimum: &str) -> Option<bool> {
    use editor_model::extension::SemVer;
    let have = SemVer::parse(available)?;
    let want = SemVer::parse(minimum)?;
    // SemVer carries no Ord impl (editor-model contract); the
    // tuple order over its public components is semver order
    // for the major.minor.patch form versions use here.
    Some((have.major, have.minor, have.patch) >= (want.major, want.minor, want.patch))
}

/// Preview one resolved entry against a project's current
/// state. Pure: validates parameters with the TASK-215
/// generator validator (source schema wins over the manifest
/// copy), checks manifest + source dependencies against
/// `available` (id → version, builtins plus installed),
/// runs TASK-232 kit-conflict detection against the
/// installed kits, and checks scene target collisions.
/// `candidate_kit` is the parsed source kit for kit entries
/// (the service layer reads it once at resolution);
/// `target_exists` reports the resolved scene target.
pub fn preview_gallery_entry(
    entry: &GalleryEntry,
    request: &GalleryPreviewRequest,
    installed_kits: &[KitManifest],
    installed_generator_ids: &[String],
    candidate_kit: Option<&KitManifest>,
    available: &BTreeMap<String, String>,
    target_exists: bool,
) -> GalleryPreview {
    let manifest = &entry.manifest;
    let mut blockers: Vec<String> = Vec::new();
    let mut notes: Vec<String> = entry.notes.clone();

    if !entry.resolves {
        blockers.push(format!(
            "entry '{}' does not resolve against its source: {}",
            manifest.id,
            entry.notes.join("; ")
        ));
    }

    // Parameters: the source schema is authoritative.
    let schema = entry
        .source_parameters_schema
        .as_ref()
        .unwrap_or(&manifest.parameters_schema);
    let params = request
        .params
        .clone()
        .unwrap_or_else(|| Value::Object(Default::default()));
    let effective_parameters = match validate_and_apply_defaults(schema, &params) {
        Ok(effective) => effective,
        Err(error) => {
            blockers.push(format!("parameters invalid: {error}"));
            params
        }
    };

    // Seed discipline mirrors generator execution (TASK-215).
    match manifest.kind {
        GalleryKind::Generator => {
            if request.seed.is_none() {
                blockers.push(
                    "generator entries require a seed (execution is seed-mandatory)".to_string(),
                );
            }
        }
        kind => {
            if request.seed.is_some() {
                notes.push(format!("seed is ignored for {} entries", kind.as_str()));
            }
        }
    }

    // Dependencies: gallery-declared plus source-declared,
    // each named when unsatisfied.
    let mut dependencies: Vec<&KitDependency> = manifest.dependencies.iter().collect();
    dependencies.extend(entry.source_dependencies.iter());
    for dependency in dependencies {
        match available.get(&dependency.id) {
            None => blockers.push(format!(
                "dependency '{}' is not installed or available{}",
                dependency.id,
                dependency
                    .min_version
                    .as_ref()
                    .map(|v| format!(" (>= {v})"))
                    .unwrap_or_default()
            )),
            Some(have) => {
                if let Some(minimum) = &dependency.min_version {
                    match version_satisfies(have, minimum) {
                        Some(true) => {}
                        Some(false) => blockers.push(format!(
                            "dependency '{}' {have} does not satisfy >= {minimum}",
                            dependency.id
                        )),
                        None => blockers.push(format!(
                            "dependency '{}' version '{have}' cannot be verified against >= {minimum}",
                            dependency.id
                        )),
                    }
                }
            }
        }
    }

    // Kit conflicts and duplicates (TASK-232 detection).
    let mut planned_effects: Vec<String> = Vec::new();
    match manifest.kind {
        GalleryKind::Kit => {
            planned_effects.push(format!(
                "install kit '{}' v{} into the project (C09 registry + kits/{}.kit.json)",
                manifest.source.expected_id, manifest.version, manifest.source.expected_id
            ));
            if let Some(candidate) = candidate_kit {
                if installed_kits.iter().any(|kit| kit.id == candidate.id) {
                    blockers.push(format!(
                        "kit '{}' is already installed in this project",
                        candidate.id
                    ));
                }
                let mut combined: Vec<KitManifest> = installed_kits.to_vec();
                combined.push(candidate.clone());
                for conflict in find_kit_conflicts(&combined) {
                    if conflict.kits.contains(&candidate.id) {
                        blockers.push(format!(
                            "kit conflict {:?} '{}' shared by kits {:?}",
                            conflict.kind, conflict.id, conflict.kits
                        ));
                    }
                }
            }
        }
        GalleryKind::Generator => {
            planned_effects.push(format!(
                "install generator '{}' v{} (C02 recipe binding, deny-all default grants)",
                manifest.source.expected_id, manifest.version
            ));
            if installed_generator_ids
                .iter()
                .any(|id| id == &manifest.source.expected_id)
            {
                blockers.push(format!(
                    "generator '{}' is already installed in this project",
                    manifest.source.expected_id
                ));
            }
        }
        GalleryKind::ExampleScene => {}
    }

    // Scene target resolution/collision.
    let target_path = match manifest.kind {
        GalleryKind::ExampleScene => {
            let target = request
                .target_path
                .clone()
                .or_else(|| manifest.default_target_path.clone());
            match &target {
                None => blockers.push(
                    "scene entry needs a target_path (manifest declares no default)".to_string(),
                ),
                Some(path) if target_exists => blockers.push(format!(
                    "target path '{path}' already exists in this project"
                )),
                Some(path) => planned_effects.push(format!(
                    "write scene document to '{path}' (canonical bytes, editable composition)"
                )),
            }
            target
        }
        _ => request.target_path.clone(),
    };

    // TASK-785: a ready character-generator preview EXECUTES the
    // Rust blueprint generator (pure — writes nothing) so the
    // caller sees real bones/slots/skins/clips and the verifiable
    // output fingerprint before generating. A generation
    // rejection blocks the preview by name; `character_preview`
    // stays absent whenever the preview is not ready.
    let character_preview = if manifest.kind == GalleryKind::Generator
        && blockers.is_empty()
        && character_template_for_kit(&manifest.source.expected_id).is_some()
    {
        match request.seed {
            Some(seed) => match character_recipe_for_entry(entry, &effective_parameters, seed) {
                Ok(recipe) => match generate_character_blueprint(&recipe.blueprint_params()) {
                    Ok(outcome) => {
                        let definition = outcome.state.definitions.first();
                        let instance = outcome.state.instances.first();
                        Some(CharacterPreviewInfo {
                            bones: definition
                                .map(|d| d.skeleton.bones.len())
                                .unwrap_or_default(),
                            slots: definition
                                .map(|d| d.slot_rig.slots.len())
                                .unwrap_or_default(),
                            skins: definition
                                .map(|d| {
                                    d.slot_rig
                                        .skins
                                        .iter()
                                        .map(|skin| skin.id.as_str().to_string())
                                        .collect()
                                })
                                .unwrap_or_default(),
                            clips: instance
                                .map(|i| i.clips.iter().map(|clip| clip.name.clone()).collect())
                                .unwrap_or_default(),
                            colliders: outcome.colliders.len(),
                            palette_index: outcome.report.palette_index,
                            output_fingerprint: editor_model::rig_revision(&outcome.state),
                            template: recipe.template.slug().to_string(),
                            recipe,
                        })
                    }
                    Err(error) => {
                        blockers.push(format!("character generation failed: {error}"));
                        None
                    }
                },
                Err(error) => {
                    blockers.push(format!("character recipe invalid: {error}"));
                    None
                }
            },
            None => None,
        }
    } else {
        None
    };

    notes.push(
        "preview writes nothing; instantiate re-validates with this same check before writing"
            .to_string(),
    );
    GalleryPreview {
        entry_id: manifest.id.clone(),
        ready: blockers.is_empty(),
        blockers,
        planned_effects,
        effective_parameters,
        seed: request.seed,
        target_path,
        character_preview,
        notes,
    }
}

/// One instantiate attempt: the gallery entry plus the
/// preview fields (flattened so CLI/MCP JSON stays one flat
/// object, like the discovery query/plan documents).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GalleryInstantiateRequest {
    /// Gallery entry id to instantiate.
    pub entry_id: String,
    /// Preview fields (params/seed/target_path).
    #[serde(flatten)]
    pub preview: GalleryPreviewRequest,
}

/// What an instantiation did, plus the preview that gated
/// it (the evidence the write was checked first).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GalleryInstantiateOutcome {
    /// Gallery entry id instantiated.
    pub entry_id: String,
    /// Source package kind.
    pub kind: GalleryKind,
    /// Installed package identity (kit/generator id, or the
    /// instantiated scene id).
    pub installed_id: String,
    /// Scene target written, for scene entries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_path: Option<String>,
    /// Effective (validated) parameters.
    pub effective_parameters: Value,
    /// Seed used, when any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u64>,
    /// The ready preview that authorized the write.
    pub preview: GalleryPreview,
}

/// id → version availability for dependency checks:
/// registry builtins (from `extensions`) plus everything
/// already installed in the project store (kits and
/// generators). Built fresh per call — the store is the
/// authority, the registry is session state (TASK-182).
/// Public for the WASM bridge (TASK-370), which probes the
/// OPFS store the same way.
pub fn available_versions(
    store: &dyn ProjectStore,
    extensions: &dyn editor_model::ports::ExtensionRegistryPort,
) -> Result<BTreeMap<String, String>, GalleryError> {
    let mut available: BTreeMap<String, String> = BTreeMap::new();
    for summary in extensions.list() {
        available.insert(summary.id, summary.version);
    }
    for kit in read_installed_kits(store)? {
        available.insert(kit.id, kit.version);
    }
    for record in read_installed_generators(store)? {
        available.insert(record.manifest.id.clone(), record.manifest.version.clone());
    }
    Ok(available)
}

#[cfg(not(target_arch = "wasm32"))]
fn candidate_kit(root: &Path, entry: &GalleryEntry) -> Option<KitManifest> {
    if entry.manifest.kind != GalleryKind::Kit {
        return None;
    }
    let bytes = std::fs::read(root.join(&entry.manifest.source.path).join("kit.json")).ok()?;
    parse_kit_manifest(&bytes).ok()
}

#[cfg(not(target_arch = "wasm32"))]
fn scene_target_exists(
    store: &dyn ProjectStore,
    entry: &GalleryEntry,
    request: &GalleryPreviewRequest,
) -> Result<bool, GalleryError> {
    if entry.manifest.kind != GalleryKind::ExampleScene {
        return Ok(false);
    }
    match request
        .target_path
        .as_ref()
        .or(entry.manifest.default_target_path.as_ref())
    {
        Some(target) => Ok(store.exists(target)?),
        None => Ok(false),
    }
}

/// Instantiate one gallery entry into a project.
///
/// Runs the full preview first; a non-ready preview refuses
/// with [`GalleryError::Blocked`] naming every blocker
/// *before any write*, so a dependency conflict, a kit
/// conflict or a target collision leaves the project
/// byte-identical. Ready instantiations delegate to the
/// existing paths: kits through
/// [`install_kit_checked`] (TASK-232 conflicts + C09
/// registry), generators through
/// [`install_generator_from_dir`] (deny-all default grants —
/// packages declaring permissions fail typed there, never
/// silently granted), scenes as a canonical-bytes document
/// copy that every authoring surface can then edit.
#[cfg(not(target_arch = "wasm32"))]
pub fn instantiate_gallery_entry(
    store: &dyn ProjectStore,
    extensions: &mut dyn editor_model::ports::ExtensionRegistryPort,
    generators: &mut GeneratorRegistry,
    root: &Path,
    manifests: &[GalleryManifest],
    request: &GalleryInstantiateRequest,
) -> Result<GalleryInstantiateOutcome, GalleryError> {
    let entry = describe_gallery_entry(root, manifests, &request.entry_id)?;
    let installed_kits = read_installed_kits(store)?;
    let generator_ids: Vec<String> = read_installed_generators(store)?
        .into_iter()
        .map(|record| record.manifest.id)
        .collect();
    let available = available_versions(store, extensions)?;
    let candidate = candidate_kit(root, &entry);
    let target_exists = scene_target_exists(store, &entry, &request.preview)?;
    let preview = preview_gallery_entry(
        &entry,
        &request.preview,
        &installed_kits,
        &generator_ids,
        candidate.as_ref(),
        &available,
        target_exists,
    );
    if !preview.ready {
        return Err(GalleryError::Blocked(preview.blockers.clone()));
    }

    let manifest = &entry.manifest;
    let installed_id = match manifest.kind {
        GalleryKind::Kit => {
            let kit_path = root.join(&manifest.source.path).join("kit.json");
            let bytes = std::fs::read(&kit_path).map_err(|e| {
                GalleryError::Invalid(format!(
                    "cannot read kit manifest '{}': {e}",
                    kit_path.display()
                ))
            })?;
            match install_kit_checked(store, extensions, &bytes) {
                Ok(summary) => summary.id,
                Err(ComposeError::Conflicts(conflicts)) => {
                    return Err(GalleryError::Blocked(
                        conflicts
                            .iter()
                            .map(|c| {
                                format!(
                                    "kit conflict {:?} '{}' shared by kits {:?}",
                                    c.kind, c.id, c.kits
                                )
                            })
                            .collect(),
                    ));
                }
                Err(other) => return Err(GalleryError::Compose(other)),
            }
        }
        GalleryKind::Generator => {
            let source_dir = root.join(&manifest.source.path);
            match install_generator_from_dir(
                store,
                extensions,
                generators,
                &source_dir,
                crate::extension::generator::PermissionGrants::default(),
            ) {
                Ok(summary) => summary.id,
                Err(GeneratorError::DuplicateId(id)) => {
                    return Err(GalleryError::Blocked(vec![format!(
                        "generator '{id}' is already installed in this project"
                    )]));
                }
                Err(other) => return Err(GalleryError::Generator(other)),
            }
        }
        GalleryKind::ExampleScene => {
            let target = preview
                .target_path
                .clone()
                .expect("ready scene preview resolves a target path");
            let source_path = root.join(&manifest.source.path);
            let bytes = std::fs::read(&source_path).map_err(|e| {
                GalleryError::Invalid(format!(
                    "cannot read scene source '{}': {e}",
                    source_path.display()
                ))
            })?;
            let doc = crate::scene_service::parse_scene_document(&bytes).map_err(|e| {
                GalleryError::Invalid(format!(
                    "scene source '{}' is not a scene document: {e}",
                    source_path.display()
                ))
            })?;
            let canonical = crate::scene_service::canonical_scene_bytes(&doc);
            store.write(&target, &canonical, true)?;
            doc.scene_id.clone()
        }
    };

    Ok(GalleryInstantiateOutcome {
        entry_id: manifest.id.clone(),
        kind: manifest.kind,
        installed_id,
        target_path: preview.target_path.clone(),
        effective_parameters: preview.effective_parameters.clone(),
        seed: preview.seed,
        preview,
    })
}

/// One gallery remix attempt: derive an independent copy of
/// a scene entry under a new identity at a new store path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GalleryRemixRequest {
    /// Gallery entry id to remix (scene entries only).
    pub entry_id: String,
    /// Store path the copy is written to.
    pub target_path: String,
    /// Scene id the copy carries (must differ from the
    /// source scene id).
    pub new_scene_id: String,
    /// Author wire string, parsed strictly as a typed
    /// `Principal` (`agent:<id>`, `user`, …).
    pub author: String,
    /// Remix time, milliseconds since the unix epoch.
    pub at_ms: u64,
    /// Why the remix exists (reviewable, may be empty).
    #[serde(default)]
    pub reason: String,
}

/// Outcome of a gallery remix: the written copy's path plus
/// the provenance stamped on it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GalleryRemixOutcome {
    /// Gallery entry id remixed.
    pub entry_id: String,
    /// Store path written.
    pub target_path: String,
    /// Provenance recorded on the copy (TASK-251 record:
    /// fingerprint of the source at remix time, declared
    /// license verbatim, author/time/reason, copy kind).
    pub provenance: RemixProvenance,
}

/// Remix a scene gallery entry as an independent copy
/// (TASK-251 semantics at scene-document level): clone the
/// source document under `new_scene_id` at `target_path`,
/// stamping [`REMIX_PROVENANCE_KEY`] with the fingerprint of
/// the source as loaded and its declared license verbatim.
/// The source is never modified. Kit/generator entries are
/// refused by kind — linked variants are NOT_RUN here (see
/// module docs). Any refusal happens before the write, so a
/// failed remix alters nothing.
#[cfg(not(target_arch = "wasm32"))]
pub fn remix_gallery_entry(
    store: &dyn ProjectStore,
    root: &Path,
    manifests: &[GalleryManifest],
    request: &GalleryRemixRequest,
) -> Result<GalleryRemixOutcome, GalleryError> {
    let manifest = manifests
        .iter()
        .find(|m| m.id == request.entry_id)
        .ok_or_else(|| {
            let available: Vec<&str> = manifests.iter().map(|m| m.id.as_str()).collect();
            GalleryError::NotFound(format!(
                "gallery entry '{}' not found; available: {}",
                request.entry_id,
                available.join(", ")
            ))
        })?;
    if manifest.kind != GalleryKind::ExampleScene {
        return Err(GalleryError::Invalid(format!(
            "gallery remix supports example_scene entries only; '{}' is a {} entry",
            manifest.id,
            manifest.kind.as_str()
        )));
    }
    if !is_root_relative(&request.target_path) {
        return Err(GalleryError::Invalid(format!(
            "remix target_path '{}' must be a store-relative path without '..'",
            request.target_path
        )));
    }
    if request.new_scene_id.trim().is_empty() || request.new_scene_id.contains('/') {
        return Err(GalleryError::Invalid(
            "remix new_scene_id must be non-empty without '/'".to_string(),
        ));
    }
    if store.exists(&request.target_path)? {
        return Err(GalleryError::Blocked(vec![format!(
            "target path '{}' already exists in this project",
            request.target_path
        )]));
    }
    let author = editor_model::principal::Principal::parse(&request.author)
        .map_err(|e| GalleryError::Invalid(format!("remix author '{}': {e}", request.author)))?;
    let source_path = root.join(&manifest.source.path);
    let bytes = std::fs::read(&source_path).map_err(|e| {
        GalleryError::Invalid(format!(
            "cannot read scene source '{}': {e}",
            source_path.display()
        ))
    })?;
    let source = crate::scene_service::parse_scene_document(&bytes).map_err(|e| {
        GalleryError::Invalid(format!(
            "scene source '{}' is not a scene document: {e}",
            source_path.display()
        ))
    })?;
    if request.new_scene_id == source.scene_id {
        return Err(GalleryError::Invalid(format!(
            "remix new_scene_id '{}' must differ from the source scene id",
            request.new_scene_id
        )));
    }
    let license = source
        .extension_data
        .get(LICENSE_EXTENSION_KEY)
        .and_then(Value::as_str)
        .map(str::to_string);
    let provenance = RemixProvenance {
        source_asset_id: source.scene_id.clone(),
        source_logical_path: Some(manifest.source.path.clone()),
        // Scene documents carry domain-string versions
        // ("0.1"); the record's u32 form is the strict parse
        // or 0 when there is none (module docs).
        source_version: source.version.parse::<u32>().unwrap_or(0),
        source_fingerprint: fingerprint_json(&source),
        license,
        author,
        at: editor_model::time::Timestamp(request.at_ms),
        reason: request.reason.clone(),
        kind: RemixKind::IndependentCopy,
    };
    let mut copy = source.clone();
    copy.scene_id = request.new_scene_id.clone();
    copy.extension_data.insert(
        REMIX_PROVENANCE_KEY.to_string(),
        serde_json::to_value(&provenance)
            .map_err(|e| GalleryError::Invalid(format!("provenance serialization: {e}")))?,
    );
    let canonical = crate::scene_service::canonical_scene_bytes(&copy);
    store.write(&request.target_path, &canonical, true)?;
    Ok(GalleryRemixOutcome {
        entry_id: manifest.id.clone(),
        target_path: request.target_path.clone(),
        provenance,
    })
}

// ─────────────────────────────────────────────────────────────────────────────
// Service layer (SDK core; CLI/MCP funnel through it — TASK-255)
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(not(target_arch = "wasm32"))]
use crate::scene_service::SceneService;

#[cfg(not(target_arch = "wasm32"))]
impl SceneService {
    /// List gallery entries under `root` (TASK-255 SDK
    /// surface): loads `<root>/gallery/*.gallery.json`,
    /// resolves every entry against its live source package
    /// and returns the filtered, paginated listing. Read-
    /// only: nothing is written.
    pub fn gallery_list(
        &self,
        root: &Path,
        query: &GalleryQuery,
    ) -> Result<GalleryListResult, GalleryError> {
        let manifests = load_gallery_manifests(root)?;
        let entries: Vec<GalleryEntry> = manifests
            .iter()
            .map(|manifest| resolve_entry(root, manifest))
            .collect();
        Ok(list_gallery(&entries, query))
    }

    /// Describe one gallery entry by id (full manifest plus
    /// resolution verdict and derived facts). Read-only.
    pub fn gallery_describe(&self, root: &Path, id: &str) -> Result<GalleryEntry, GalleryError> {
        let manifests = load_gallery_manifests(root)?;
        describe_gallery_entry(root, &manifests, id)
    }

    /// Preview one gallery entry against this project
    /// (TASK-255 SDK surface): parameters, dependencies,
    /// kit conflicts and target collisions, writing
    /// nothing. The caller authorizes `root` as a local
    /// gallery checkout; the CLI layer additionally enforces
    /// the within-project source rule of TASK-182.
    pub fn gallery_preview(
        &self,
        root: &Path,
        id: &str,
        request: &GalleryPreviewRequest,
    ) -> Result<GalleryPreview, GalleryError> {
        let manifests = load_gallery_manifests(root)?;
        let entry = describe_gallery_entry(root, &manifests, id)?;
        let store: &dyn ProjectStore = self.store().as_ref();
        let installed_kits = read_installed_kits(store)?;
        let generator_ids: Vec<String> = read_installed_generators(store)?
            .into_iter()
            .map(|record| record.manifest.id)
            .collect();
        let builtins = ExtensionRegistry::with_builtins();
        let available = available_versions(store, &builtins)?;
        let candidate = candidate_kit(root, &entry);
        let target_exists = scene_target_exists(store, &entry, request)?;
        Ok(preview_gallery_entry(
            &entry,
            request,
            &installed_kits,
            &generator_ids,
            candidate.as_ref(),
            &available,
            target_exists,
        ))
    }

    /// Instantiate one gallery entry into this project
    /// (TASK-255 SDK surface). The ready-preview gate runs
    /// before any write: a blocked attempt refuses with the
    /// named blockers and leaves the project untouched.
    pub fn gallery_instantiate(
        &self,
        root: &Path,
        request: &GalleryInstantiateRequest,
    ) -> Result<GalleryInstantiateOutcome, GalleryError> {
        let manifests = load_gallery_manifests(root)?;
        let mut extensions = ExtensionRegistry::with_builtins();
        let mut generators = GeneratorRegistry::with_builtins();
        instantiate_gallery_entry(
            self.store().as_ref(),
            &mut extensions,
            &mut generators,
            root,
            &manifests,
            request,
        )
    }

    /// Remix a scene gallery entry into this project as an
    /// independent copy with TASK-251 provenance (TASK-255
    /// SDK surface). Refusals write nothing.
    pub fn gallery_remix(
        &self,
        root: &Path,
        request: &GalleryRemixRequest,
    ) -> Result<GalleryRemixOutcome, GalleryError> {
        let manifests = load_gallery_manifests(root)?;
        remix_gallery_entry(self.store().as_ref(), root, &manifests, request)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn manifest_json(overrides: serde_json::Map<String, Value>) -> Value {
        let mut base = json!({
            "format_version": 1,
            "id": "gallery.test-entry",
            "title": "Test entry",
            "kind": "kit",
            "version": "1.0.0",
            "license": "MIT OR Apache-2.0",
            "source": { "path": "kits/platformer", "expected_id": "kit.platformer" },
            "parameters_schema": { "type": "object", "additionalProperties": false, "properties": {} },
            "dependencies": [],
            "recipe": { "kind": "kit_recipes", "ids": ["platformer_jump"] },
            "preview": { "summary": "test", "artifacts": [] },
            "test_ref": { "file": "crates/editor-application/tests/design_lens.rs", "name": "t", "command": "cargo test" },
            "example": "example",
            "tags": ["test"]
        });
        for (key, value) in overrides {
            base[key] = value;
        }
        base
    }

    #[test]
    fn manifest_validation_rejects_escaping_source_path() {
        let bad = manifest_json(serde_json::Map::new());
        let mut value = bad.clone();
        value["source"]["path"] = json!("../outside");
        let parsed: Result<GalleryManifest, _> =
            serde_json::from_value(value).map_err(|e| GalleryError::Invalid(e.to_string()));
        // Structurally parses; validate() is the gate.
        let manifest = parsed.expect("structurally valid");
        let err = manifest.validate().expect_err("escaping path must fail");
        assert!(err.to_string().contains("root-relative"), "{err}");
    }

    #[test]
    fn manifest_validation_rejects_unsupported_format_version() {
        let mut value = manifest_json(serde_json::Map::new());
        value["format_version"] = json!(99);
        let manifest: GalleryManifest = serde_json::from_value(value).expect("parses");
        let err = manifest
            .validate()
            .expect_err("format_version 99 must fail");
        assert!(err.to_string().contains("format_version 99"), "{err}");
    }

    #[test]
    fn shipped_shape_manifest_roundtrips() {
        let value = manifest_json(serde_json::Map::new());
        let manifest: GalleryManifest = serde_json::from_value(value.clone()).expect("parses");
        manifest.validate().expect("valid manifest");
        let encoded = serde_json::to_value(&manifest).expect("serializes");
        assert_eq!(encoded["id"], json!("gallery.test-entry"));
        assert_eq!(encoded["license"], json!("MIT OR Apache-2.0"));
    }

    fn creature_entry() -> GalleryEntry {
        let manifest = GalleryManifest {
            format_version: 1,
            id: "gallery.character-creature".to_string(),
            title: "Creature".to_string(),
            description: String::new(),
            kind: GalleryKind::Generator,
            version: "1.0.0".to_string(),
            license: None,
            source: GallerySource {
                path: "kits/generators/character-creature".to_string(),
                expected_id: "gen.character.creature".to_string(),
            },
            parameters_schema: json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "size": { "type": "integer", "minimum": 1, "maximum": 100000, "default": 120 },
                    "segments": { "type": "integer", "minimum": 1, "maximum": 6, "default": 3 }
                },
                "required": []
            }),
            dependencies: Vec::new(),
            recipe: GalleryRecipeRef {
                kind: "generator".to_string(),
                ids: vec!["gen.character.creature".to_string()],
            },
            preview: GalleryPreviewSpec {
                summary: "test".to_string(),
                artifacts: Vec::new(),
            },
            test_ref: GalleryTestRef {
                file: "crates/editor-application/tests/generators.rs".to_string(),
                name: "t".to_string(),
                command: "cargo test".to_string(),
            },
            example: String::new(),
            default_target_path: None,
            tags: Vec::new(),
        };
        GalleryEntry {
            manifest: manifest.clone(),
            resolves: true,
            source_version: Some("1.0.0".to_string()),
            source_parameters_schema: Some(manifest.parameters_schema.clone()),
            source_dependencies: Vec::new(),
            derived_facts: Vec::new(),
            notes: Vec::new(),
        }
    }

    #[test]
    fn preview_blocks_out_of_bounds_and_unknown_parameters_by_name() {
        let entry = creature_entry();
        let available = BTreeMap::new();
        let request = GalleryPreviewRequest {
            params: Some(json!({ "segments": 99 })),
            seed: Some(42),
            target_path: None,
        };
        let preview = preview_gallery_entry(&entry, &request, &[], &[], None, &available, false);
        assert!(!preview.ready);
        assert!(
            preview.blockers.iter().any(|b| b.contains("segments")),
            "blocker must name the parameter: {:?}",
            preview.blockers
        );
        let unknown = GalleryPreviewRequest {
            params: Some(json!({ "nope": 1 })),
            seed: Some(42),
            target_path: None,
        };
        let preview = preview_gallery_entry(&entry, &unknown, &[], &[], None, &available, false);
        assert!(!preview.ready);
        assert!(preview.blockers.iter().any(|b| b.contains("nope")));
    }

    #[test]
    fn preview_applies_schema_defaults_and_requires_seed() {
        let entry = creature_entry();
        let available = BTreeMap::new();
        let no_seed = GalleryPreviewRequest::default();
        let preview = preview_gallery_entry(&entry, &no_seed, &[], &[], None, &available, false);
        assert!(!preview.ready);
        assert!(preview.blockers.iter().any(|b| b.contains("seed")));
        let with_seed = GalleryPreviewRequest {
            seed: Some(7),
            ..GalleryPreviewRequest::default()
        };
        let preview = preview_gallery_entry(&entry, &with_seed, &[], &[], None, &available, false);
        assert!(preview.ready, "blockers: {:?}", preview.blockers);
        assert_eq!(preview.effective_parameters["size"], json!(120));
        assert_eq!(preview.effective_parameters["segments"], json!(3));
    }

    #[test]
    fn preview_blocks_unsatisfied_dependency_by_name() {
        let mut entry = creature_entry();
        entry.manifest.dependencies = vec![KitDependency {
            id: "kit.platformer".to_string(),
            min_version: Some("1.0.0".to_string()),
        }];
        let request = GalleryPreviewRequest {
            seed: Some(42),
            ..GalleryPreviewRequest::default()
        };
        let preview =
            preview_gallery_entry(&entry, &request, &[], &[], None, &BTreeMap::new(), false);
        assert!(!preview.ready);
        assert!(
            preview
                .blockers
                .iter()
                .any(|b| b.contains("kit.platformer")),
            "{:?}",
            preview.blockers
        );
        let mut available = BTreeMap::new();
        available.insert("kit.platformer".to_string(), "0.9.0".to_string());
        let preview = preview_gallery_entry(&entry, &request, &[], &[], None, &available, false);
        assert!(!preview.ready);
        assert!(preview.blockers.iter().any(|b| b.contains("0.9.0")));
        available.insert("kit.platformer".to_string(), "1.2.0".to_string());
        let preview = preview_gallery_entry(&entry, &request, &[], &[], None, &available, false);
        assert!(preview.ready, "{:?}", preview.blockers);
    }

    #[test]
    fn listing_paginates_without_overlap_or_gaps() {
        let entries: Vec<GalleryEntry> = ["a", "b", "c"]
            .iter()
            .map(|id| {
                let mut entry = creature_entry();
                entry.manifest.id = format!("gallery.{id}");
                entry
            })
            .collect();
        let mut seen: Vec<String> = Vec::new();
        let mut offset = 0usize;
        loop {
            let query = GalleryQuery {
                offset,
                limit: 1,
                ..GalleryQuery::default()
            };
            let page = list_gallery(&entries, &query);
            seen.extend(page.entries.iter().map(|e| e.id.clone()));
            match page.next_offset {
                Some(next) => offset = next,
                None => break,
            }
        }
        assert_eq!(seen, ["gallery.a", "gallery.b", "gallery.c"]);
    }

    fn kit_source_bytes(id: &str) -> Vec<u8> {
        serde_json::to_vec(&json!({
            "format_version": 1,
            "id": id,
            "version": "1.0.0",
            "required_domain_version": "0.1",
            "dependencies": [],
            "capabilities": [{ "kind": "recipes", "description": "test kit" }],
            "permissions": [],
            "content": {
                "functions": ["player"],
                "recipes": ["platformer_jump"],
                "assets": []
            }
        }))
        .expect("kit source bytes")
    }

    #[test]
    fn bytes_lane_resolves_kit_and_declares_unprobed_test() {
        let manifest: GalleryManifest =
            serde_json::from_value(manifest_json(serde_json::Map::new())).expect("parses");
        let bytes = kit_source_bytes("kit.platformer");
        let probed = resolve_entry_from_source_bytes(&manifest, Some(&bytes), Some(true));
        assert!(probed.resolves, "notes: {:?}", probed.notes);
        assert!(
            probed
                .derived_facts
                .iter()
                .any(|f| f.contains("kit kit.platformer v1.0.0: 1 functions, 1 recipes, 0 assets")),
            "{:?}",
            probed.derived_facts
        );
        // Unprobed test file: still resolves on the source verdict,
        // with the NOT_RUN probe declared instead of hidden.
        let unprobed = resolve_entry_from_source_bytes(&manifest, Some(&bytes), None);
        assert!(unprobed.resolves, "notes: {:?}", unprobed.notes);
        assert!(
            unprobed.notes.iter().any(|n| n.contains("(NOT_RUN)")),
            "{:?}",
            unprobed.notes
        );
        // A probed-missing test file blocks, exactly like native.
        let blocked = resolve_entry_from_source_bytes(&manifest, Some(&bytes), Some(false));
        assert!(!blocked.resolves);
        assert!(
            blocked.notes.iter().any(|n| n.contains("does not exist")),
            "{:?}",
            blocked.notes
        );
        // No bytes: source unprobed, never resolves.
        let blind = resolve_entry_from_source_bytes(&manifest, None, None);
        assert!(!blind.resolves);
        assert!(
            blind.notes.iter().any(|n| n.contains("was not probed")),
            "{:?}",
            blind.notes
        );
        // Drifted source id: named, never hidden.
        let drifted_bytes = kit_source_bytes("kit.other");
        let drifted = resolve_entry_from_source_bytes(&manifest, Some(&drifted_bytes), Some(true));
        assert!(!drifted.resolves);
        assert!(
            drifted
                .notes
                .iter()
                .any(|n| n.contains("does not match expected")),
            "{:?}",
            drifted.notes
        );
    }

    #[test]
    fn bytes_lane_resolves_generator_with_source_schema() {
        let manifest = creature_entry().manifest;
        let bytes = serde_json::to_vec(&json!({
            "format_version": 1,
            "id": "gen.character.creature",
            "version": "1.0.0",
            "algorithm_version": 1,
            "required_domain_version": "0.1",
            "class": "native",
            "entry": "character_creature",
            "dependencies": [],
            "parameters_schema": manifest.parameters_schema,
            "seed_sensitive": true,
            "budget": { "timeout_ms": 10000, "max_output_bytes": 1048576 },
            "permissions": { "network": false, "write_assets": false },
            "output_kind": "rig-studio-state"
        }))
        .expect("generator source bytes");
        let entry = resolve_entry_from_source_bytes(&manifest, Some(&bytes), Some(true));
        assert!(entry.resolves, "notes: {:?}", entry.notes);
        assert_eq!(entry.source_version.as_deref(), Some("1.0.0"));
        assert!(entry.source_parameters_schema.is_some());
        assert!(
            entry
                .derived_facts
                .iter()
                .any(|f| f.contains("gen.character.creature")),
            "{:?}",
            entry.derived_facts
        );
    }

    #[test]
    fn bytes_lane_resolves_scene_with_declared_structure_limit() {
        let mut value = manifest_json(serde_json::Map::new());
        value["kind"] = json!("example_scene");
        value["source"] = json!({
            "path": "examples/test/scenes/test.scene.json",
            "expected_id": "test-scene"
        });
        value["recipe"] = json!({ "kind": "lab_scenario", "ids": [] });
        let manifest: GalleryManifest = serde_json::from_value(value).expect("parses");
        let bytes = serde_json::to_vec(&json!({
            "scene_id": "test-scene",
            "entities": [{ "name": "Player" }, { "name": "Ground" }]
        }))
        .expect("scene bytes");
        let entry = resolve_entry_from_source_bytes(&manifest, Some(&bytes), Some(true));
        assert!(entry.resolves, "notes: {:?}", entry.notes);
        assert!(
            entry
                .derived_facts
                .iter()
                .any(|f| f.contains("scene 'test-scene' (2 entities: Player, Ground)")),
            "{:?}",
            entry.derived_facts
        );
        assert!(
            entry.notes.iter().any(|n| n.contains("not validated")),
            "structure limit must be declared: {:?}",
            entry.notes
        );
        let wrong = serde_json::to_vec(&json!({ "scene_id": "other", "entities": [] }))
            .expect("scene bytes");
        let drifted = resolve_entry_from_source_bytes(&manifest, Some(&wrong), Some(true));
        assert!(!drifted.resolves);
        assert!(
            drifted
                .notes
                .iter()
                .any(|n| n.contains("does not match expected")),
            "{:?}",
            drifted.notes
        );
    }

    #[test]
    fn parse_values_sorts_by_id_and_rejects_duplicates() {
        let mut b = manifest_json(serde_json::Map::new());
        b["id"] = json!("gallery.b");
        let mut a = manifest_json(serde_json::Map::new());
        a["id"] = json!("gallery.a");
        let parsed =
            parse_gallery_manifest_values(&[b.clone(), a]).expect("two distinct manifests parse");
        assert_eq!(parsed[0].id, "gallery.a");
        assert_eq!(parsed[1].id, "gallery.b");
        let err =
            parse_gallery_manifest_values(&[b.clone(), b]).expect_err("duplicate ids must fail");
        assert!(
            err.to_string().contains("duplicate gallery entry id"),
            "{err}"
        );
    }
}
