//! Asset Factory — AI/provider-backed asset candidates with
//! explicit approval before publication (TASK-228,
//! composable-studio C22).
//!
//! A *provider* turns `(kind, prompt, seed, parameters, art
//! profile)` into candidate bytes. A candidate is **never**
//! published automatically: generation only records a
//! [`AssetCandidate`] in `Pending` state, and publication happens
//! exclusively through [`AssetFactory::approve`], which hands the
//! bytes to the existing C02 recipe registry
//! (`RecipeRegistry::regenerate`, atomic publication, fingerprint
//! — TASK-208). Rejection records reviewer + reason
//! ([`AssetFactory::reject`]) and the candidate can never be
//! approved afterwards. This module adds no parallel tracker,
//! runtime or registry: discovery registers providers as ordinary
//! extension manifests in the shared extension registry (the C09
//! pattern), execution budgets/cancellation reuse the C09
//! [`CancellationToken`] and [`GeneratorBudget`] shape, and the
//! per-period call/byte ledger mirrors the ai-proxy budget model
//! (TASK-199: per-session/per-process call and token ceilings in
//! `crates/ai-proxy/src/config.rs`) without depending on the
//! `ai-proxy` crate — `editor-application` intentionally does not
//! pull the proxy's HTTP-server stack.
//!
//! Parameter composition is semantic and deterministic
//! (TASK-431): the art-profile base for the producing provider
//! is the low-precedence layer and the caller's parameters are
//! the high-precedence layer, overlaid key-by-key at the top
//! level (no deep merge). [`compose_parameters`] is the single
//! pure rule behind every generation, offline fallback and
//! batch import; the resulting [`EffectiveParameters`] feeds
//! both the provider request and the recorded
//! [`ProvenanceRecord`] (values plus the winning layer per
//! key), so the reported provenance is exactly what won.
//!
//! Offline behaviour is a declared policy, not an accident:
//! [`OfflinePolicy::FailClosed`] (default) surfaces a typed
//! [`AssetFactoryError::MissingCredential`] /
//! [`AssetFactoryError::Unreachable`] and creates no candidate;
//! [`OfflinePolicy::FallbackProcedural`] degrades to the local
//! procedural provider for the kind (fake-class bytes: for audio
//! the shipped C20 synth of `gen.audio.synth`, for image/
//! animation a deterministic seeded expansion) and records
//! `fallback_used` + reason in the provenance.
//!
//! Credentials live **outside** the repo, the store and every
//! serialization: a provider only ever carries a
//! [`CredentialRef`] (environment-variable name or external file
//! path). The secret is resolved at call time, travels only in
//! the outbound `Authorization` header, and is redacted from
//! error messages. Tests assert the configured secret appears in
//! no serialized candidate/provider/ledger payload.
//!
//! Environment probe (2026-12-23, this machine): no ComfyUI
//! listening on the habitual ports (`8188`/`8000`/`7860` refused;
//! only a stale `~/.config/comfy-cli` config dir, no binary, no
//! `~/ComfyUI`), no `OPENAI_API_KEY`/provider endpoint configured,
//! and ports `8080`/`18080` belong to unrelated local apps. The
//! real provider shipped here is therefore the generic HTTP
//! client ([`HttpProvider`]): configurable by endpoint URL +
//! [`CredentialRef`], speaking `http://` (loopback/local services
//! such as a future ComfyUI shim) through [`StdHttpTransport`];
//! `https://` endpoints are a typed error until a TLS transport
//! is injected. The live call against a real third-party
//! endpoint is **NOT_RUN** (no reachable authorized endpoint on
//! this machine); the client is exercised end-to-end against a
//! loopback mock server in tests.
//!
//! Surface parity (honest scope): CLI + SDK through the shared
//! `scene_cli` dispatch (`asset-provider-list`,
//! `asset-candidate-list`, `asset-generate`, `asset-approve`,
//! `asset-reject`, `asset-import-batch`; the persistent SDK
//! server carries the same dispatch unchanged). GUI, DSL,
//! WebMCP, MCP and Code Mode are **NOT_RUN** in this slice:
//! there is no GUI session seam for candidates yet, and the
//! MCP/Code Mode catalog wiring in `editor-protocol` (inventory
//! + passports + generated `capabilities.json`) is deliberately
//! not half-added here — the CLI commands are the exact dispatch
//! a future catalog entry would reuse.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::Duration;

use editor_model::extension::{
    Capability, CapabilityDescriptor, ExtensionId, ExtensionManifest, Permission, PermissionArea,
    PermissionScope, SemVer,
};
use editor_model::ids::AssetId;
use editor_model::ports::ExtensionRegistryPort;
use editor_model::principal::Principal;
use editor_model::recipes::{
    DerivativeBinding, DerivativeId, PublishOutcome, RecipeContext, RecipeDefinition, RecipeError,
    RecipeExecutor, RecipeId, RecipeRegistry,
};
use editor_model::revision::revision_of_bytes;
use editor_model::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::generator::CancellationToken;
use crate::ports::project_store::{ProjectStore, StoreError};

/// Store prefix for Asset Factory state (candidates, ledger,
/// profiles, recipe registry snapshot).
pub const ASSET_FACTORY_PREFIX: &str = "asset-factory/";
/// Hard cap for one candidate regardless of declared budgets.
pub const MAX_CANDIDATE_BYTES: usize = editor_model::MAX_CANDIDATE_BYTES;
/// Default per-provider call budget.
pub const DEFAULT_TIMEOUT_MS: u64 = 30_000;

/// Asset kind a provider produces / a profile targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AssetKind {
    /// Still image (sprite, texture, icon…).
    Image,
    /// Audio (SFX, loop, voice placeholder…).
    Audio,
    /// Animation (sprite strip, flipbook…).
    Animation,
}

impl AssetKind {
    /// Lowercase wire token (`"image"` / `"audio"` / `"animation"`).
    pub fn as_str(&self) -> &'static str {
        match self {
            AssetKind::Image => "image",
            AssetKind::Audio => "audio",
            AssetKind::Animation => "animation",
        }
    }

    /// Parse a wire token; anything else is `None`.
    pub fn parse(token: &str) -> Option<Self> {
        match token {
            "image" => Some(AssetKind::Image),
            "audio" => Some(AssetKind::Audio),
            "animation" => Some(AssetKind::Animation),
            _ => None,
        }
    }

    /// Kind inferred from a file-name extension (batch import).
    /// Unknown extensions are `None` — the caller records a
    /// per-entry error instead of guessing.
    pub fn from_extension(ext: &str) -> Option<Self> {
        match ext.to_ascii_lowercase().as_str() {
            "png" | "jpg" | "jpeg" | "webp" | "bmp" => Some(AssetKind::Image),
            "wav" | "ogg" | "mp3" | "flac" => Some(AssetKind::Audio),
            "gif" | "apng" => Some(AssetKind::Animation),
            _ => None,
        }
    }
}

/// Execution class of a provider, recorded in provenance so a
/// reviewer (and C24 Asset Doctor later) can tell a deterministic
/// fake from a network call without trusting the id string.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProviderClass {
    /// Deterministic offline fake (tests, previews). Never network.
    Fake,
    /// Local procedural generation (offline fallback target).
    Procedural,
    /// Real network provider (HTTP client; credential-gated).
    Http,
    /// Batch import of pre-existing files (no generation).
    BatchImport,
}

impl ProviderClass {
    /// Lowercase wire token.
    pub fn as_str(&self) -> &'static str {
        match self {
            ProviderClass::Fake => "fake",
            ProviderClass::Procedural => "procedural",
            ProviderClass::Http => "http",
            ProviderClass::BatchImport => "batch-import",
        }
    }
}

/// Declared budget of one provider: per-run wall-clock and output
/// size (the C09 `GeneratorBudget` shape) plus optional
/// per-period ceilings (the ai-proxy TASK-199 model: accumulated
/// calls/bytes per provider id, enforced by the factory ledger
/// before every call).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderBudget {
    /// Wall-clock budget in milliseconds (cancellation deadline).
    pub timeout_ms: u64,
    /// Maximum candidate size in bytes per run.
    pub max_output_bytes: usize,
    /// Maximum calls per provider per period (`None` = unbounded).
    #[serde(default)]
    pub max_calls_per_period: Option<u64>,
    /// Maximum accumulated candidate bytes per period.
    #[serde(default)]
    pub max_bytes_per_period: Option<u64>,
}

impl Default for ProviderBudget {
    fn default() -> Self {
        Self {
            timeout_ms: DEFAULT_TIMEOUT_MS,
            max_output_bytes: MAX_CANDIDATE_BYTES,
            max_calls_per_period: None,
            max_bytes_per_period: None,
        }
    }
}

/// Reference to a credential held **outside** the repo/store.
/// Only the reference (env var name / external file path) is ever
/// stored or serialized — never the secret itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "source", rename_all = "lowercase")]
pub enum CredentialRef {
    /// Read the secret from this environment variable at call time.
    EnvVar {
        /// Environment variable name (e.g. `ASSET_FACTORY_API_KEY`).
        name: String,
    },
    /// Read the secret (trimmed) from this file at call time.
    /// Intended for files outside the repository (e.g. under
    /// `~/.config/...`); the path is stored, the content is not.
    File {
        /// Absolute or home-relative path of the secret file.
        path: String,
    },
}

impl CredentialRef {
    /// Short, secret-free description for summaries/diagnostics.
    pub fn describe(&self) -> String {
        match self {
            CredentialRef::EnvVar { name } => format!("env:{name}"),
            CredentialRef::File { path } => format!("file:{path}"),
        }
    }

    /// Resolve the current secret. Missing/empty material is a
    /// typed [`AssetFactoryError::MissingCredential`]; the caller
    /// must not place the returned value in any persisted output.
    pub fn resolve(&self) -> Result<String, AssetFactoryError> {
        let raw = match self {
            CredentialRef::EnvVar { name } => {
                std::env::var(name).map_err(|_| AssetFactoryError::MissingCredential {
                    reference: self.describe(),
                    message: format!(
                        "credential source env:{name} is not set; export {name} outside \
                         the repo/sandbox or configure the offline policy"
                    ),
                })?
            }
            CredentialRef::File { path } => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    std::fs::read_to_string(path).map_err(|e| {
                        AssetFactoryError::MissingCredential {
                            reference: self.describe(),
                            message: format!(
                                "cannot read credential file {path}: {e}; refusing to call \
                                 the provider without credentials"
                            ),
                        }
                    })?
                }
                #[cfg(target_arch = "wasm32")]
                {
                    let _ = path;
                    return Err(AssetFactoryError::MissingCredential {
                        reference: self.describe(),
                        message: "file credentials are not supported on wasm32".to_string(),
                    });
                }
            }
        };
        let secret = raw.trim().to_string();
        if secret.is_empty() {
            return Err(AssetFactoryError::MissingCredential {
                reference: self.describe(),
                message: format!(
                    "credential source {} resolved to an empty secret; refusing blank credentials",
                    self.describe()
                ),
            });
        }
        Ok(secret)
    }
}

