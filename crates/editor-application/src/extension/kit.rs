//! Installable kits (TASK-182) — a versioned, permissioned package
//! layer on top of the existing extension registry.
//!
//! A *kit* is a local directory/package whose `kit.json` manifest
//! declares: its id and version, the kit-manifest format version and
//! the scene-domain version it requires, dependencies on other kits
//! (or built-in extensions), the capabilities and permissions it
//! needs, and its content (specialized DSL function names, reused
//! recipes, and assets). Installing a kit:
//!
//! 1. Parses and validates the manifest (identifiers, versions,
//!    asset paths confined to the package).
//! 2. Rejects duplicates and incompatible kits (unsupported format
//!    or domain version, unsatisfied dependency) *before* touching
//!    any state, so a rejected install leaves no half-installed kit.
//! 3. Registers the kit in the existing [`ExtensionRegistry`] as an
//!    ordinary [`ExtensionManifest`] (capabilities + permissions are
//!    reused verbatim, not redefined).
//! 4. Persists the manifest in the project store at
//!    `kits/<id>.kit.json`, so installed kits survive across CLI
//!    invocations (the registry itself is session-local). The write
//!    is atomic; on failure the registration is rolled back.
//!
//! Uninstalling removes the stored manifest and unregisters the
//! extension, unless another installed kit depends on it
//! (TASK-597): then the uninstall is refused and nothing is
//! removed, so dependents keep their dependencies satisfied.
//! Scenes and assets created with the kit are ordinary
//! project documents and are never touched by install/uninstall, so
//! a project stays valid after its kits are removed.
//!
//! There is no remote registry and no network surface: the CLI only
//! installs from a source directory already inside the authorized
//! `--project-dir` (see [`ensure_source_within_project`]).

use std::cmp::Ordering;
use std::collections::HashMap;

use editor_model::extension::{
    CapabilityDescriptor, ExtensionError, ExtensionId, ExtensionManifest, Permission,
    PermissionArea, PermissionScope, SemVer,
};
use editor_model::ports::ExtensionRegistryPort;
use serde::{Deserialize, Serialize};

use crate::ports::project_store::{ProjectStore, StoreError};

/// Kit-manifest format version understood by this host.
pub const SUPPORTED_KIT_FORMAT_VERSION: u32 = 1;

/// Scene-domain (document format) version the host writes today.
/// Mirrors `SceneDocument::default().version` (`"0.1"`).
pub const SUPPORTED_DOMAIN_VERSION: &str = "0.1";

/// Store prefix under which installed kit manifests are persisted.
pub const INSTALLED_KITS_PREFIX: &str = "kits/";

/// One dependency on another kit (or a built-in extension).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KitDependency {
    /// Extension/kit id that must be installed.
    pub id: String,
    /// Minimum acceptable version (`"1.0.0"` form), when constrained.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_version: Option<String>,
}

/// One content asset shipped by the kit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KitAsset {
    /// Logical path the asset is known by in projects
    /// (e.g. `characters/player`).
    pub logical_path: String,
    /// Package-relative file holding the asset document. Must stay
    /// inside the kit package (no absolute paths, no `..`).
    pub path: String,
}

/// The content a kit contributes to projects.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct KitContent {
    /// Names of the kit's specialized DSL functions (authoritative
    /// implementations live with the kit, e.g. `platformer.ts`).
    #[serde(default)]
    pub functions: Vec<String>,
    /// Names of existing recipes the kit reuses (e.g. the built-in
    /// logic recipes), not recipes the kit itself defines.
    #[serde(default)]
    pub recipes: Vec<String>,
    /// Assets shipped by the kit package.
    #[serde(default)]
    pub assets: Vec<KitAsset>,
}