/// Errors from provider resolution, generation, approval and
/// batch import. Every variant is typed: unknown ids, missing
/// credentials, unreachable endpoints, budget/cancellation and
/// invalid state never panic and never create a candidate.
#[derive(Debug, thiserror::Error)]
pub enum AssetFactoryError {
    /// No provider with this id is registered.
    #[error(
        "unknown asset provider '{0}'; register it with AssetFactory::register_provider or check provider-list"
    )]
    UnknownProvider(String),
    /// No art profile with this name is registered.
    #[error("unknown art profile '{0}'; register it with AssetFactory::register_profile")]
    UnknownProfile(String),
    /// A profile (or provider id/budget) failed validation.
    /// Nothing was registered or executed.
    #[error("invalid asset factory definition: {0}")]
    InvalidDefinition(String),
    /// The request kind, profile kind and provider capabilities
    /// disagree.
    #[error("kind mismatch: {0}")]
    KindMismatch(String),
    /// A request is malformed (missing seed, empty reject reason…).
    #[error("invalid asset factory request: {0}")]
    InvalidRequest(String),
    /// The provider requires a credential but none resolves.
    /// No network call was made.
    #[error("missing credential for provider: {message} (reference: {reference})")]
    MissingCredential {
        /// Secret-free credential reference description.
        reference: String,
        /// Human-readable diagnostic (never contains the secret).
        message: String,
    },
    /// The endpoint could not be reached (DNS/connect/timeout).
    /// No candidate was created by this provider.
    #[error("provider endpoint unreachable at {endpoint}: {message}")]
    Unreachable {
        /// Endpoint URL with any query string stripped.
        endpoint: String,
        /// Transport diagnostic (secret-redacted).
        message: String,
    },
    /// The endpoint answered with a non-2xx status.
    #[error("provider endpoint {endpoint} returned HTTP {status}: {message}")]
    HttpStatus {
        /// Endpoint URL with any query string stripped.
        endpoint: String,
        /// HTTP status code.
        status: u16,
        /// Redacted, truncated response snippet.
        message: String,
    },
    /// The declared budget stopped the run: period ledger limit,
    /// per-run output size, or the cooperative cancellation
    /// deadline. Any previously approved publication is intact
    /// (C02 atomicity); no new candidate was recorded for the
    /// failing call.
    #[error("asset provider budget exceeded: {message}")]
    BudgetExceeded {
        /// Human-readable budget diagnostic naming the limit.
        message: String,
    },
    /// Cooperative cancellation: the token was cancelled or its
    /// deadline passed between provider steps.
    #[error("asset generation cancelled: {message}")]
    Cancelled {
        /// Human-readable cancellation diagnostic.
        message: String,
    },
    /// Offline degradation was required but the policy is
    /// fail-closed, or no procedural provider is registered for
    /// the kind.
    #[error("offline: {0}")]
    OfflineUnavailable(String),
    /// The provider itself failed to produce a candidate.
    #[error("asset provider failed: {0}")]
    ProviderFailed(String),
    /// No candidate with this id exists.
    #[error("asset candidate not found: {0}")]
    CandidateNotFound(String),
    /// The candidate is not in the required state for this
    /// operation (e.g. approving a rejected candidate).
    #[error("invalid candidate state: {0}")]
    InvalidState(String),
    /// The underlying project store failed.
    #[error("asset factory store error: {0}")]
    Store(StoreError),
    /// The C02 recipe registry rejected the publication.
    #[error("asset publication failed: {0}")]
    Recipe(RecipeError),
}

impl From<StoreError> for AssetFactoryError {
    fn from(error: StoreError) -> Self {
        AssetFactoryError::Store(error)
    }
}

impl From<RecipeError> for AssetFactoryError {
    fn from(error: RecipeError) -> Self {
        AssetFactoryError::Recipe(error)
    }
}

/// What happens when a network provider cannot be used (missing
/// credential or unreachable endpoint). Declared per factory and
/// recorded in provenance when the fallback fires.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OfflinePolicy {
    /// Typed error, no candidate (`MissingCredential`/`Unreachable`).
    #[default]
    FailClosed,
    /// Degrade to the registered `procedural.<kind>` provider and
    /// mark the candidate `fallback_used` with the reason.
    FallbackProcedural,
}

/// Declared capabilities of a provider (discovery payload).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderCapabilities {
    /// Asset kinds this provider can produce.
    pub kinds: Vec<AssetKind>,
    /// Execution class (fake/procedural/http).
    pub class: ProviderClass,
    /// Whether generation needs outbound network.
    pub requires_network: bool,
    /// Whether generation needs a resolved credential.
    pub requires_credential: bool,
}

/// One generation request handed to a provider (effective
/// parameters already merged with the art profile).
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderRequest {
    /// Requested asset kind.
    pub kind: AssetKind,
    /// Free-form prompt, if the caller supplied one.
    pub prompt: Option<String>,
    /// Mandatory seed (determinism anchor for fake/procedural).
    pub seed: u64,
    /// Effective parameters (profile base overlaid by the caller).
    /// Always a JSON object: see [`compose_parameters`] for the
    /// layer-shape and precedence rules.
    pub parameters: Value,
}

/// Raw provider output before provenance is attached.
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderOutput {
    /// Candidate bytes.
    pub bytes: Vec<u8>,
    /// Provider-reported model/version, if any.
    pub model_version: Option<String>,
    /// Effective parameters echoed by the provider.
    pub parameters: Value,
}

/// An asset provider: the C22 counterpart of a C09 native
/// generator entry, specialized for (prompt, profile, credential)
/// inputs and candidate-only output (publication is the
/// factory's separate approval step).
pub trait AssetProvider: Send + Sync {
    /// Stable provider id (`fake.image`, `http.image`, …).
    fn id(&self) -> &str;
    /// Declared capabilities.
    fn capabilities(&self) -> ProviderCapabilities;
    /// Declared budget.
    fn budget(&self) -> ProviderBudget;
    /// Credential reference, if any. Never the secret itself.
    fn credential_ref(&self) -> Option<&CredentialRef> {
        None
    }
    /// Secret-free endpoint description for discovery summaries
    /// (HTTP providers override; offline providers keep `None`).
    fn endpoint_summary(&self) -> Option<String> {
        None
    }
    /// Produce candidate bytes, honouring `token` between steps.
    fn generate(
        &self,
        request: &ProviderRequest,
        token: &CancellationToken,
    ) -> Result<ProviderOutput, AssetFactoryError>;
}

fn check_token(token: &CancellationToken, provider_id: &str) -> Result<(), AssetFactoryError> {
    if token.is_cancelled() {
        return Err(AssetFactoryError::Cancelled {
            message: format!(
                "provider '{provider_id}' cancelled or deadline reached between generation steps"
            ),
        });
    }
    Ok(())
}

/// Replace every occurrence of `secret` in `text` (error hygiene:
/// a misbehaving endpoint must not bounce the credential back
/// into logs or stored diagnostics).
fn redact(secret: &str, text: &str) -> String {
    if secret.is_empty() {
        text.to_string()
    } else {
        text.replace(secret, "[redacted]")
    }
}

/// Endpoint URL safe for diagnostics: query string stripped (keys
/// sometimes travel there; they must not enter provenance/logs).
fn endpoint_for_diagnostics(url: &str) -> String {
    match url.split_once('?') {
        Some((base, _)) => base.to_string(),
        None => url.to_string(),
    }
}

// ─────────────────────────────────────────────────────────────────────
// Deterministic fake / procedural provider (offline, no network)
// ─────────────────────────────────────────────────────────────────────

/// Deterministic offline provider. The same
/// `(kind, prompt, seed, effective parameters)` always produces
/// byte-identical candidate bytes (asserted hash-twice in tests).
/// Audio delegates to the shipped C20 synth
/// (`gen.audio.synth` pipeline) so procedural audio candidates are
/// real consumable WAV; image/animation produce a seeded
/// SHA-256-chained expansion with a kind header (explicitly fake
/// bytes — a reviewer must reject them for shipping, which is
/// exactly what the approval gate is for). `size_bytes` in the
/// parameters (clamped to 16..=MAX_CANDIDATE_BYTES, default 1024)
/// sizes the expansion for image/animation.
#[derive(Debug, Clone)]
pub struct FakeProvider {
    id: String,
    kinds: Vec<AssetKind>,
    class: ProviderClass,
    budget: ProviderBudget,
}

impl FakeProvider {
    /// A fake-class provider for `kinds`.
    pub fn new(id: impl Into<String>, kinds: Vec<AssetKind>) -> Self {
        Self {
            id: id.into(),
            kinds,
            class: ProviderClass::Fake,
            budget: ProviderBudget::default(),
        }
    }

    /// A procedural-class provider (offline fallback target).
    pub fn procedural(id: impl Into<String>, kinds: Vec<AssetKind>) -> Self {
        Self {
            id: id.into(),
            kinds,
            class: ProviderClass::Procedural,
            budget: ProviderBudget::default(),
        }
    }

    /// Override the declared budget.
    pub fn with_budget(mut self, budget: ProviderBudget) -> Self {
        self.budget = budget;
        self
    }
}

fn expand_seeded(material: &[u8], len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(len);
    let mut counter: u64 = 0;
    while out.len() < len {
        let mut hasher = Sha256::new();
        hasher.update(material);
        hasher.update(counter.to_le_bytes());
        out.extend(hasher.finalize());
        counter += 1;
    }
    out.truncate(len);
    out
}

impl AssetProvider for FakeProvider {
    fn id(&self) -> &str {
        &self.id
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            kinds: self.kinds.clone(),
            class: self.class,
            requires_network: false,
            requires_credential: false,
        }
    }

    fn budget(&self) -> ProviderBudget {
        self.budget.clone()
    }

    fn generate(
        &self,
        request: &ProviderRequest,
        token: &CancellationToken,
    ) -> Result<ProviderOutput, AssetFactoryError> {
        check_token(token, &self.id)?;
        let bytes = if request.kind == AssetKind::Audio {
            let sound = super::generator::audio_synth::render_audio_sound(
                request.seed,
                &request.parameters,
            )
            .map_err(|e| {
                AssetFactoryError::ProviderFailed(format!("procedural audio synth: {e}"))
            })?;
            sound.wav_bytes
        } else {
            let params_json =
                serde_json::to_string(&request.parameters).unwrap_or_else(|_| "null".to_string());
            let mut material = Vec::new();
            material.extend(request.seed.to_le_bytes());
            material.extend(request.kind.as_str().as_bytes());
            material.extend(request.prompt.as_deref().unwrap_or("").as_bytes());
            material.extend(params_json.as_bytes());
            let size = request
                .parameters
                .get("size_bytes")
                .and_then(Value::as_u64)
                .unwrap_or(1024)
                .clamp(16, MAX_CANDIDATE_BYTES as u64) as usize;
            let mut out = format!("AF-{:?}/{}\n", self.class, request.kind.as_str()).into_bytes();
            out.extend(expand_seeded(&material, size));
            check_token(token, &self.id)?;
            out
        };
        check_token(token, &self.id)?;
        Ok(ProviderOutput {
            bytes,
            model_version: Some(format!("{}-deterministic-v1", self.class.as_str())),
            parameters: request.parameters.clone(),
        })
    }
}

// ─────────────────────────────────────────────────────────────────────
// HTTP transport + real provider
// ─────────────────────────────────────────────────────────────────────

/// One HTTP response from the transport layer.
#[derive(Debug, Clone, PartialEq)]
pub struct HttpResponse {
    /// HTTP status code.
    pub status: u16,
    /// Raw response body bytes.
    pub body: Vec<u8>,
}

/// Injectable HTTP transport (tests substitute a mock; production
/// uses [`StdHttpTransport`] on native). Implementations must
/// never include request headers (which carry credentials) in
/// error strings.
pub trait HttpTransport: Send + Sync {
    /// POST `body` to `url` with `headers`, bounded by `timeout_ms`.
    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
        timeout_ms: u64,
    ) -> Result<HttpResponse, String>;
}

/// Minimal std-only HTTP/1.1 client for `http://` endpoints
/// (loopback/local services such as ComfyUI). `https://` is a
/// typed transport error: no TLS stack is added to
/// `editor-application`; inject a custom [`HttpTransport`] for
/// TLS endpoints.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, Copy, Default)]
pub struct StdHttpTransport;

#[cfg(not(target_arch = "wasm32"))]
impl HttpTransport for StdHttpTransport {
    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
        timeout_ms: u64,
    ) -> Result<HttpResponse, String> {
        use std::io::{Read, Write};
        use std::net::ToSocketAddrs;

        let Some(rest) = url.strip_prefix("http://") else {
            return Err(
                "https:// endpoints are not supported by StdHttpTransport (no TLS stack in \
                 editor-application); configure an http:// loopback endpoint (e.g. a local \
                 ComfyUI at http://127.0.0.1:8188) or inject a TLS HttpTransport"
                    .to_string(),
            );
        };
        let (authority, path) = match rest.split_once('/') {
            Some((a, p)) => (a, format!("/{p}")),
            None => (rest, "/".to_string()),
        };
        if authority.contains('@') {
            return Err(
                "endpoint URLs with embedded userinfo are refused; use a CredentialRef instead"
                    .to_string(),
            );
        }
        let host_port = if authority.contains(':') {
            authority.to_string()
        } else {
            format!("{authority}:80")
        };
        let mut addrs = host_port
            .to_socket_addrs()
            .map_err(|e| format!("cannot resolve {authority}: {e}"))?;
        let addr = addrs
            .next()
            .ok_or_else(|| format!("cannot resolve {authority}: no addresses"))?;
        let timeout = Duration::from_millis(timeout_ms.max(1));
        let mut stream = std::net::TcpStream::connect_timeout(&addr, timeout)
            .map_err(|e| format!("connect to {authority} failed: {e}"))?;
        stream
            .set_read_timeout(Some(timeout))
            .map_err(|e| format!("set read timeout failed: {e}"))?;
        stream
            .set_write_timeout(Some(timeout))
            .map_err(|e| format!("set write timeout failed: {e}"))?;
        let mut request = format!(
            "POST {path} HTTP/1.1\r\nHost: {authority}\r\nContent-Length: {}\r\nConnection: close\r\n",
            body.len()
        );
        for (name, value) in headers {
            request.push_str(&format!("{name}: {value}\r\n"));
        }
        request.push_str("\r\n");
        stream
            .write_all(request.as_bytes())
            .and_then(|()| stream.write_all(body))
            .map_err(|e| format!("send request to {authority} failed: {e}"))?;
        let mut raw = Vec::new();
        stream
            .read_to_end(&mut raw)
            .map_err(|e| format!("read response from {authority} failed: {e}"))?;
        parse_http_response(&raw).ok_or_else(|| format!("malformed HTTP response from {authority}"))
    }
}

/// Parse a `Connection: close` HTTP response (status line +
/// headers + body; chunked transfer decoding included).
#[cfg(not(target_arch = "wasm32"))]
fn parse_http_response(raw: &[u8]) -> Option<HttpResponse> {
    let header_end = raw.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = std::str::from_utf8(&raw[..header_end]).ok()?;
    let status: u16 = head
        .lines()
        .next()?
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()?;
    let mut body = raw[header_end + 4..].to_vec();
    let chunked = head.lines().any(|l| {
        l.to_ascii_lowercase().starts_with("transfer-encoding:")
            && l.to_ascii_lowercase().contains("chunked")
    });
    if chunked {
        let mut decoded = Vec::new();
        let mut rest: &[u8] = &body;
        loop {
            let line_end = rest.windows(2).position(|w| w == b"\r\n")?;
            let size_str = std::str::from_utf8(&rest[..line_end]).ok()?;
            let size = usize::from_str_radix(size_str.trim(), 16).ok()?;
            let start = line_end + 2;
            if size == 0 {
                break;
            }
            if rest.len() < start + size {
                return None;
            }
            decoded.extend(&rest[start..start + size]);
            rest = &rest[(start + size).min(rest.len())..];
            if rest.starts_with(b"\r\n") {
                rest = &rest[2..];
            }
        }
        body = decoded;
    }
    Some(HttpResponse { status, body })
}

/// Configuration of the real HTTP provider. Contains the endpoint
/// URL and a [`CredentialRef`] only — never a secret value — so a
/// config serialized for SDK/MCP consumers stays safe by
/// construction.
#[derive(Debug, Clone)]
pub struct HttpProviderConfig {
    /// Provider id (`http.image`, `comfy.local`, …).
    pub id: String,
    /// Kinds this endpoint can produce.
    pub kinds: Vec<AssetKind>,
    /// Full endpoint URL the JSON request is POSTed to (placeholders
    /// in examples, e.g. `http://127.0.0.1:8188/prompt` for a local
    /// ComfyUI shim).
    pub endpoint_url: String,
    /// Credential reference resolved at call time, if the endpoint
    /// needs one. `None` = anonymous local endpoint.
    pub credential: Option<CredentialRef>,
    /// Configured model/version label used when the endpoint does
    /// not report one in its response.
    pub model_version: Option<String>,
    /// Declared budget.
    pub budget: ProviderBudget,
}

impl HttpProviderConfig {
    /// Minimal config: no credential, default budget, no model label.
    pub fn new(
        id: impl Into<String>,
        kinds: Vec<AssetKind>,
        endpoint_url: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            kinds,
            endpoint_url: endpoint_url.into(),
            credential: None,
            model_version: None,
            budget: ProviderBudget::default(),
        }
    }

    /// Attach a credential reference.
    pub fn with_credential(mut self, credential: CredentialRef) -> Self {
        self.credential = Some(credential);
        self
    }

    /// Attach a configured model/version label.
    pub fn with_model_version(mut self, model_version: impl Into<String>) -> Self {
        self.model_version = Some(model_version.into());
        self
    }

    /// Override the declared budget.
    pub fn with_budget(mut self, budget: ProviderBudget) -> Self {
        self.budget = budget;
        self
    }
}

/// The real provider: generic JSON-over-HTTP client.
///
/// Wire contract (documented so any local shim — including a
/// ComfyUI adapter — can implement it): POST
/// `{"kind","prompt","seed","parameters"}` as JSON (with
/// `Authorization: Bearer <secret>` when a credential resolves).
/// A 2xx response is either JSON carrying `data_base64` (preferred),
/// `data_hex`, or string `data`, plus optional `model` /
/// `model_version`; or a raw body whose bytes are the candidate.
/// Non-2xx, transport failure and missing credentials are typed
/// errors before any candidate exists.
pub struct HttpProvider {
    config: HttpProviderConfig,
    transport: Arc<dyn HttpTransport>,
}

impl HttpProvider {
    /// Provider over an injected transport (tests, TLS stacks).
    pub fn with_transport(config: HttpProviderConfig, transport: Arc<dyn HttpTransport>) -> Self {
        Self { config, transport }
    }

    /// Secret-free endpoint description for summaries.
    pub fn endpoint_for_summary(&self) -> String {
        endpoint_for_diagnostics(&self.config.endpoint_url)
    }

    fn endpoint_summary_impl(&self) -> Option<String> {
        Some(self.endpoint_for_summary())
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl HttpProvider {
    /// Provider over the std HTTP transport (native `http://`).
    pub fn new(config: HttpProviderConfig) -> Self {
        Self::with_transport(config, Arc::new(StdHttpTransport))
    }
}

impl AssetProvider for HttpProvider {
    fn id(&self) -> &str {
        &self.config.id
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            kinds: self.config.kinds.clone(),
            class: ProviderClass::Http,
            requires_network: true,
            requires_credential: self.config.credential.is_some(),
        }
    }

    fn budget(&self) -> ProviderBudget {
        self.config.budget.clone()
    }

    fn credential_ref(&self) -> Option<&CredentialRef> {
        self.config.credential.as_ref()
    }

    fn endpoint_summary(&self) -> Option<String> {
        self.endpoint_summary_impl()
    }

    fn generate(
        &self,
        request: &ProviderRequest,
        token: &CancellationToken,
    ) -> Result<ProviderOutput, AssetFactoryError> {
        check_token(token, &self.config.id)?;
        // Resolve credentials BEFORE any network call; a missing
        // credential is typed and the transport is never touched.
        let secret = match &self.config.credential {
            Some(reference) => Some(reference.resolve()?),
            None => None,
        };
        let mut headers: Vec<(String, String)> =
            vec![("Content-Type".to_string(), "application/json".to_string())];
        if let Some(secret_value) = &secret {
            headers.push((
                "Authorization".to_string(),
                format!("Bearer {secret_value}"),
            ));
        }
        let body = serde_json::to_vec(&serde_json::json!({
            "kind": request.kind.as_str(),
            "prompt": request.prompt,
            "seed": request.seed,
            "parameters": request.parameters,
        }))
        .expect("provider request always serializes");
        let endpoint = endpoint_for_diagnostics(&self.config.endpoint_url);
        let response = self
            .transport
            .post(
                &self.config.endpoint_url,
                &headers,
                &body,
                self.config.budget.timeout_ms,
            )
            .map_err(|message| AssetFactoryError::Unreachable {
                endpoint: endpoint.clone(),
                message: secret
                    .as_deref()
                    .map(|s| redact(s, &message))
                    .unwrap_or(message),
            })?;
        check_token(token, &self.config.id)?;
        if !(200..300).contains(&response.status) {
            let snippet: String = String::from_utf8_lossy(&response.body)
                .chars()
                .take(200)
                .collect();
            return Err(AssetFactoryError::HttpStatus {
                endpoint,
                status: response.status,
                message: secret
                    .as_deref()
                    .map(|s| redact(s, &snippet))
                    .unwrap_or(snippet),
            });
        }
        let (bytes, model_version) = decode_http_body(&response.body).ok_or_else(|| {
            AssetFactoryError::ProviderFailed(format!(
                "provider '{}' response carried no candidate bytes (expected JSON \
                 data_base64/data_hex/data or a raw body)",
                self.config.id
            ))
        })?;
        Ok(ProviderOutput {
            bytes,
            model_version: model_version.or_else(|| self.config.model_version.clone()),
            parameters: request.parameters.clone(),
        })
    }
}

/// Decode a 2xx provider body: JSON `data_base64` → `data_hex` →
/// string `data` → `model`/`model_version`; otherwise raw bytes.
fn decode_http_body(body: &[u8]) -> Option<(Vec<u8>, Option<String>)> {
    if let Ok(value) = serde_json::from_slice::<Value>(body) {
        if value.is_object() {
            let model = value
                .get("model_version")
                .or_else(|| value.get("model"))
                .and_then(Value::as_str)
                .map(str::to_string);
            if let Some(b64) = value.get("data_base64").and_then(Value::as_str) {
                use base64::Engine;
                if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64) {
                    return Some((bytes, model));
                }
                return None;
            }
            if let Some(hex_text) = value.get("data_hex").and_then(Value::as_str) {
                if let Ok(bytes) = hex::decode(hex_text) {
                    return Some((bytes, model));
                }
                return None;
            }
            if let Some(text) = value.get("data").and_then(Value::as_str) {
                return Some((text.as_bytes().to_vec(), model));
            }
            return None;
        }
    }
    if body.is_empty() {
        None
    } else {
        Some((body.to_vec(), None))
    }
}