/// A versioned kit manifest (`kit.json`).
///
/// `capabilities` and `permissions` reuse the extension SDK types
/// from `editor_model::extension`, so a kit registers into the
/// existing extension registry without a parallel model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KitManifest {
    /// Kit-manifest format version this package was written against.
    pub format_version: u32,
    /// Kit identifier (same conventions as extension ids).
    pub id: String,
    /// Kit version, `"MAJOR.MINOR.PATCH"`.
    pub version: String,
    /// Scene-domain version the kit requires (exact match today).
    pub required_domain_version: String,
    /// Other kits / built-in extensions this kit depends on.
    #[serde(default)]
    pub dependencies: Vec<KitDependency>,
    /// Declared capabilities (at least one required).
    pub capabilities: Vec<CapabilityDescriptor>,
    /// Declared permissions: what the kit may touch.
    #[serde(default)]
    pub permissions: Vec<Permission>,
    /// DSL functions, reused recipes and assets.
    #[serde(default)]
    pub content: KitContent,
}

/// Lightweight summary of an installed kit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KitSummary {
    /// Kit identifier.
    pub id: String,
    /// Kit version string.
    pub version: String,
    /// Manifest format version.
    pub format_version: u32,
    /// Required scene-domain version.
    pub required_domain_version: String,
}

impl From<&KitManifest> for KitSummary {
    fn from(m: &KitManifest) -> Self {
        Self {
            id: m.id.clone(),
            version: m.version.clone(),
            format_version: m.format_version,
            required_domain_version: m.required_domain_version.clone(),
        }
    }
}

/// Errors from kit install/list/uninstall.
#[derive(Debug, thiserror::Error)]
pub enum KitError {
    /// The manifest is malformed or fails validation.
    #[error("invalid kit manifest: {0}")]
    InvalidManifest(String),
    /// The kit is incompatible with this host (format/domain version
    /// or an unsatisfied dependency). Nothing was installed.
    #[error("incompatible kit: {0}")]
    Incompatible(String),
    /// A kit with this id is already installed.
    #[error("kit already installed: {0}")]
    DuplicateId(String),
    /// No installed kit with this id.
    #[error("kit not found: {0}")]
    NotFound(String),
    /// The kit (or its install source) exceeds declared permissions
    /// or the authorized project root.
    #[error("kit permission denied: {0}")]
    PermissionDenied(String),
    /// The underlying project store failed.
    #[error("kit store error: {0}")]
    Store(StoreError),
}

impl From<StoreError> for KitError {
    fn from(error: StoreError) -> Self {
        KitError::Store(error)
    }
}

impl From<ExtensionError> for KitError {
    fn from(error: ExtensionError) -> Self {
        match error {
            ExtensionError::DuplicateId(id) => KitError::DuplicateId(id.0),
            ExtensionError::NotFound(id) => KitError::NotFound(id.0),
            ExtensionError::PermissionDenied { .. } => {
                KitError::PermissionDenied(error.to_string())
            }
            other => KitError::InvalidManifest(other.to_string()),
        }
    }
}

/// Parse kit-manifest bytes.
pub fn parse_kit_manifest(bytes: &[u8]) -> Result<KitManifest, KitError> {
    serde_json::from_slice(bytes)
        .map_err(|e| KitError::InvalidManifest(format!("not a valid kit manifest: {e}")))
}

/// Validate identifiers, versions and package-relative asset paths.
pub(crate) fn validate_id(id: &str) -> Result<(), KitError> {
    let ok = !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
    if !ok {
        return Err(KitError::InvalidManifest(format!(
            "invalid kit id '{id}': expected [A-Za-z0-9._-], 1..=128 chars"
        )));
    }
    Ok(())
}

fn validate_asset_path(path: &str) -> Result<(), KitError> {
    let p = std::path::Path::new(path);
    let escapes = p.is_absolute()
        || p.components().any(|c| {
            matches!(
                c,
                std::path::Component::ParentDir
                    | std::path::Component::RootDir
                    | std::path::Component::Prefix(_)
            )
        });
    if path.is_empty() || escapes {
        return Err(KitError::InvalidManifest(format!(
            "kit asset path must be package-relative and stay inside the kit: '{path}'"
        )));
    }
    Ok(())
}