// ─────────────────────────────────────────────────────────────────────
// Semantic parameter composition (TASK-431, DT-R6-15)
// ─────────────────────────────────────────────────────────────────────

/// Which layer contributed the winning value for one effective
/// parameter key. Recorded per key in [`EffectiveParameters`]
/// and in [`ProvenanceRecord::parameter_sources`] so a reviewer
/// can see, for every effective parameter, whether the art
/// profile or the caller actually won.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ParameterSource {
    /// The art-profile base layer won this key.
    Profile,
    /// The caller layer won this key.
    Caller,
}

/// The result of composing the art-profile base with the
/// caller's parameters: the effective parameters plus, per
/// top-level key, the layer that won it.
///
/// Invariants (asserted in tests for every compose case):
/// - `parameters` is always a JSON object;
/// - `sources` has exactly the keys of `parameters`, each
///   naming the layer whose value stands in `parameters`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EffectiveParameters {
    /// Effective parameters (always a JSON object).
    pub parameters: Value,
    /// Winning layer per top-level parameter key.
    pub sources: BTreeMap<String, ParameterSource>,
}

impl EffectiveParameters {
    /// Winning layer for `key`, if the key is present.
    pub fn source_of(&self, key: &str) -> Option<ParameterSource> {
        self.sources.get(key).copied()
    }
}

/// One layer's contribution as top-level entries, by shape:
///
/// - absent (`None`) or `null`: no entries (absence and `null`
///   are equivalent — a whole-layer `null` carries no data);
/// - object: its top-level keys, verbatim;
/// - any other (legacy) value: a single synthetic entry
///   `wrap_key -> value`, so non-object legacy parameters are
///   preserved whole instead of being dropped or crashing.
fn layer_entries(value: Option<&Value>, wrap_key: &str) -> Vec<(String, Value)> {
    match value {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Object(map)) => map.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        Some(other) => vec![(wrap_key.to_string(), other.clone())],
    }
}

/// Compose effective parameters from the art-profile base
/// (low precedence) and the caller layer (high precedence).
/// Pure and total: same inputs always produce the same
/// [`EffectiveParameters`]; structural validation of profiles
/// stays at the existing [`ArtProfile::validate`] boundary.
///
/// Rules, per layer (`profile_base` / `caller`):
/// - absent or `null` layer: contributes no keys;
/// - object layer: contributes its top-level keys;
/// - legacy non-object, non-null layer: contributes one
///   synthetic key — `profile_params` for the profile layer,
///   `caller_params` for the caller layer.
///
/// Precedence: the caller layer wins per top-level key,
/// including an explicit `null` *value* inside a caller object
/// (a present key with a `null` value is data, unlike a
/// whole-layer `null`). There is no deep merge: a winning
/// value replaces the losing value wholesale. Synthetic-key
/// collisions follow the same rule: a caller object key named
/// `profile_params` (or a legacy caller scalar wrapped as
/// `caller_params` over a profile key of that name) wins over
/// the profile layer, and the recorded source says so.
pub fn compose_parameters(profile_base: Option<&Value>, caller: &Value) -> EffectiveParameters {
    let mut parameters = serde_json::Map::new();
    let mut sources = BTreeMap::new();
    for (key, value) in layer_entries(profile_base, "profile_params") {
        sources.insert(key.clone(), ParameterSource::Profile);
        parameters.insert(key, value);
    }
    for (key, value) in layer_entries(Some(caller), "caller_params") {
        sources.insert(key.clone(), ParameterSource::Caller);
        parameters.insert(key, value);
    }
    EffectiveParameters {
        parameters: Value::Object(parameters),
        sources,
    }
}

// ─────────────────────────────────────────────────────────────────────
// Art profiles
// ─────────────────────────────────────────────────────────────────────

/// A versioned, licensed set of per-provider parameters for one
/// asset kind. Applying a profile is part of the provenance (and
/// of the C02 fingerprint at approval): changing the profile —
/// name, version or effective parameters — changes the
/// fingerprint even when the candidate bytes coincide.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArtProfile {
    /// Stable profile name (`pixel-art`, `retro-sfx`, …).
    pub name: String,
    /// Profile version (`MAJOR.MINOR.PATCH`).
    pub version: String,
    /// Asset kind this profile targets.
    pub kind: AssetKind,
    /// Parameters per provider id. Providers without an entry
    /// get an empty base — absent, `null` and `{}` entries are
    /// equivalent (no keys); caller parameters always overlay
    /// the profile base key-by-key at the top level. See
    /// [`compose_parameters`] for the full composition rules.
    #[serde(default)]
    pub params_by_provider: BTreeMap<String, Value>,
    /// Declared output license for assets made under this profile
    /// (the profile owner's declaration; C24 Asset Doctor will
    /// validate it). Must be non-empty.
    pub license: String,
}

impl ArtProfile {
    /// Structural validation: name/version/license present and
    /// version parses as semver.
    pub fn validate(&self) -> Result<(), AssetFactoryError> {
        if self.name.trim().is_empty() {
            return Err(AssetFactoryError::InvalidDefinition(
                "art profile name must not be empty".to_string(),
            ));
        }
        if SemVer::parse(&self.version).is_none() {
            return Err(AssetFactoryError::InvalidDefinition(format!(
                "art profile '{}' has invalid version '{}': expected MAJOR.MINOR.PATCH",
                self.name, self.version
            )));
        }
        if self.license.trim().is_empty() {
            return Err(AssetFactoryError::InvalidDefinition(format!(
                "art profile '{}' must declare a non-empty output license",
                self.name
            )));
        }
        Ok(())
    }

    /// Compose the effective parameters for `provider_id`: this
    /// profile's base for that provider (low precedence)
    /// overlaid with the caller's parameters (high precedence),
    /// with the winning layer recorded per key. See
    /// [`compose_parameters`] for the layer-shape rules.
    pub fn compose(&self, provider_id: &str, caller: &Value) -> EffectiveParameters {
        compose_parameters(self.params_by_provider.get(provider_id), caller)
    }

    /// Effective parameters for `provider_id` (values only).
    ///
    /// Compatibility wrapper over [`ArtProfile::compose`] for
    /// existing consumers that only need the merged object.
    /// Identical to the historical overlay for object and
    /// legacy non-object layers; the one documented change
    /// (TASK-431) is that a `null` profile entry now
    /// contributes no keys instead of a `profile_params: null`
    /// entry — absence, `null` and `{}` are equivalent.
    pub fn apply(&self, provider_id: &str, caller: &Value) -> Value {
        self.compose(provider_id, caller).parameters
    }
}

/// Built-in art profiles registered by
/// [`AssetFactory::with_builtins`]. Licenses are the profile
/// declarations recorded in provenance; reviewers verify before
/// shipping.
pub fn builtin_profiles() -> Vec<ArtProfile> {
    vec![
        ArtProfile {
            name: "pixel-art".to_string(),
            version: "1.0.0".to_string(),
            kind: AssetKind::Image,
            params_by_provider: BTreeMap::from([
                (
                    "fake.image".to_string(),
                    serde_json::json!({ "style": "pixel-art", "size_bytes": 1024 }),
                ),
                (
                    "procedural.image".to_string(),
                    serde_json::json!({ "style": "pixel-art", "size_bytes": 1024 }),
                ),
                (
                    "http.image".to_string(),
                    serde_json::json!({ "style": "pixel-art" }),
                ),
            ]),
            license: "CC0-1.0-declared".to_string(),
        },
        ArtProfile {
            name: "retro-sfx".to_string(),
            version: "1.0.0".to_string(),
            kind: AssetKind::Audio,
            params_by_provider: BTreeMap::from([
                (
                    "fake.audio".to_string(),
                    serde_json::json!({ "preset": "coin" }),
                ),
                (
                    "procedural.audio".to_string(),
                    serde_json::json!({ "preset": "coin" }),
                ),
                (
                    "http.audio".to_string(),
                    serde_json::json!({ "preset": "coin" }),
                ),
            ]),
            license: "CC0-1.0-declared".to_string(),
        },
        ArtProfile {
            name: "sprite-loop".to_string(),
            version: "1.0.0".to_string(),
            kind: AssetKind::Animation,
            params_by_provider: BTreeMap::from([
                (
                    "fake.animation".to_string(),
                    serde_json::json!({ "style": "sprite-loop", "size_bytes": 512 }),
                ),
                (
                    "procedural.animation".to_string(),
                    serde_json::json!({ "style": "sprite-loop", "size_bytes": 512 }),
                ),
            ]),
            license: "CC0-1.0-declared".to_string(),
        },
    ]
}

// ─────────────────────────────────────────────────────────────────────
// Candidates, provenance, approval state
// ─────────────────────────────────────────────────────────────────────

/// Complete provenance of one candidate: who/what produced it,
/// under which profile and license, and whether an offline
/// fallback fired. Carried into the C02 synthetic input at
/// approval so the fingerprint covers it all.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProvenanceRecord {
    /// Provider that produced the bytes (after any fallback).
    pub provider_id: String,
    /// Provider execution class at generation time.
    pub provider_class: ProviderClass,
    /// Provider-reported (or configured) model/version, if any.
    pub model_version: Option<String>,
    /// Caller prompt, if supplied.
    pub prompt: Option<String>,
    /// Seed used (0 for batch imports, which have no seed).
    pub seed: u64,
    /// Effective parameters (profile base + caller overlay).
    /// Always a JSON object, and exactly the value the
    /// producing provider received (see
    /// [`compose_parameters`]).
    pub parameters: Value,
    /// Winning layer per effective parameter key: the source
    /// that actually won each entry of `parameters`. Empty on
    /// records stored before source tracking (TASK-431).
    #[serde(default)]
    pub parameter_sources: BTreeMap<String, ParameterSource>,
    /// Art profile name, if one was applied.
    pub profile_name: Option<String>,
    /// Art profile version, if one was applied.
    pub profile_version: Option<String>,
    /// Declared license (profile license, or `"undeclared"` for
    /// profile-less imports — never silently invented).
    pub license: String,
    /// Requesting author/principal.
    pub author: Principal,
    /// When the candidate was generated.
    pub created_at: Timestamp,
    /// Whether the offline policy degraded this generation to the
    /// procedural provider.
    pub fallback_used: bool,
    /// Fallback reason (secret-free), when `fallback_used`.
    pub fallback_reason: Option<String>,
    /// Original file name for batch imports.
    pub source_name: Option<String>,
}

/// Review state of a candidate. Generation lands in `Pending`;
/// only `Approved` candidates are ever published (C02), and
/// `Rejected` is terminal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum CandidateState {
    /// Generated, awaiting review. Never published.
    Pending,
    /// Approved and published via C02 (fingerprint recorded).
    Approved {
        /// Reviewer who approved.
        reviewer: Principal,
        /// When approval/publication happened.
        at: Timestamp,
        /// C02 derivative that received the bytes.
        derivative_id: String,
        /// C02 fingerprint of the publication.
        fingerprint: String,
    },
    /// Rejected with a recorded reason. Terminal, never published.
    Rejected {
        /// Reviewer who rejected.
        reviewer: Principal,
        /// When the rejection happened.
        at: Timestamp,
        /// Recorded rejection reason (non-empty).
        reason: String,
    },
}

/// One generated or imported candidate with its bytes.
/// Deliberately not serialized as a whole (bytes travel to the
/// store as a separate `.bin` entry); use
/// [`AssetCandidate::summary`] / [`AssetCandidate::record`] for
/// wire payloads — neither can contain a credential.
#[derive(Debug, Clone, PartialEq)]
pub struct AssetCandidate {
    /// Candidate id (uuid).
    pub id: String,
    /// Asset kind.
    pub kind: AssetKind,
    /// Intended C02 derivative id on approval.
    pub derivative_id: String,
    /// Candidate bytes.
    pub bytes: Vec<u8>,
    /// Lowercase SHA-256 hex of `bytes` (content identity; the
    /// batch-import dedup key).
    pub sha256_hex: String,
    /// Full provenance.
    pub provenance: ProvenanceRecord,
    /// Review state.
    pub state: CandidateState,
}

/// Serializable candidate metadata (no bytes): the store record
/// and the SDK/MCP-shaped summary share this exact shape.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CandidateRecord {
    /// Candidate id.
    pub id: String,
    /// Asset kind.
    pub kind: AssetKind,
    /// Intended C02 derivative id.
    pub derivative_id: String,
    /// SHA-256 hex of the bytes (kept in the `.bin` sibling).
    pub sha256_hex: String,
    /// Byte length of the candidate.
    pub size_bytes: usize,
    /// Full provenance.
    pub provenance: ProvenanceRecord,
    /// Review state.
    pub state: CandidateState,
}

impl AssetCandidate {
    /// Metadata record (secret-free by construction).
    pub fn record(&self) -> CandidateRecord {
        CandidateRecord {
            id: self.id.clone(),
            kind: self.kind,
            derivative_id: self.derivative_id.clone(),
            sha256_hex: self.sha256_hex.clone(),
            size_bytes: self.bytes.len(),
            provenance: self.provenance.clone(),
            state: self.state.clone(),
        }
    }

    /// Wire summary: the record as a JSON value.
    pub fn summary(&self) -> Value {
        serde_json::to_value(self.record()).expect("candidate record always serializes")
    }
}

/// Discovery summary of one provider (secret-free: the credential
/// appears only as its [`CredentialRef`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderSummary {
    /// Provider id.
    pub id: String,
    /// Declared capabilities.
    pub capabilities: ProviderCapabilities,
    /// Declared budget.
    pub budget: ProviderBudget,
    /// Credential reference, if the provider uses one.
    pub credential_ref: Option<CredentialRef>,
    /// Secret-free endpoint description for HTTP providers.
    pub endpoint: Option<String>,
}

/// Request to generate one candidate. Generation never publishes;
/// see [`AssetFactory::approve`].
#[derive(Debug, Clone, PartialEq)]
pub struct GenerateRequest {
    /// Registered provider id.
    pub provider_id: String,
    /// Requested asset kind.
    pub kind: AssetKind,
    /// Intended C02 derivative id (publication target on approval).
    pub derivative_id: String,
    /// Optional prompt recorded in provenance and sent to providers.
    pub prompt: Option<String>,
    /// Mandatory seed; `None` is a typed error and nothing runs.
    pub seed: Option<u64>,
    /// Caller parameters (high-precedence layer, overlaid on
    /// the profile base). Absent/`null` contributes no keys, an
    /// object contributes its top-level keys, and a legacy
    /// non-object value is wrapped as `caller_params`; see
    /// [`compose_parameters`].
    pub parameters: Value,
    /// Art profile to apply, if any.
    pub profile: Option<String>,
    /// Requesting author/principal.
    pub author: Principal,
    /// Generation timestamp recorded in provenance.
    pub created_at: Timestamp,
}

/// Outcome of a successful approval publication (C02).
#[derive(Debug, Clone, PartialEq)]
pub struct ApproveOutcome {
    /// Approved candidate id.
    pub candidate_id: String,
    /// Derivative that received the bytes.
    pub derivative_id: DerivativeId,
    /// C02 fingerprint of the publication.
    pub fingerprint: String,
    /// Full C02 publish outcome.
    pub publish: PublishOutcome,
}

/// Per-provider accumulated usage (the ai-proxy TASK-199 budget
/// model, scoped per provider id): calls counted when a call is
/// dispatched, bytes counted on successful generation.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BudgetLedger {
    /// Calls dispatched per provider id.
    pub calls: BTreeMap<String, u64>,
    /// Candidate bytes produced per provider id.
    pub bytes: BTreeMap<String, u64>,
}

impl BudgetLedger {
    fn check(&self, provider_id: &str, budget: &ProviderBudget) -> Result<(), AssetFactoryError> {
        let calls = self.calls.get(provider_id).copied().unwrap_or(0);
        if let Some(max) = budget.max_calls_per_period {
            if calls >= max {
                return Err(AssetFactoryError::BudgetExceeded {
                    message: format!(
                        "provider '{provider_id}' period call budget exhausted: \
                         {calls} calls used of {max} allowed; no call was dispatched"
                    ),
                });
            }
        }
        let bytes = self.bytes.get(provider_id).copied().unwrap_or(0);
        if let Some(max) = budget.max_bytes_per_period {
            if bytes >= max {
                return Err(AssetFactoryError::BudgetExceeded {
                    message: format!(
                        "provider '{provider_id}' period byte budget exhausted: \
                         {bytes} bytes used of {max} allowed; no call was dispatched"
                    ),
                });
            }
        }
        Ok(())
    }
}

/// The Asset Factory: provider registry, art-profile registry,
/// candidate store and budget ledger. Publication is delegated
/// to C02 at approval time; this type owns no parallel
/// publication path.
#[derive(Default)]
pub struct AssetFactory {
    providers: BTreeMap<String, Arc<dyn AssetProvider>>,
    profiles: BTreeMap<String, ArtProfile>,
    candidates: BTreeMap<String, AssetCandidate>,
    /// Content hash -> candidate id (batch-import dedup index;
    /// first candidate with a hash wins as the alias target).
    by_hash: HashMap<String, String>,
    ledger: BudgetLedger,
    offline_policy: OfflinePolicy,
}

impl AssetFactory {
    /// Empty factory (no providers, no profiles, fail-closed).
    pub fn empty() -> Self {
        Self::default()
    }

    /// Factory with the deterministic fake + procedural providers
    /// for every kind and the built-in art profiles.
    pub fn with_builtins() -> Self {
        let mut factory = Self::empty();
        for (id, kind) in [
            ("fake.image", AssetKind::Image),
            ("fake.audio", AssetKind::Audio),
            ("fake.animation", AssetKind::Animation),
        ] {
            factory
                .register_provider(Arc::new(FakeProvider::new(id, vec![kind])))
                .expect("builtin fake providers register");
        }
        for (id, kind) in [
            ("procedural.image", AssetKind::Image),
            ("procedural.audio", AssetKind::Audio),
            ("procedural.animation", AssetKind::Animation),
        ] {
            factory
                .register_provider(Arc::new(FakeProvider::procedural(id, vec![kind])))
                .expect("builtin procedural providers register");
        }
        for profile in builtin_profiles() {
            factory
                .register_profile(profile)
                .expect("builtin profiles validate");
        }
        factory
    }

    /// Declare the offline policy (default fail-closed).
    pub fn set_offline_policy(&mut self, policy: OfflinePolicy) {
        self.offline_policy = policy;
    }

    /// Offline policy currently in effect.
    pub fn offline_policy(&self) -> OfflinePolicy {
        self.offline_policy
    }

    /// Accumulated budget ledger (secret-free).
    pub fn ledger(&self) -> &BudgetLedger {
        &self.ledger
    }

    /// Register a provider. Duplicate ids and invalid ids/budgets
    /// are typed errors and register nothing.
    pub fn register_provider(
        &mut self,
        provider: Arc<dyn AssetProvider>,
    ) -> Result<ProviderSummary, AssetFactoryError> {
        super::kit::validate_id(provider.id()).map_err(|e| {
            AssetFactoryError::InvalidDefinition(format!(
                "invalid provider id '{}': {e}",
                provider.id()
            ))
        })?;
        let budget = provider.budget();
        if budget.timeout_ms == 0 {
            return Err(AssetFactoryError::InvalidDefinition(format!(
                "provider '{}' budget.timeout_ms must be >= 1",
                provider.id()
            )));
        }
        if budget.max_output_bytes == 0 || budget.max_output_bytes > MAX_CANDIDATE_BYTES {
            return Err(AssetFactoryError::InvalidDefinition(format!(
                "provider '{}' budget.max_output_bytes must be in 1..={MAX_CANDIDATE_BYTES}",
                provider.id()
            )));
        }
        if provider.capabilities().kinds.is_empty() {
            return Err(AssetFactoryError::InvalidDefinition(format!(
                "provider '{}' must declare at least one asset kind",
                provider.id()
            )));
        }
        if self.providers.contains_key(provider.id()) {
            return Err(AssetFactoryError::InvalidDefinition(format!(
                "duplicate provider id '{}'",
                provider.id()
            )));
        }
        let summary = provider_summary(provider.as_ref());
        self.providers.insert(provider.id().to_string(), provider);
        Ok(summary)
    }