impl KitManifest {
    /// Structural validation, independent of host versions.
    pub fn validate(&self) -> Result<(), KitError> {
        validate_id(&self.id)?;
        if SemVer::parse(&self.version).is_none() {
            return Err(KitError::InvalidManifest(format!(
                "invalid kit version '{}': expected MAJOR.MINOR.PATCH",
                self.version
            )));
        }
        if self.required_domain_version.is_empty() {
            return Err(KitError::InvalidManifest(
                "required_domain_version must not be empty".to_string(),
            ));
        }
        if self.capabilities.is_empty() {
            return Err(KitError::InvalidManifest(
                "kit must declare at least one capability".to_string(),
            ));
        }
        for dep in &self.dependencies {
            validate_id(&dep.id)?;
            if let Some(min) = &dep.min_version {
                if SemVer::parse(min).is_none() {
                    return Err(KitError::InvalidManifest(format!(
                        "invalid dependency min_version '{min}' for '{}'",
                        dep.id
                    )));
                }
            }
        }
        for asset in &self.content.assets {
            validate_asset_path(&asset.path)?;
            if asset.logical_path.is_empty() {
                return Err(KitError::InvalidManifest(
                    "kit asset logical_path must not be empty".to_string(),
                ));
            }
        }
        Ok(())
    }

    /// Map this kit onto the existing extension model.
    pub fn to_extension_manifest(&self) -> Result<ExtensionManifest, KitError> {
        self.validate()?;
        let version = SemVer::parse(&self.version)
            .ok_or_else(|| KitError::InvalidManifest("unparsable version".to_string()))?;
        Ok(ExtensionManifest::new(
            ExtensionId::new(self.id.clone()),
            version,
            self.capabilities.clone(),
            self.permissions.clone(),
        ))
    }
}

fn semver_cmp(a: &SemVer, b: &SemVer) -> Ordering {
    (a.major, a.minor, a.patch).cmp(&(b.major, b.minor, b.patch))
}

/// Check host compatibility and dependencies against the versions
/// available in the registry plus already-installed kits. Pure:
/// runs before any state changes, so rejection is side-effect free.
pub fn check_compatibility(
    manifest: &KitManifest,
    available: &HashMap<String, SemVer>,
) -> Result<(), KitError> {
    if manifest.format_version != SUPPORTED_KIT_FORMAT_VERSION {
        return Err(KitError::Incompatible(format!(
            "kit '{}' needs manifest format_version {} but this host supports {}",
            manifest.id, manifest.format_version, SUPPORTED_KIT_FORMAT_VERSION
        )));
    }
    if manifest.required_domain_version != SUPPORTED_DOMAIN_VERSION {
        return Err(KitError::Incompatible(format!(
            "kit '{}' requires domain version '{}' but this host writes '{}'",
            manifest.id, manifest.required_domain_version, SUPPORTED_DOMAIN_VERSION
        )));
    }
    for dep in &manifest.dependencies {
        match available.get(&dep.id) {
            None => {
                return Err(KitError::Incompatible(format!(
                    "kit '{}' depends on '{}' which is not installed",
                    manifest.id, dep.id
                )));
            }
            Some(found) => {
                if let Some(min) = &dep.min_version {
                    let min_v = SemVer::parse(min).ok_or_else(|| {
                        KitError::InvalidManifest(format!("invalid dependency min_version '{min}'"))
                    })?;
                    if semver_cmp(found, &min_v) == Ordering::Less {
                        return Err(KitError::Incompatible(format!(
                            "kit '{}' depends on '{}' >= {} but {} is installed",
                            manifest.id, dep.id, min, found
                        )));
                    }
                }
            }
        }
    }
    Ok(())
}

/// Store path of an installed kit's persisted manifest.
pub fn installed_kit_path(id: &str) -> String {
    format!("{INSTALLED_KITS_PREFIX}{id}.kit.json")
}

/// Read every persisted kit manifest from the store, sorted by id.
pub fn read_installed_kits(store: &dyn ProjectStore) -> Result<Vec<KitManifest>, KitError> {
    let entries = store.list(INSTALLED_KITS_PREFIX)?;
    let mut kits = Vec::new();
    for entry in entries {
        if !entry.path.ends_with(".kit.json") {
            continue;
        }
        let bytes = store.read(&entry.path)?;
        let manifest = parse_kit_manifest(&bytes).map_err(|e| {
            KitError::InvalidManifest(format!("stored kit at '{}' is corrupt: {e}", entry.path))
        })?;
        manifest.validate()?;
        kits.push(manifest);
    }
    kits.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(kits)
}