    /// Register a provider *and* its ordinary extension manifest
    /// in the shared extension registry (the C09 discovery
    /// pattern — no parallel registry). The manifest carries the
    /// coarse recipes capability only; credential/budget detail
    /// stays in [`ProviderSummary`].
    pub fn register_provider_in(
        &mut self,
        provider: Arc<dyn AssetProvider>,
        extensions: &mut dyn ExtensionRegistryPort,
    ) -> Result<ProviderSummary, AssetFactoryError> {
        let summary = self.register_provider(Arc::clone(&provider))?;
        let manifest = ExtensionManifest::new(
            ExtensionId::new(provider.id().to_string()),
            SemVer::new(1, 0, 0),
            vec![CapabilityDescriptor {
                kind: Capability::Recipes,
                description: Some(format!(
                    "Asset provider '{}' ({:?})",
                    provider.id(),
                    provider.capabilities().class
                )),
            }],
            vec![Permission::new(
                PermissionArea::Recipes,
                PermissionScope::Read,
            )],
        );
        extensions.register(manifest).map_err(|e| {
            AssetFactoryError::InvalidDefinition(format!(
                "extension registration for provider '{}' failed: {e}",
                provider.id()
            ))
        })?;
        Ok(summary)
    }

    /// Registered provider ids, in key order.
    pub fn provider_ids(&self) -> Vec<String> {
        self.providers.keys().cloned().collect()
    }

    /// Discovery summary for one provider; unknown ids are typed.
    pub fn describe_provider(&self, id: &str) -> Result<ProviderSummary, AssetFactoryError> {
        let provider = self
            .providers
            .get(id)
            .ok_or_else(|| AssetFactoryError::UnknownProvider(id.to_string()))?;
        Ok(provider_summary(provider.as_ref()))
    }

    /// Discovery summaries for every registered provider.
    pub fn list_providers(&self) -> Vec<ProviderSummary> {
        self.providers
            .values()
            .map(|p| provider_summary(p.as_ref()))
            .collect()
    }

    /// Register (or replace) an art profile after validation.
    pub fn register_profile(&mut self, profile: ArtProfile) -> Result<(), AssetFactoryError> {
        profile.validate()?;
        self.profiles.insert(profile.name.clone(), profile);
        Ok(())
    }

    /// Art profile by name, if registered.
    pub fn profile(&self, name: &str) -> Option<&ArtProfile> {
        self.profiles.get(name)
    }

    /// Registered art profiles, in name order.
    pub fn list_profiles(&self) -> Vec<ArtProfile> {
        self.profiles.values().cloned().collect()
    }
}

fn provider_summary(provider: &dyn AssetProvider) -> ProviderSummary {
    ProviderSummary {
        id: provider.id().to_string(),
        capabilities: provider.capabilities(),
        budget: provider.budget(),
        credential_ref: provider.credential_ref().cloned(),
        endpoint: provider.endpoint_summary(),
    }
}

impl AssetFactory {
    /// Generate one candidate (**never published**). The returned
    /// candidate is `Pending`; publication requires the separate
    /// [`AssetFactory::approve`] step.
    ///
    /// Order of guarantees: provider/profile/kind resolution and
    /// the period-budget ledger check first (typed errors, the
    /// provider is not called); credential resolution for network
    /// providers second (missing credential ⇒ offline policy,
    /// still no network call); generation third under the
    /// cooperative cancellation token derived from the declared
    /// timeout; output-size budget last (over-budget candidates
    /// are discarded, never recorded).
    pub fn generate(
        &mut self,
        request: GenerateRequest,
    ) -> Result<AssetCandidate, AssetFactoryError> {
        let seed = request.seed.ok_or_else(|| {
            AssetFactoryError::InvalidRequest(format!(
                "generation for provider '{}' requires a seed; none was supplied (nothing ran)",
                request.provider_id
            ))
        })?;
        let provider = self
            .providers
            .get(&request.provider_id)
            .cloned()
            .ok_or_else(|| AssetFactoryError::UnknownProvider(request.provider_id.clone()))?;
        let capabilities = provider.capabilities();
        if !capabilities.kinds.contains(&request.kind) {
            return Err(AssetFactoryError::KindMismatch(format!(
                "provider '{}' cannot produce kind '{}' (declared: {:?})",
                request.provider_id,
                request.kind.as_str(),
                capabilities
                    .kinds
                    .iter()
                    .map(|k| k.as_str())
                    .collect::<Vec<_>>()
            )));
        }
        // One composition result feeds both the provider
        // request and the recorded provenance, so the reported
        // parameters (and their winning layer per key) are
        // exactly what the producing provider receives. With
        // no profile the caller layer composes alone, keeping
        // the same always-an-object invariant.
        let (effective, profile) = match &request.profile {
            Some(name) => {
                let profile = self
                    .profiles
                    .get(name)
                    .ok_or_else(|| AssetFactoryError::UnknownProfile(name.clone()))?
                    .clone();
                profile.validate()?;
                if profile.kind != request.kind {
                    return Err(AssetFactoryError::KindMismatch(format!(
                        "art profile '{name}' targets kind '{}', not '{}'",
                        profile.kind.as_str(),
                        request.kind.as_str()
                    )));
                }
                (
                    profile.compose(&request.provider_id, &request.parameters),
                    Some(profile),
                )
            }
            None => (compose_parameters(None, &request.parameters), None),
        };
        let budget = provider.budget();
        self.ledger.check(&request.provider_id, &budget)?;

        // Credential gate for network providers: resolve before
        // dispatch so the offline policy can degrade explicitly.
        if capabilities.requires_credential {
            if let Some(reference) = provider.credential_ref().cloned() {
                if let Err(error @ AssetFactoryError::MissingCredential { .. }) =
                    reference.resolve()
                {
                    return match self.offline_policy {
                        OfflinePolicy::FailClosed => Err(error),
                        OfflinePolicy::FallbackProcedural => self.generate_fallback(
                            &request,
                            seed,
                            effective,
                            profile,
                            format!("{error}"),
                        ),
                    };
                }
            }
        }

        self.record_call(&request.provider_id);
        let token = CancellationToken::with_timeout(Duration::from_millis(budget.timeout_ms));
        let provider_request = ProviderRequest {
            kind: request.kind,
            prompt: request.prompt.clone(),
            seed,
            parameters: effective.parameters.clone(),
        };
        match provider.generate(&provider_request, &token) {
            Ok(output) => {
                self.finish_generation(&request, seed, effective, profile, output, false, None)
            }
            Err(AssetFactoryError::Unreachable { endpoint, message })
                if capabilities.requires_network
                    && matches!(self.offline_policy, OfflinePolicy::FallbackProcedural) =>
            {
                self.generate_fallback(
                    &request,
                    seed,
                    effective,
                    profile,
                    format!("endpoint {endpoint} unreachable: {message}"),
                )
            }
            Err(error) => Err(error),
        }
    }

    fn record_call(&mut self, provider_id: &str) {
        *self
            .ledger
            .calls
            .entry(provider_id.to_string())
            .or_insert(0) += 1;
    }