/// Register every persisted kit into `registry` (session hydration).
pub fn hydrate_registry(
    store: &dyn ProjectStore,
    registry: &mut dyn ExtensionRegistryPort,
) -> Result<Vec<KitManifest>, KitError> {
    let kits = read_installed_kits(store)?;
    for kit in &kits {
        if registry.get(&kit.id).is_none() {
            registry.register(kit.to_extension_manifest()?)?;
        }
    }
    Ok(kits)
}

/// Install a kit from manifest bytes into the project store and the
/// extension registry. Rejection (invalid, duplicate, incompatible)
/// happens before any mutation; a store failure rolls the
/// registration back. Existing project documents are never modified.
pub fn install_kit(
    store: &dyn ProjectStore,
    registry: &mut dyn ExtensionRegistryPort,
    manifest_bytes: &[u8],
) -> Result<KitSummary, KitError> {
    let manifest = parse_kit_manifest(manifest_bytes)?;
    manifest.validate()?;

    let path = installed_kit_path(&manifest.id);
    if store.exists(&path)? || registry.get(&manifest.id).is_some() {
        return Err(KitError::DuplicateId(manifest.id.clone()));
    }

    // Available versions: registry entries (built-ins) + stored kits.
    let mut available: HashMap<String, SemVer> = HashMap::new();
    for summary in registry.list() {
        if let Some(v) = SemVer::parse(&summary.version) {
            available.insert(summary.id, v);
        }
    }
    for stored in read_installed_kits(store)? {
        if let Some(v) = SemVer::parse(&stored.version) {
            available.insert(stored.id, v);
        }
    }
    check_compatibility(&manifest, &available)?;

    let extension = manifest.to_extension_manifest()?;
    registry.register(extension)?;
    let bytes = {
        let mut text =
            serde_json::to_string_pretty(&manifest).expect("a KitManifest always serializes");
        text.push('\n');
        text.into_bytes()
    };
    if let Err(error) = store.write(&path, &bytes, true) {
        let _ = registry.unregister(&manifest.id);
        return Err(KitError::Store(error));
    }
    Ok(KitSummary::from(&manifest))
}

/// List installed kits, hydrating the registry from the store first.
pub fn list_kits(
    store: &dyn ProjectStore,
    registry: &mut dyn ExtensionRegistryPort,
) -> Result<Vec<KitSummary>, KitError> {
    Ok(hydrate_registry(store, registry)?
        .iter()
        .map(KitSummary::from)
        .collect())
}

/// Uninstall a kit: remove its persisted manifest and unregister it.
/// Project documents created with the kit are left untouched,
/// manual edits included.
///
/// Another installed kit that declares a dependency on this id
/// keeps its dependency satisfied (TASK-597, KIT-02): while such
/// a dependent exists the uninstall is refused with
/// [`KitError::Incompatible`] naming every dependent, and
/// nothing is removed — retire the dependents first.
pub fn uninstall_kit(
    store: &dyn ProjectStore,
    registry: &mut dyn ExtensionRegistryPort,
    id: &str,
) -> Result<(), KitError> {
    validate_id(id)?;
    let path = installed_kit_path(id);
    let stored = store.exists(&path)?;
    let registered = registry.get(id).is_some();
    if !stored && !registered {
        return Err(KitError::NotFound(id.to_string()));
    }
    let dependents: Vec<String> = read_installed_kits(store)?
        .iter()
        .filter(|kit| kit.id != id)
        .filter(|kit| kit.dependencies.iter().any(|dep| dep.id == id))
        .map(|kit| kit.id.clone())
        .collect();
    if !dependents.is_empty() {
        return Err(KitError::Incompatible(format!(
            "kit '{id}' cannot be uninstalled: installed kit(s) {} depend on it",
            dependents.join(", ")
        )));
    }
    if stored {
        store.delete(&path)?;
    }
    if registered {
        let _ = registry.unregister(id);
    }
    Ok(())
}