    /// Offline degradation: run the same request through the
    /// registered `procedural.<kind>` provider, marking the
    /// provenance. The fallback provider's own budget/ledger
    /// apply; its absence is a typed `OfflineUnavailable`.
    #[allow(clippy::too_many_arguments)]
    fn generate_fallback(
        &mut self,
        request: &GenerateRequest,
        seed: u64,
        effective: EffectiveParameters,
        profile: Option<ArtProfile>,
        reason: String,
    ) -> Result<AssetCandidate, AssetFactoryError> {
        let fallback_id = format!("procedural.{}", request.kind.as_str());
        let provider = self.providers.get(&fallback_id).cloned().ok_or_else(|| {
            AssetFactoryError::OfflineUnavailable(format!(
                "provider '{}' is unavailable ({reason}) and no procedural fallback \
                 '{fallback_id}' is registered",
                request.provider_id
            ))
        })?;
        // Re-compose against the fallback provider id so the
        // profile base resolves for the provider that actually
        // runs; the recomposed result is what that provider
        // receives and what provenance records — never the
        // original provider's composition.
        let effective = match &profile {
            Some(profile) => profile.compose(&fallback_id, &request.parameters),
            None => effective,
        };
        let budget = provider.budget();
        self.ledger.check(&fallback_id, &budget)?;
        self.record_call(&fallback_id);
        let token = CancellationToken::with_timeout(Duration::from_millis(budget.timeout_ms));
        let output = provider.generate(
            &ProviderRequest {
                kind: request.kind,
                prompt: request.prompt.clone(),
                seed,
                parameters: effective.parameters.clone(),
            },
            &token,
        )?;
        self.finish_generation(
            request,
            seed,
            effective,
            profile,
            output,
            true,
            Some(reason),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_generation(
        &mut self,
        request: &GenerateRequest,
        seed: u64,
        effective: EffectiveParameters,
        profile: Option<ArtProfile>,
        output: ProviderOutput,
        fallback_used: bool,
        fallback_reason: Option<String>,
    ) -> Result<AssetCandidate, AssetFactoryError> {
        // The producing provider is the fallback id when degraded,
        // the requested id otherwise — resolve from the class via
        // the output's echo is unreliable, so derive explicitly:
        let producing_id = if fallback_used {
            format!("procedural.{}", request.kind.as_str())
        } else {
            request.provider_id.clone()
        };
        let producing = self
            .providers
            .get(&producing_id)
            .ok_or_else(|| AssetFactoryError::UnknownProvider(producing_id.clone()))?;
        let budget = producing.budget();
        if output.bytes.len() > budget.max_output_bytes {
            return Err(AssetFactoryError::BudgetExceeded {
                message: format!(
                    "provider '{producing_id}' candidate is {} bytes, over the declared \
                     max_output_bytes {}; candidate discarded, nothing recorded",
                    output.bytes.len(),
                    budget.max_output_bytes
                ),
            });
        }
        if output.bytes.len() > MAX_CANDIDATE_BYTES {
            return Err(AssetFactoryError::BudgetExceeded {
                message: format!(
                    "provider '{producing_id}' candidate is {} bytes, over the hard cap \
                     {MAX_CANDIDATE_BYTES}; candidate discarded",
                    output.bytes.len()
                ),
            });
        }
        *self.ledger.bytes.entry(producing_id.clone()).or_insert(0) += output.bytes.len() as u64;
        let candidate = AssetCandidate {
            id: uuid::Uuid::new_v4().to_string(),
            kind: request.kind,
            derivative_id: request.derivative_id.clone(),
            sha256_hex: revision_of_bytes(&output.bytes),
            provenance: ProvenanceRecord {
                provider_id: producing_id.clone(),
                provider_class: producing.capabilities().class,
                model_version: output.model_version,
                prompt: request.prompt.clone(),
                seed,
                parameters: effective.parameters,
                parameter_sources: effective.sources,
                profile_name: profile.as_ref().map(|p| p.name.clone()),
                profile_version: profile.as_ref().map(|p| p.version.clone()),
                license: profile
                    .as_ref()
                    .map(|p| p.license.clone())
                    .unwrap_or_else(|| "undeclared".to_string()),
                author: request.author.clone(),
                created_at: request.created_at,
                fallback_used,
                fallback_reason,
                source_name: None,
            },
            state: CandidateState::Pending,
            bytes: output.bytes,
        };
        self.insert_candidate(candidate)
    }

    fn insert_candidate(
        &mut self,
        candidate: AssetCandidate,
    ) -> Result<AssetCandidate, AssetFactoryError> {
        self.by_hash
            .entry(candidate.sha256_hex.clone())
            .or_insert_with(|| candidate.id.clone());
        let stored = candidate.clone();
        self.candidates.insert(candidate.id.clone(), candidate);
        Ok(stored)
    }

    /// Candidate by id (full bytes included for library callers).
    pub fn candidate(&self, id: &str) -> Result<&AssetCandidate, AssetFactoryError> {
        self.candidates
            .get(id)
            .ok_or_else(|| AssetFactoryError::CandidateNotFound(id.to_string()))
    }

    /// All candidates, in id order.
    pub fn candidates(&self) -> Vec<&AssetCandidate> {
        self.candidates.values().collect()
    }

    /// Candidate summaries (wire payloads), in id order.
    pub fn candidate_summaries(&self) -> Vec<Value> {
        self.candidates.values().map(|c| c.summary()).collect()
    }

    /// Approve a pending candidate and publish it through C02
    /// (atomic: a failed publication records C02 `last_error`,
    /// leaves the previously published artifact intact, and the
    /// candidate stays `Pending`). The C02 synthetic input carries
    /// the full provenance JSON, so the fingerprint covers
    /// provider, model, prompt, seed, effective parameters,
    /// profile (name+version) and license — changing any of them
    /// changes the fingerprint on re-approval to the same
    /// derivative.
    pub fn approve(
        &mut self,
        candidate_id: &str,
        recipes: &mut RecipeRegistry,
        reviewer: Principal,
        at: Timestamp,
        expected_revision: Option<u64>,
    ) -> Result<ApproveOutcome, AssetFactoryError> {
        let candidate = self
            .candidates
            .get(candidate_id)
            .ok_or_else(|| AssetFactoryError::CandidateNotFound(candidate_id.to_string()))?
            .clone();
        match &candidate.state {
            CandidateState::Pending => {}
            CandidateState::Approved { .. } => {
                return Err(AssetFactoryError::InvalidState(format!(
                    "candidate '{candidate_id}' is already approved and published as '{}'",
                    candidate.derivative_id
                )));
            }
            CandidateState::Rejected { reason, .. } => {
                return Err(AssetFactoryError::InvalidState(format!(
                    "candidate '{candidate_id}' was rejected ({reason}) and cannot be approved"
                )));
            }
        }
        let derivative_id = DerivativeId::new(candidate.derivative_id.clone());
        let recipe_id = RecipeId::new(format!(
            "asset-factory.{}",
            candidate.provenance.provider_id
        ));
        if recipes.recipe(&recipe_id).is_none() {
            recipes.register_recipe(
                RecipeDefinition::new(
                    recipe_id.clone(),
                    format!("asset.{}", candidate.kind.as_str()),
                    1,
                )
                .with_params(Value::Null),
            )?;
        }
        // One synthetic input asset per derivative (the C09
        // pattern): overwriting its bytes is how a re-approval
        // with new provenance re-fingerprints the same derivative.
        let asset_id = AssetId::new(format!("asset-factory/{}/input", candidate.derivative_id));
        recipes.set_source(asset_id.clone(), synthetic_provenance_bytes(&candidate));
        if recipes.derivative(&derivative_id).is_none() {
            recipes.register_derivative(DerivativeBinding {
                id: derivative_id.clone(),
                recipe_id: recipe_id.clone(),
                input_asset_ids: vec![asset_id],
                params: Value::Null,
            })?;
        } else if recipes
            .derivative(&derivative_id)
            .is_some_and(|r| r.binding.recipe_id != recipe_id)
        {
            return Err(AssetFactoryError::InvalidState(format!(
                "derivative '{}' is bound to recipe '{}', not '{}' (asset-factory.{}); \
                 approve to a different derivative_id",
                candidate.derivative_id,
                recipes
                    .derivative(&derivative_id)
                    .map(|r| r.binding.recipe_id.as_str().to_string())
                    .unwrap_or_default(),
                recipe_id,
                candidate.provenance.provider_id
            )));
        }
        struct BytesExecutor(Vec<u8>);
        impl RecipeExecutor for BytesExecutor {
            fn generate(&self, _ctx: &RecipeContext) -> Result<Vec<u8>, String> {
                Ok(self.0.clone())
            }
        }
        let publish = recipes.regenerate(
            &derivative_id,
            &BytesExecutor(candidate.bytes.clone()),
            expected_revision,
            at,
        )?;
        let fingerprint = publish.fingerprint.clone();
        if let Some(stored) = self.candidates.get_mut(candidate_id) {
            stored.state = CandidateState::Approved {
                reviewer,
                at,
                derivative_id: candidate.derivative_id.clone(),
                fingerprint: fingerprint.clone(),
            };
        }
        Ok(ApproveOutcome {
            candidate_id: candidate_id.to_string(),
            derivative_id,
            fingerprint,
            publish,
        })
    }

    /// Reject a pending candidate with a recorded reason.
    /// Rejection is terminal: the candidate stays in the store
    /// for audit (provenance + reason) but can never publish.
    pub fn reject(
        &mut self,
        candidate_id: &str,
        reviewer: Principal,
        at: Timestamp,
        reason: &str,
    ) -> Result<AssetCandidate, AssetFactoryError> {
        if reason.trim().is_empty() {
            return Err(AssetFactoryError::InvalidRequest(
                "rejecting a candidate requires a non-empty reason".to_string(),
            ));
        }
        let candidate = self
            .candidates
            .get_mut(candidate_id)
            .ok_or_else(|| AssetFactoryError::CandidateNotFound(candidate_id.to_string()))?;
        match &candidate.state {
            CandidateState::Pending => {}
            other => {
                return Err(AssetFactoryError::InvalidState(format!(
                    "candidate '{candidate_id}' is not pending (state: {other:?}) and cannot be rejected"
                )));
            }
        }
        candidate.state = CandidateState::Rejected {
            reviewer,
            at,
            reason: reason.to_string(),
        };
        Ok(candidate.clone())
    }
}

/// Synthetic C02 input bytes carrying the full provenance, so the
/// publication fingerprint covers provider/model/prompt/seed/
/// parameters/profile/license (the C09 synthetic-input pattern).
fn synthetic_provenance_bytes(candidate: &AssetCandidate) -> Vec<u8> {
    let p = &candidate.provenance;
    serde_json::to_vec(&serde_json::json!({
        "kind": candidate.kind.as_str(),
        "provider": p.provider_id,
        "provider_class": p.provider_class.as_str(),
        "model_version": p.model_version,
        "prompt": p.prompt,
        "seed": p.seed,
        "parameters": p.parameters,
        "profile_name": p.profile_name,
        "profile_version": p.profile_version,
        "license": p.license,
        "fallback_used": p.fallback_used,
        "source_name": p.source_name,
    }))
    .expect("synthetic provenance always serializes")
}

// ─────────────────────────────────────────────────────────────────────
// Batch import
// ─────────────────────────────────────────────────────────────────────

/// One file to import by the batch importer (core API; the CLI
/// reads the directory and builds these entries).
#[derive(Debug, Clone, PartialEq)]
pub struct ImportEntry {
    /// File name (extension drives kind inference; recorded as
    /// `source_name` in provenance).
    pub name: String,
    /// File bytes.
    pub bytes: Vec<u8>,
}

/// Per-entry outcome of a batch import.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum BatchEntryOutcome {
    /// A new pending candidate was created.
    Created {
        /// Candidate id.
        candidate_id: String,
        /// SHA-256 hex of the content.
        sha256_hex: String,
    },
    /// Identical content already exists: alias to the existing
    /// candidate (no copy stored).
    Duplicate {
        /// Existing candidate id this entry aliases.
        alias_of: String,
        /// SHA-256 hex of the content.
        sha256_hex: String,
    },
    /// The entry failed; the batch continued with the next entry.
    Error {
        /// Recorded failure cause.
        reason: String,
    },
}

/// Summary report of one batch import.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BatchImportReport {
    /// Per-entry outcomes, in input order.
    pub entries: Vec<BatchEntryRecord>,
    /// Entries processed (created + duplicates + errors).
    pub processed: usize,
    /// New candidates created.
    pub created: usize,
    /// Entries aliased to an existing candidate.
    pub duplicates: usize,
    /// Entries that failed.
    pub errors: usize,
}

/// One reported batch entry: name + outcome.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BatchEntryRecord {
    /// Entry file name.
    pub name: String,
    /// Outcome (see [`BatchEntryOutcome`]).
    pub outcome: BatchEntryOutcome,
}

impl AssetFactory {
    /// Import existing files as **pending candidates** (never
    /// auto-published; approve individually afterwards). Kind is
    /// inferred from the file extension; duplicates by content
    /// hash alias the first candidate with that hash instead of
    /// storing a copy; per-entry failures (unknown extension,
    /// profile kind mismatch, empty file) are recorded in the
    /// report and never abort the batch. An unknown *profile*
    /// name is a whole-call typed error before any entry runs.
    pub fn import_batch(
        &mut self,
        entries: Vec<ImportEntry>,
        profile: Option<&str>,
        author: Principal,
        created_at: Timestamp,
    ) -> Result<BatchImportReport, AssetFactoryError> {
        let resolved_profile = match profile {
            Some(name) => {
                let found = self
                    .profiles
                    .get(name)
                    .ok_or_else(|| AssetFactoryError::UnknownProfile(name.to_string()))?
                    .clone();
                found.validate()?;
                Some(found)
            }
            None => None,
        };
        let mut report = BatchImportReport {
            entries: Vec::new(),
            processed: 0,
            created: 0,
            duplicates: 0,
            errors: 0,
        };
        for entry in entries {
            report.processed += 1;
            let outcome = self.import_one(&entry, resolved_profile.as_ref(), &author, created_at);
            match &outcome {
                BatchEntryOutcome::Created { .. } => report.created += 1,
                BatchEntryOutcome::Duplicate { .. } => report.duplicates += 1,
                BatchEntryOutcome::Error { .. } => report.errors += 1,
            }
            report.entries.push(BatchEntryRecord {
                name: entry.name.clone(),
                outcome,
            });
        }
        Ok(report)
    }

    fn import_one(
        &mut self,
        entry: &ImportEntry,
        profile: Option<&ArtProfile>,
        author: &Principal,
        created_at: Timestamp,
    ) -> BatchEntryOutcome {
        let ext = entry.name.rsplit('.').next().unwrap_or("");
        let Some(kind) = AssetKind::from_extension(ext) else {
            return BatchEntryOutcome::Error {
                reason: format!(
                    "unknown asset kind for extension '.{ext}' ({}); import refused, no candidate created",
                    entry.name
                ),
            };
        };
        if entry.bytes.is_empty() {
            return BatchEntryOutcome::Error {
                reason: format!("{} is empty; import refused", entry.name),
            };
        }
        if entry.bytes.len() > MAX_CANDIDATE_BYTES {
            return BatchEntryOutcome::Error {
                reason: format!(
                    "{} is {} bytes, over the {MAX_CANDIDATE_BYTES}-byte candidate cap",
                    entry.name,
                    entry.bytes.len()
                ),
            };
        }
        if let Some(profile) = profile {
            if profile.kind != kind {
                return BatchEntryOutcome::Error {
                    reason: format!(
                        "art profile '{}' targets kind '{}', not '{}' for {}",
                        profile.name,
                        profile.kind.as_str(),
                        kind.as_str(),
                        entry.name
                    ),
                };
            }
        }
        let hash = revision_of_bytes(&entry.bytes);
        if let Some(existing) = self.by_hash.get(&hash) {
            return BatchEntryOutcome::Duplicate {
                alias_of: existing.clone(),
                sha256_hex: hash,
            };
        }
        let (effective, profile_name, profile_version, license) = match profile {
            Some(profile) => (
                profile.compose("batch-import", &Value::Null),
                Some(profile.name.clone()),
                Some(profile.version.clone()),
                profile.license.clone(),
            ),
            None => (
                compose_parameters(None, &Value::Null),
                None,
                None,
                "undeclared".to_string(),
            ),
        };
        let candidate = AssetCandidate {
            id: uuid::Uuid::new_v4().to_string(),
            kind,
            derivative_id: format!("imported/{}", sanitize_stem(&entry.name)),
            sha256_hex: hash.clone(),
            provenance: ProvenanceRecord {
                provider_id: "batch-import".to_string(),
                provider_class: ProviderClass::BatchImport,
                model_version: None,
                prompt: None,
                seed: 0,
                parameters: effective.parameters,
                parameter_sources: effective.sources,
                profile_name,
                profile_version,
                license,
                author: author.clone(),
                created_at,
                fallback_used: false,
                fallback_reason: None,
                source_name: Some(entry.name.clone()),
            },
            state: CandidateState::Pending,
            bytes: entry.bytes.clone(),
        };
        match self.insert_candidate(candidate) {
            Ok(stored) => BatchEntryOutcome::Created {
                candidate_id: stored.id,
                sha256_hex: hash,
            },
            Err(error) => BatchEntryOutcome::Error {
                reason: error.to_string(),
            },
        }
    }
}

/// `hero.final.PNG` -> `hero-final` (derivative-id stem for imports).
fn sanitize_stem(name: &str) -> String {
    let stem = name.rsplit('/').next().unwrap_or(name);
    let stem = stem.rsplit_once('.').map(|(s, _)| s).unwrap_or(stem);
    let cleaned: String = stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let cleaned = cleaned.trim_matches('-').to_string();
    if cleaned.is_empty() {
        "asset".to_string()
    } else {
        cleaned
    }
}

// ─────────────────────────────────────────────────────────────────────
// Store persistence (candidates + ledger + profiles + C02 registry)
// ─────────────────────────────────────────────────────────────────────

/// Store path of a candidate metadata record.
pub fn candidate_meta_path(id: &str) -> String {
    format!("{ASSET_FACTORY_PREFIX}candidates/{id}.json")
}

/// Store path of a candidate byte blob.
pub fn candidate_bin_path(id: &str) -> String {
    format!("{ASSET_FACTORY_PREFIX}candidates/{id}.bin")
}

/// Store path of the budget ledger snapshot.
pub const LEDGER_PATH: &str = "asset-factory/ledger.json";
/// Store path of the registered-profile snapshot.
pub const PROFILES_PATH: &str = "asset-factory/profiles.json";
/// Store path of the C02 recipe-registry snapshot.
pub const RECIPES_PATH: &str = "asset-factory/recipes.json";

impl AssetFactory {
    /// Persist candidates (metadata JSON + separate `.bin` bytes),
    /// ledger and profiles into the project store. Metadata never
    /// contains bytes or credentials.
    pub fn save_to_store(&self, store: &dyn ProjectStore) -> Result<(), AssetFactoryError> {
        for candidate in self.candidates.values() {
            let meta = serde_json::to_string_pretty(&candidate.record())
                .expect("candidate record always serializes");
            store.write(&candidate_meta_path(&candidate.id), meta.as_bytes(), true)?;
            store.write(&candidate_bin_path(&candidate.id), &candidate.bytes, true)?;
        }
        let ledger = serde_json::to_string_pretty(&self.ledger).expect("ledger always serializes");
        store.write(LEDGER_PATH, ledger.as_bytes(), true)?;
        let profiles: Vec<ArtProfile> = self.profiles.values().cloned().collect();
        let profiles_json =
            serde_json::to_string_pretty(&profiles).expect("profiles always serialize");
        store.write(PROFILES_PATH, profiles_json.as_bytes(), true)?;
        Ok(())
    }

    /// Hydrate candidates, ledger and profiles from the store
    /// into this factory (providers are *not* persisted — they are
    /// host wiring, like C09 native implementors; register them
    /// before loading). Missing state simply leaves the factory
    /// as-is, so a fresh project loads cleanly.
    pub fn load_from_store(&mut self, store: &dyn ProjectStore) -> Result<(), AssetFactoryError> {
        if store.exists(PROFILES_PATH)? {
            let bytes = store.read(PROFILES_PATH)?;
            let profiles: Vec<ArtProfile> = serde_json::from_slice(&bytes).map_err(|e| {
                AssetFactoryError::InvalidDefinition(format!(
                    "stored asset-factory profiles at {PROFILES_PATH} are corrupt: {e}"
                ))
            })?;
            for profile in profiles {
                profile.validate()?;
                self.profiles.insert(profile.name.clone(), profile);
            }
        }
        if store.exists(LEDGER_PATH)? {
            let bytes = store.read(LEDGER_PATH)?;
            self.ledger = serde_json::from_slice(&bytes).map_err(|e| {
                AssetFactoryError::InvalidDefinition(format!(
                    "stored asset-factory ledger at {LEDGER_PATH} is corrupt: {e}"
                ))
            })?;
        }
        let prefix = format!("{ASSET_FACTORY_PREFIX}candidates/");
        for entry in store.list(&prefix)? {
            if !entry.path.ends_with(".json") {
                continue;
            }
            let record: CandidateRecord = serde_json::from_slice(&store.read(&entry.path)?)
                .map_err(|e| {
                    AssetFactoryError::InvalidDefinition(format!(
                        "stored asset candidate at '{}' is corrupt: {e}",
                        entry.path
                    ))
                })?;
            let bytes = store.read(&candidate_bin_path(&record.id))?;
            let candidate = AssetCandidate {
                id: record.id.clone(),
                kind: record.kind,
                derivative_id: record.derivative_id.clone(),
                sha256_hex: record.sha256_hex.clone(),
                provenance: record.provenance.clone(),
                state: record.state.clone(),
                bytes,
            };
            self.by_hash
                .entry(candidate.sha256_hex.clone())
                .or_insert_with(|| candidate.id.clone());
            self.candidates.insert(candidate.id.clone(), candidate);
        }
        Ok(())
    }
}

/// Persist the C02 recipe registry snapshot used by approvals
/// (CLI processes are short-lived; the in-memory library path
/// keeps the live registry instead).
pub fn save_recipe_registry(
    store: &dyn ProjectStore,
    recipes: &RecipeRegistry,
) -> Result<(), AssetFactoryError> {
    let json = serde_json::to_string_pretty(recipes).expect("recipe registry serializes");
    store.write(RECIPES_PATH, json.as_bytes(), true)?;
    Ok(())
}

/// Load the C02 recipe registry snapshot (empty registry when no
/// snapshot exists yet).
pub fn load_recipe_registry(store: &dyn ProjectStore) -> Result<RecipeRegistry, AssetFactoryError> {
    if !store.exists(RECIPES_PATH)? {
        return Ok(RecipeRegistry::new());
    }
    let bytes = store.read(RECIPES_PATH)?;
    serde_json::from_slice(&bytes).map_err(|e| {
        AssetFactoryError::InvalidDefinition(format!(
            "stored recipe registry at {RECIPES_PATH} is corrupt: {e}"
        ))
    })
}

// ─────────────────────────────────────────────────────────────────────
// CLI factory builder (native): builtins + env-configured HTTP provider
// ─────────────────────────────────────────────────────────────────────

/// Environment variable naming the real provider endpoint URL
/// (placeholder-only examples live in `docs/asset-factory.md`).
pub const HTTP_URL_ENV: &str = "ASSET_FACTORY_HTTP_URL";
/// Environment variable naming the credential variable to resolve
/// (defaults to `ASSET_FACTORY_API_KEY`).
pub const HTTP_CREDENTIAL_ENV_ENV: &str = "ASSET_FACTORY_CREDENTIAL_ENV";
/// Default credential variable for the CLI HTTP provider.
pub const DEFAULT_CREDENTIAL_ENV: &str = "ASSET_FACTORY_API_KEY";
/// Environment variable carrying the configured model label for
/// the CLI HTTP provider.
pub const HTTP_MODEL_ENV: &str = "ASSET_FACTORY_HTTP_MODEL";

/// Provider id registered by [`cli_factory`] when
/// `ASSET_FACTORY_HTTP_URL` is configured.
pub const CLI_HTTP_PROVIDER_ID: &str = "http.image";

/// Factory for CLI/SDK processes: builtins plus, when
/// `ASSET_FACTORY_HTTP_URL` is set (non-empty), one real HTTP
/// image provider `http.image` whose credential resolves from
/// the variable named by `ASSET_FACTORY_CREDENTIAL_ENV`
/// (default `ASSET_FACTORY_API_KEY`). Empty/unset URL registers
/// nothing — generating with `http.image` then fails with a
/// typed `UnknownProvider` naming this configuration, never a
/// silent fake. Offline policy is read from
/// `ASSET_FACTORY_OFFLINE_POLICY` (`fallback-procedural` opts
/// into degradation; anything else stays fail-closed).
#[cfg(not(target_arch = "wasm32"))]
pub fn cli_factory() -> AssetFactory {
    let mut factory = AssetFactory::with_builtins();
    if std::env::var("ASSET_FACTORY_OFFLINE_POLICY").as_deref() == Ok("fallback-procedural") {
        factory.set_offline_policy(OfflinePolicy::FallbackProcedural);
    }
    if let Ok(url) = std::env::var(HTTP_URL_ENV) {
        let url = url.trim().to_string();
        if !url.is_empty() {
            let credential_name = std::env::var(HTTP_CREDENTIAL_ENV_ENV)
                .ok()
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| DEFAULT_CREDENTIAL_ENV.to_string());
            let mut config =
                HttpProviderConfig::new(CLI_HTTP_PROVIDER_ID, vec![AssetKind::Image], url)
                    .with_credential(CredentialRef::EnvVar {
                        name: credential_name,
                    });
            if let Ok(model) = std::env::var(HTTP_MODEL_ENV) {
                if !model.trim().is_empty() {
                    config = config.with_model_version(model);
                }
            }
            let _ = factory.register_provider(Arc::new(HttpProvider::new(config)));
        }
    }
    factory
}