/// Does `manifest` grant `scope` in `area`? `Write` covers every
/// scope; `Propose` covers `Read`; `Subscribe` covers `Read`.
pub fn check_permission(
    manifest: &ExtensionManifest,
    area: &PermissionArea,
    scope: &PermissionScope,
) -> Result<(), ExtensionError> {
    let mut granted_label = "none".to_string();
    for permission in &manifest.permissions {
        if &permission.area != area {
            continue;
        }
        granted_label = format!("{:?}", permission.scope);
        let covers = permission.scope == *scope
            || permission.scope == PermissionScope::Write
            || (permission.scope == PermissionScope::Propose && *scope == PermissionScope::Read)
            || (permission.scope == PermissionScope::Subscribe && *scope == PermissionScope::Read);
        if covers {
            return Ok(());
        }
    }
    Err(ExtensionError::PermissionDenied {
        extension: manifest.id.0.clone(),
        area: format!("{area:?}"),
        scope_needed: format!("{scope:?}"),
        scope_granted: granted_label,
    })
}

/// Canonicalize `source` and require it to live inside the
/// authorized project directory. Returns the canonical source path
/// (a directory stays a directory; callers append `kit.json`).
#[cfg(not(target_arch = "wasm32"))]
pub fn ensure_source_within_project(
    project_dir: &std::path::Path,
    source: &std::path::Path,
) -> Result<std::path::PathBuf, KitError> {
    let root = project_dir.canonicalize().map_err(|e| {
        KitError::PermissionDenied(format!(
            "cannot canonicalize project dir '{}': {e}",
            project_dir.display()
        ))
    })?;
    let candidate = source.canonicalize().map_err(|e| {
        KitError::InvalidManifest(format!(
            "kit source '{}' is not readable: {e}",
            source.display()
        ))
    })?;
    if !candidate.starts_with(&root) {
        return Err(KitError::PermissionDenied(format!(
            "kit source '{}' is outside the authorized project dir '{}'",
            candidate.display(),
            root.display()
        )));
    }
    Ok(candidate)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::InMemoryProjectStore;
    use crate::extension::ExtensionRegistry;
    use editor_model::SceneDocument;
    use editor_model::extension::Capability;

    fn manifest_json(id: &str, version: &str, dependencies: serde_json::Value) -> Vec<u8> {
        serde_json::json!({
            "format_version": SUPPORTED_KIT_FORMAT_VERSION,
            "id": id,
            "version": version,
            "required_domain_version": SUPPORTED_DOMAIN_VERSION,
            "dependencies": dependencies,
            "capabilities": [{ "kind": "commands", "description": "test kit" }],
            "permissions": [
                { "area": "commands", "scope": "write" },
                { "area": "recipes", "scope": "read" }
            ],
            "content": {
                "functions": ["demo"],
                "recipes": ["platformer_jump"],
                "assets": [
                    { "logical_path": "characters/player", "path": "assets/player.actor.json" }
                ]
            }
        })
        .to_string()
        .into_bytes()
    }

    fn builtin_dep() -> serde_json::Value {
        serde_json::json!([{ "id": "builtin.logic-recipes", "min_version": "0.92.0" }])
    }

    fn scene_bytes() -> Vec<u8> {
        let doc = SceneDocument::default();
        let mut text = serde_json::to_string_pretty(&doc).unwrap();
        text.push('\n');
        text.into_bytes()
    }

    #[test]
    fn install_registers_stores_and_preserves_existing_scene() {
        let store = InMemoryProjectStore::new();
        store
            .write("scenes/main.scene.json", &scene_bytes(), true)
            .unwrap();
        let mut registry = ExtensionRegistry::with_builtins();

        let summary = install_kit(
            &store,
            &mut registry,
            &manifest_json("kit.test", "1.0.0", builtin_dep()),
        )
        .unwrap();
        assert_eq!(summary.id, "kit.test");

        let manifest = registry
            .get("kit.test")
            .expect("kit registered as extension");
        assert!(manifest.has_capability(&Capability::Commands));
        assert!(manifest.has_permission(&PermissionArea::Commands, &PermissionScope::Write));

        let stored = store.read(&installed_kit_path("kit.test")).unwrap();
        assert_eq!(parse_kit_manifest(&stored).unwrap().id, "kit.test");

        // Existing scene untouched and still parses identically.
        let after = store.read("scenes/main.scene.json").unwrap();
        assert_eq!(after, scene_bytes());
        let doc: SceneDocument = serde_json::from_slice(&after).unwrap();
        assert_eq!(doc.version, SUPPORTED_DOMAIN_VERSION);
    }

    #[test]
    fn incompatible_format_rejected_without_partial_state() {
        let store = InMemoryProjectStore::new();
        let mut registry = ExtensionRegistry::with_builtins();
        let mut bad = manifest_json("kit.bad-format", "1.0.0", builtin_dep());
        let text = String::from_utf8(bad.clone()).unwrap().replace(
            &format!("\"format_version\":{}", SUPPORTED_KIT_FORMAT_VERSION),
            "\"format_version\":999",
        );
        bad = text.into_bytes();

        let err = install_kit(&store, &mut registry, &bad).unwrap_err();
        assert!(matches!(err, KitError::Incompatible(_)), "got {err:?}");
        assert!(registry.get("kit.bad-format").is_none());
        assert!(!store.exists(&installed_kit_path("kit.bad-format")).unwrap());
        assert!(list_kits(&store, &mut registry).unwrap().is_empty());
    }

    #[test]
    fn incompatible_domain_rejected_without_partial_state() {
        let store = InMemoryProjectStore::new();
        let mut registry = ExtensionRegistry::with_builtins();
        let text = String::from_utf8(manifest_json("kit.bad-domain", "1.0.0", builtin_dep()))
            .unwrap()
            .replace(
                &format!(
                    "\"required_domain_version\":\"{}\"",
                    SUPPORTED_DOMAIN_VERSION
                ),
                "\"required_domain_version\":\"9.9\"",
            );

        let err = install_kit(&store, &mut registry, text.as_bytes()).unwrap_err();
        assert!(matches!(err, KitError::Incompatible(_)), "got {err:?}");
        assert!(registry.get("kit.bad-domain").is_none());
        assert!(!store.exists(&installed_kit_path("kit.bad-domain")).unwrap());
    }

    #[test]
    fn missing_and_too_old_dependencies_rejected_dependent_installs_after_base() {
        let store = InMemoryProjectStore::new();
        let mut registry = ExtensionRegistry::with_builtins();

        // Dependent before its base kit exists: rejected, no state.
        let dependent = manifest_json(
            "kit.dependent",
            "1.0.0",
            serde_json::json!([{ "id": "kit.base", "min_version": "1.0.0" }]),
        );
        let err = install_kit(&store, &mut registry, &dependent).unwrap_err();
        assert!(matches!(err, KitError::Incompatible(_)), "got {err:?}");
        assert!(!store.exists(&installed_kit_path("kit.dependent")).unwrap());

        install_kit(
            &store,
            &mut registry,
            &manifest_json("kit.base", "1.0.0", builtin_dep()),
        )
        .unwrap();

        // Too-old base version also rejects.
        let too_old = manifest_json(
            "kit.too-old",
            "1.0.0",
            serde_json::json!([{ "id": "kit.base", "min_version": "9.0.0" }]),
        );
        let err = install_kit(&store, &mut registry, &too_old).unwrap_err();
        assert!(matches!(err, KitError::Incompatible(_)), "got {err:?}");

        // Now the dependent installs against the stored base kit even
        // in a fresh registry (dep resolution reads the store).
        let mut fresh = ExtensionRegistry::with_builtins();
        install_kit(&store, &mut fresh, &dependent).unwrap();
        assert!(fresh.get("kit.dependent").is_some());
    }

    #[test]
    fn duplicate_install_rejected_original_intact() {
        let store = InMemoryProjectStore::new();
        let mut registry = ExtensionRegistry::with_builtins();
        let bytes = manifest_json("kit.dup", "1.0.0", builtin_dep());
        install_kit(&store, &mut registry, &bytes).unwrap();
        let first = store.read(&installed_kit_path("kit.dup")).unwrap();

        let err = install_kit(&store, &mut registry, &bytes).unwrap_err();
        assert!(matches!(err, KitError::DuplicateId(_)), "got {err:?}");
        assert_eq!(store.read(&installed_kit_path("kit.dup")).unwrap(), first);
    }

    #[test]
    fn uninstall_leaves_scene_valid_and_unlisted() {
        let store = InMemoryProjectStore::new();
        store
            .write("scenes/main.scene.json", &scene_bytes(), true)
            .unwrap();
        let mut registry = ExtensionRegistry::with_builtins();
        install_kit(
            &store,
            &mut registry,
            &manifest_json("kit.gone", "1.0.0", builtin_dep()),
        )
        .unwrap();

        uninstall_kit(&store, &mut registry, "kit.gone").unwrap();
        assert!(registry.get("kit.gone").is_none());
        assert!(!store.exists(&installed_kit_path("kit.gone")).unwrap());
        assert!(list_kits(&store, &mut registry).unwrap().is_empty());

        let after = store.read("scenes/main.scene.json").unwrap();
        assert_eq!(after, scene_bytes());
        let doc: SceneDocument = serde_json::from_slice(&after).unwrap();
        assert_eq!(doc.version, SUPPORTED_DOMAIN_VERSION);

        let err = uninstall_kit(&store, &mut registry, "kit.gone").unwrap_err();
        assert!(matches!(err, KitError::NotFound(_)), "got {err:?}");
    }

    #[test]
    fn permission_scopes_enforced() {
        let manifest = parse_kit_manifest(&manifest_json("kit.perm", "1.0.0", builtin_dep()))
            .unwrap()
            .to_extension_manifest()
            .unwrap();
        check_permission(
            &manifest,
            &PermissionArea::Commands,
            &PermissionScope::Write,
        )
        .unwrap();
        // Write covers Read; the recipes grant is read-only:
        check_permission(&manifest, &PermissionArea::Recipes, &PermissionScope::Read).unwrap();
        let err = check_permission(&manifest, &PermissionArea::Recipes, &PermissionScope::Write)
            .unwrap_err();
        assert!(
            matches!(err, ExtensionError::PermissionDenied { .. }),
            "got {err:?}"
        );
        let err = check_permission(&manifest, &PermissionArea::Project, &PermissionScope::Write)
            .unwrap_err();
        assert!(
            matches!(err, ExtensionError::PermissionDenied { .. }),
            "got {err:?}"
        );
    }

    #[test]
    fn invalid_manifests_rejected() {
        let store = InMemoryProjectStore::new();
        let mut registry = ExtensionRegistry::with_builtins();
        let escaping = String::from_utf8(manifest_json("kit.escape", "1.0.0", builtin_dep()))
            .unwrap()
            .replace("assets/player.actor.json", "../outside.json");
        let err = install_kit(&store, &mut registry, escaping.as_bytes()).unwrap_err();
        assert!(matches!(err, KitError::InvalidManifest(_)), "got {err:?}");
        let err = install_kit(&store, &mut registry, b"not json").unwrap_err();
        assert!(matches!(err, KitError::InvalidManifest(_)), "got {err:?}");
        assert!(list_kits(&store, &mut registry).unwrap().is_empty());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn source_outside_project_dir_denied() {
        let crate_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let inside = crate_dir.join("Cargo.toml");
        let outside = crate_dir.join("../..").join("Cargo.toml");
        ensure_source_within_project(&crate_dir, &inside).unwrap();
        let err = ensure_source_within_project(&crate_dir, &outside).unwrap_err();
        assert!(matches!(err, KitError::PermissionDenied(_)), "got {err:?}");
    }

    #[test]
    fn shipped_platformer_kit_manifest_is_valid_and_satisfied() {
        let kit_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("kits/platformer");
        let bytes = std::fs::read(kit_dir.join("kit.json")).expect("shipped kit.json readable");
        let manifest = parse_kit_manifest(&bytes).unwrap();
        manifest.validate().unwrap();
        assert_eq!(manifest.id, "kit.platformer");
        for asset in &manifest.content.assets {
            assert!(
                kit_dir.join(&asset.path).is_file(),
                "kit asset missing on disk: {}",
                asset.path
            );
        }
        // Its declared dependency resolves against the built-in registry.
        let registry = ExtensionRegistry::with_builtins();
        let available: HashMap<String, SemVer> = registry
            .list()
            .iter()
            .filter_map(|s| SemVer::parse(&s.version).map(|v| (s.id.clone(), v)))
            .collect();
        check_compatibility(&manifest, &available).unwrap();
    }
}
