//! Application configuration loaded from environment variables.
//!
//! Hardening (TASK-184): configuration is restrictive and fail-closed.
//! Invalid values are rejected at startup with a clear error instead of
//! silently falling back to defaults. The proxy binds loopback by default;
//! a non-loopback bind requires the explicit `AI_PROXY_ALLOW_NON_LOOPBACK=1`
//! opt-in. Wildcard CORS origins are rejected.

use std::net::{IpAddr, SocketAddr};

use thiserror::Error;

const DEFAULT_PORT: u16 = 11435;
const DEFAULT_MODEL: &str = "gpt-4o";
const DEFAULT_TOKEN_THRESHOLD: usize = 10_000;
const DEFAULT_ALLOWED_ORIGINS: &str = "http://localhost:5173";

/// Default maximum request body size (4 MiB).
pub const DEFAULT_MAX_BODY_BYTES: usize = 4 * 1024 * 1024;
/// Default maximum number of concurrent `/v1/propose` calls to the provider.
pub const DEFAULT_MAX_CONCURRENT: usize = 4;
/// Default timeout for upstream provider calls, in seconds.
pub const DEFAULT_UPSTREAM_TIMEOUT_SECS: u64 = 60;
/// Default OpenAI-compatible API base URL (chat completions are posted to
/// `{base}/chat/completions`).
pub const DEFAULT_OPENAI_BASE_URL: &str = "https://api.openai.com/v1";

/// Default maximum provider calls per issued session (TASK-199).
pub const DEFAULT_MAX_CALLS_PER_SESSION: usize = 200;
/// Default maximum provider calls for the whole process lifetime.
pub const DEFAULT_MAX_CALLS_GLOBAL: usize = 1_000;
/// Default maximum accumulated provider-reported tokens per session.
pub const DEFAULT_MAX_TOKENS_PER_SESSION: u64 = 2_000_000;
/// Default maximum accumulated provider-reported tokens for the process.
pub const DEFAULT_MAX_TOKENS_GLOBAL: u64 = 10_000_000;
/// Default session lifetime in seconds (12 h).
pub const DEFAULT_SESSION_TTL_SECS: u64 = 43_200;

const MIN_MAX_BODY_BYTES: usize = 1024;
const MAX_MAX_BODY_BYTES: usize = 16 * 1024 * 1024;
const MIN_TOKEN_THRESHOLD: usize = 100;
const MAX_TOKEN_THRESHOLD: usize = 1_000_000;
const MAX_CONCURRENT_LIMIT: usize = 64;
const MAX_UPSTREAM_TIMEOUT_SECS: u64 = 300;
const MAX_CALLS_PER_SESSION_LIMIT: usize = 100_000;
const MAX_CALLS_GLOBAL_LIMIT: usize = 1_000_000;
const MAX_TOKENS_LIMIT: u64 = 1_000_000_000;
const MIN_SESSION_TTL_SECS: u64 = 60;
const MAX_SESSION_TTL_SECS: u64 = 604_800;

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("OPENAI_API_KEY environment variable is not set")]
    MissingApiKey,

    #[error("OPENAI_API_KEY is set but empty; refusing to start with a blank secret")]
    EmptyApiKey,

    #[error("invalid value for {var}: {value:?} ({reason})")]
    InvalidValue {
        var: String,
        value: String,
        reason: String,
    },

    #[error(
        "refusing to bind non-loopback address {addr} without explicit opt-in \
         (set AI_PROXY_ALLOW_NON_LOOPBACK=1)"
    )]
    NonLoopbackBind { addr: IpAddr },
}

fn invalid(var: &str, value: &str, reason: &str) -> ConfigError {
    ConfigError::InvalidValue {
        var: var.to_string(),
        value: value.to_string(),
        reason: reason.to_string(),
    }
}

/// The API key travels to `OPENAI_BASE_URL` as a bearer credential, so it
/// must never go over cleartext to a remote host (TASK-300): `https://` is
/// accepted anywhere, `http://` only when the host is loopback — the same
/// `IpAddr::is_loopback` criterion `validate` applies to the bind address,
/// plus the exact hostname `localhost`.
fn validate_openai_base_url(url: &str) -> Result<(), ConfigError> {
    let lower = url.to_ascii_lowercase();
    if lower.starts_with("https://") {
        return Ok(());
    }
    if lower.starts_with("http://") && has_loopback_host(&lower["http://".len()..]) {
        return Ok(());
    }
    Err(invalid(
        "OPENAI_BASE_URL",
        url,
        "must use https://, or http:// only with a loopback host (localhost or a loopback IP)",
    ))
}

/// True when the authority in `after_scheme` (everything after `http://`)
/// names a loopback host: exact `localhost`, or an IP literal for which
/// `IpAddr::is_loopback` holds. Userinfo and port are stripped; anything
/// unparseable fails closed.
fn has_loopback_host(after_scheme: &str) -> bool {
    let authority = after_scheme
        .split(|c| c == '/' || c == '?' || c == '#')
        .next()
        .unwrap_or("");
    let host_port = authority.rsplit('@').next().unwrap_or(authority);
    let host = if let Some(rest) = host_port.strip_prefix('[') {
        // IPv6 literal: the host runs up to ']'.
        match rest.find(']') {
            Some(end) => &rest[..end],
            None => return false,
        }
    } else {
        host_port.split(':').next().unwrap_or("")
    };
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    host.parse::<IpAddr>()
        .map(|ip| ip.is_loopback())
        .unwrap_or(false)
}

#[derive(Clone)]
pub struct AppConfig {
    pub openai_api_key: String,
    pub port: u16,
    pub model: String,
    pub token_threshold: usize,
    pub allowed_origins: Vec<String>,
    /// Bind address. Loopback-only unless `allow_non_loopback` is set.
    pub bind_addr: IpAddr,
    /// Explicit opt-in for non-loopback binds (AI_PROXY_ALLOW_NON_LOOPBACK=1).
    pub allow_non_loopback: bool,
    /// Maximum accepted request body size in bytes.
    pub max_body_bytes: usize,
    /// Maximum number of concurrent upstream provider calls.
    pub max_concurrent: usize,
    /// Timeout for upstream provider calls, in seconds.
    pub upstream_timeout_secs: u64,
    /// OpenAI-compatible API base URL.
    pub openai_base_url: String,
    /// Legacy opt-in (AI_PROXY_ALLOW_ANONYMOUS_LOCAL=1): `Host`-only local
    /// identity without a session token. Default `false` (fail-closed):
    /// `/v1/propose` requires a session issued by `GET /v1/session`.
    pub allow_anonymous_local: bool,
    /// Session lifetime in seconds.
    pub session_ttl_secs: u64,
    /// Maximum provider calls per session (accumulated, process lifetime).
    pub max_calls_per_session: usize,
    /// Maximum provider calls for the whole process.
    pub max_calls_global: usize,
    /// Maximum accumulated provider-reported tokens per session.
    pub max_tokens_per_session: u64,
    /// Maximum accumulated provider-reported tokens for the process.
    pub max_tokens_global: u64,
}

/// Manual `Debug` (TASK-300, same pattern as TASK-261's `SandboxConfig`):
/// the derived impl printed `openai_api_key` verbatim, so any diagnostic
/// formatting of the config leaked the provider credential. The key
/// renders as `<redacted>`; every other field is shown as-is.
impl std::fmt::Debug for AppConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppConfig")
            .field("openai_api_key", &"<redacted>")
            .field("port", &self.port)
            .field("model", &self.model)
            .field("token_threshold", &self.token_threshold)
            .field("allowed_origins", &self.allowed_origins)
            .field("bind_addr", &self.bind_addr)
            .field("allow_non_loopback", &self.allow_non_loopback)
            .field("max_body_bytes", &self.max_body_bytes)
            .field("max_concurrent", &self.max_concurrent)
            .field("upstream_timeout_secs", &self.upstream_timeout_secs)
            .field("openai_base_url", &self.openai_base_url)
            .field("allow_anonymous_local", &self.allow_anonymous_local)
            .field("session_ttl_secs", &self.session_ttl_secs)
            .field("max_calls_per_session", &self.max_calls_per_session)
            .field("max_calls_global", &self.max_calls_global)
            .field("max_tokens_per_session", &self.max_tokens_per_session)
            .field("max_tokens_global", &self.max_tokens_global)
            .finish()
    }
}

impl AppConfig {
    /// Load configuration from environment variables.
    ///
    /// # Errors
    /// Returns an error when a required secret is missing/empty or any
    /// configured value is invalid or unsafe. Nothing silently defaults
    /// over a malformed explicit value.
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    /// Load configuration from an arbitrary lookup (used by tests so they
    /// never touch the process environment or real secrets).
    pub fn from_lookup<F>(lookup: F) -> Result<Self, ConfigError>
    where
        F: Fn(&str) -> Option<String>,
    {
        let openai_api_key = lookup("OPENAI_API_KEY").ok_or(ConfigError::MissingApiKey)?;
        let openai_api_key = openai_api_key.trim().to_string();
        if openai_api_key.is_empty() {
            return Err(ConfigError::EmptyApiKey);
        }

        let port_raw = lookup("PORT").unwrap_or_else(|| DEFAULT_PORT.to_string());
        let port: u16 = port_raw
            .trim()
            .parse()
            .map_err(|_| invalid("PORT", &port_raw, "must be a port number 1-65535"))?;
        if port == 0 {
            return Err(invalid("PORT", &port_raw, "port 0 is not allowed"));
        }

        let bind_raw = lookup("BIND_ADDR").unwrap_or_else(|| "127.0.0.1".to_string());
        let bind_addr: IpAddr = bind_raw
            .trim()
            .parse()
            .map_err(|_| invalid("BIND_ADDR", &bind_raw, "must be a valid IP address"))?;

        let allow_non_loopback = parse_opt_in_flag(
            "AI_PROXY_ALLOW_NON_LOOPBACK",
            lookup("AI_PROXY_ALLOW_NON_LOOPBACK"),
        )?;
        let allow_anonymous_local = parse_opt_in_flag(
            "AI_PROXY_ALLOW_ANONYMOUS_LOCAL",
            lookup("AI_PROXY_ALLOW_ANONYMOUS_LOCAL"),
        )?;

        let model = lookup("OPENAI_MODEL").unwrap_or_else(|| DEFAULT_MODEL.to_string());
        if model.trim().is_empty() {
            return Err(invalid(
                "OPENAI_MODEL",
                &model,
                "model name must be non-empty",
            ));
        }

        let threshold_raw =
            lookup("TOKEN_THRESHOLD").unwrap_or_else(|| DEFAULT_TOKEN_THRESHOLD.to_string());
        let token_threshold: usize = threshold_raw.trim().parse().map_err(|_| {
            invalid("TOKEN_THRESHOLD", &threshold_raw, "must be an integer")
        })?;
        if !(MIN_TOKEN_THRESHOLD..=MAX_TOKEN_THRESHOLD).contains(&token_threshold) {
            return Err(invalid(
                "TOKEN_THRESHOLD",
                &threshold_raw,
                &format!(
                    "must be between {MIN_TOKEN_THRESHOLD} and {MAX_TOKEN_THRESHOLD}"
                ),
            ));
        }

        let allowed_origins_raw =
            lookup("ALLOWED_ORIGINS").unwrap_or_else(|| DEFAULT_ALLOWED_ORIGINS.to_string());
        let allowed_origins = parse_allowed_origins(&allowed_origins_raw)?;

        let max_body_raw =
            lookup("MAX_BODY_BYTES").unwrap_or_else(|| DEFAULT_MAX_BODY_BYTES.to_string());
        let max_body_bytes: usize = max_body_raw
            .trim()
            .parse()
            .map_err(|_| invalid("MAX_BODY_BYTES", &max_body_raw, "must be an integer"))?;
        if !(MIN_MAX_BODY_BYTES..=MAX_MAX_BODY_BYTES).contains(&max_body_bytes) {
            return Err(invalid(
                "MAX_BODY_BYTES",
                &max_body_raw,
                &format!(
                    "must be between {MIN_MAX_BODY_BYTES} and {MAX_MAX_BODY_BYTES}"
                ),
            ));
        }

        let max_concurrent_raw =
            lookup("MAX_CONCURRENT_REQUESTS").unwrap_or_else(|| DEFAULT_MAX_CONCURRENT.to_string());
        let max_concurrent: usize = max_concurrent_raw.trim().parse().map_err(|_| {
            invalid(
                "MAX_CONCURRENT_REQUESTS",
                &max_concurrent_raw,
                "must be an integer",
            )
        })?;
        if !(1..=MAX_CONCURRENT_LIMIT).contains(&max_concurrent) {
            return Err(invalid(
                "MAX_CONCURRENT_REQUESTS",
                &max_concurrent_raw,
                &format!("must be between 1 and {MAX_CONCURRENT_LIMIT}"),
            ));
        }

        let timeout_raw = lookup("UPSTREAM_TIMEOUT_SECS")
            .unwrap_or_else(|| DEFAULT_UPSTREAM_TIMEOUT_SECS.to_string());
        let upstream_timeout_secs: u64 = timeout_raw.trim().parse().map_err(|_| {
            invalid("UPSTREAM_TIMEOUT_SECS", &timeout_raw, "must be an integer")
        })?;
        if !(1..=MAX_UPSTREAM_TIMEOUT_SECS).contains(&upstream_timeout_secs) {
            return Err(invalid(
                "UPSTREAM_TIMEOUT_SECS",
                &timeout_raw,
                &format!("must be between 1 and {MAX_UPSTREAM_TIMEOUT_SECS}"),
            ));
        }

        let openai_base_url = lookup("OPENAI_BASE_URL")
            .unwrap_or_else(|| DEFAULT_OPENAI_BASE_URL.to_string());
        let openai_base_url = openai_base_url.trim().trim_end_matches('/').to_string();
        validate_openai_base_url(&openai_base_url)?;

        let session_ttl_secs = parse_bounded_u64(
            &lookup,
            "AI_PROXY_SESSION_TTL_SECS",
            DEFAULT_SESSION_TTL_SECS,
            MIN_SESSION_TTL_SECS,
            MAX_SESSION_TTL_SECS,
        )?;
        let max_calls_per_session = parse_bounded_usize(
            &lookup,
            "AI_PROXY_MAX_CALLS_PER_SESSION",
            DEFAULT_MAX_CALLS_PER_SESSION,
            MAX_CALLS_PER_SESSION_LIMIT,
        )?;
        let max_calls_global = parse_bounded_usize(
            &lookup,
            "AI_PROXY_MAX_CALLS_GLOBAL",
            DEFAULT_MAX_CALLS_GLOBAL,
            MAX_CALLS_GLOBAL_LIMIT,
        )?;
        let max_tokens_per_session = parse_bounded_u64(
            &lookup,
            "AI_PROXY_MAX_TOKENS_PER_SESSION",
            DEFAULT_MAX_TOKENS_PER_SESSION,
            1,
            MAX_TOKENS_LIMIT,
        )?;
        let max_tokens_global = parse_bounded_u64(
            &lookup,
            "AI_PROXY_MAX_TOKENS_GLOBAL",
            DEFAULT_MAX_TOKENS_GLOBAL,
            1,
            MAX_TOKENS_LIMIT,
        )?;

        let config = Self {
            openai_api_key,
            port,
            model,
            token_threshold,
            allowed_origins,
            bind_addr,
            allow_non_loopback,
            max_body_bytes,
            max_concurrent,
            upstream_timeout_secs,
            openai_base_url,
            allow_anonymous_local,
            session_ttl_secs,
            max_calls_per_session,
            max_calls_global,
            max_tokens_per_session,
            max_tokens_global,
        };
        config.validate()?;
        Ok(config)
    }

    /// Validate the whole configuration. Called by `from_lookup` and again
    /// by `main` after CLI overrides are applied, so no code path can run
    /// with an unvalidated or unsafe configuration.
    ///
    /// # Errors
    /// Returns `ConfigError` describing the first violated invariant.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.openai_api_key.trim().is_empty() {
            return Err(ConfigError::EmptyApiKey);
        }
        if self.port == 0 {
            return Err(invalid("PORT", "0", "port 0 is not allowed"));
        }
        if self.model.trim().is_empty() {
            return Err(invalid("OPENAI_MODEL", &self.model, "model name must be non-empty"));
        }
        if !(MIN_TOKEN_THRESHOLD..=MAX_TOKEN_THRESHOLD).contains(&self.token_threshold) {
            return Err(invalid(
                "TOKEN_THRESHOLD",
                &self.token_threshold.to_string(),
                &format!(
                    "must be between {MIN_TOKEN_THRESHOLD} and {MAX_TOKEN_THRESHOLD}"
                ),
            ));
        }
        if self.allowed_origins.is_empty() {
            return Err(invalid(
                "ALLOWED_ORIGINS",
                "",
                "at least one origin is required; wildcard/empty CORS is refused",
            ));
        }
        for origin in &self.allowed_origins {
            if origin == "*" {
                return Err(invalid(
                    "ALLOWED_ORIGINS",
                    origin,
                    "wildcard origin is refused",
                ));
            }
            if !(origin.starts_with("http://") || origin.starts_with("https://")) {
                return Err(invalid(
                    "ALLOWED_ORIGINS",
                    origin,
                    "origins must start with http:// or https://",
                ));
            }
        }
        if !(MIN_MAX_BODY_BYTES..=MAX_MAX_BODY_BYTES).contains(&self.max_body_bytes) {
            return Err(invalid(
                "MAX_BODY_BYTES",
                &self.max_body_bytes.to_string(),
                &format!(
                    "must be between {MIN_MAX_BODY_BYTES} and {MAX_MAX_BODY_BYTES}"
                ),
            ));
        }
        if !(1..=MAX_CONCURRENT_LIMIT).contains(&self.max_concurrent) {
            return Err(invalid(
                "MAX_CONCURRENT_REQUESTS",
                &self.max_concurrent.to_string(),
                &format!("must be between 1 and {MAX_CONCURRENT_LIMIT}"),
            ));
        }
        if !(1..=MAX_UPSTREAM_TIMEOUT_SECS).contains(&self.upstream_timeout_secs) {
            return Err(invalid(
                "UPSTREAM_TIMEOUT_SECS",
                &self.upstream_timeout_secs.to_string(),
                &format!("must be between 1 and {MAX_UPSTREAM_TIMEOUT_SECS}"),
            ));
        }
        validate_openai_base_url(&self.openai_base_url)?;
        if !self.bind_addr.is_loopback() && !self.allow_non_loopback {
            return Err(ConfigError::NonLoopbackBind {
                addr: self.bind_addr,
            });
        }
        if !(MIN_SESSION_TTL_SECS..=MAX_SESSION_TTL_SECS).contains(&self.session_ttl_secs) {
            return Err(invalid(
                "AI_PROXY_SESSION_TTL_SECS",
                &self.session_ttl_secs.to_string(),
                &format!("must be between {MIN_SESSION_TTL_SECS} and {MAX_SESSION_TTL_SECS}"),
            ));
        }
        if !(1..=MAX_CALLS_PER_SESSION_LIMIT).contains(&self.max_calls_per_session) {
            return Err(invalid(
                "AI_PROXY_MAX_CALLS_PER_SESSION",
                &self.max_calls_per_session.to_string(),
                &format!("must be between 1 and {MAX_CALLS_PER_SESSION_LIMIT}"),
            ));
        }
        if !(1..=MAX_CALLS_GLOBAL_LIMIT).contains(&self.max_calls_global) {
            return Err(invalid(
                "AI_PROXY_MAX_CALLS_GLOBAL",
                &self.max_calls_global.to_string(),
                &format!("must be between 1 and {MAX_CALLS_GLOBAL_LIMIT}"),
            ));
        }
        if !(1..=MAX_TOKENS_LIMIT).contains(&self.max_tokens_per_session) {
            return Err(invalid(
                "AI_PROXY_MAX_TOKENS_PER_SESSION",
                &self.max_tokens_per_session.to_string(),
                &format!("must be between 1 and {MAX_TOKENS_LIMIT}"),
            ));
        }
        if !(1..=MAX_TOKENS_LIMIT).contains(&self.max_tokens_global) {
            return Err(invalid(
                "AI_PROXY_MAX_TOKENS_GLOBAL",
                &self.max_tokens_global.to_string(),
                &format!("must be between 1 and {MAX_TOKENS_LIMIT}"),
            ));
        }
        Ok(())
    }

    /// Socket address the server should bind (validated loopback unless the
    /// operator explicitly opted in to a non-loopback bind).
    pub fn bind_socket_addr(&self) -> SocketAddr {
        SocketAddr::new(self.bind_addr, self.port)
    }
}

fn parse_opt_in_flag(var: &str, raw: Option<String>) -> Result<bool, ConfigError> {
    match raw {
        None => Ok(false),
        Some(value) => match value.trim().to_ascii_lowercase().as_str() {
            "" | "0" | "false" | "no" => Ok(false),
            "1" | "true" | "yes" => Ok(true),
            _ => Err(invalid(
                var,
                &value,
                "must be one of 1/true/yes (opt-in) or 0/false/no",
            )),
        },
    }
}

fn parse_bounded_usize<F: Fn(&str) -> Option<String>>(
    lookup: &F,
    var: &str,
    default: usize,
    max: usize,
) -> Result<usize, ConfigError> {
    let raw = lookup(var).unwrap_or_else(|| default.to_string());
    let value: usize = raw
        .trim()
        .parse()
        .map_err(|_| invalid(var, &raw, "must be an integer"))?;
    if !(1..=max).contains(&value) {
        return Err(invalid(var, &raw, &format!("must be between 1 and {max}")));
    }
    Ok(value)
}

fn parse_bounded_u64<F: Fn(&str) -> Option<String>>(
    lookup: &F,
    var: &str,
    default: u64,
    min: u64,
    max: u64,
) -> Result<u64, ConfigError> {
    let raw = lookup(var).unwrap_or_else(|| default.to_string());
    let value: u64 = raw
        .trim()
        .parse()
        .map_err(|_| invalid(var, &raw, "must be an integer"))?;
    if !(min..=max).contains(&value) {
        return Err(invalid(
            var,
            &raw,
            &format!("must be between {min} and {max}"),
        ));
    }
    Ok(value)
}

fn parse_allowed_origins(raw: &str) -> Result<Vec<String>, ConfigError> {
    let origins: Vec<String> = raw
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if origins.is_empty() {
        return Err(invalid(
            "ALLOWED_ORIGINS",
            raw,
            "at least one origin is required; empty/wildcard CORS is refused",
        ));
    }
    for origin in &origins {
        if origin == "*" {
            return Err(invalid(
                "ALLOWED_ORIGINS",
                origin,
                "wildcard origin is refused",
            ));
        }
        if !(origin.starts_with("http://") || origin.starts_with("https://")) {
            return Err(invalid(
                "ALLOWED_ORIGINS",
                origin,
                "origins must start with http:// or https://",
            ));
        }
    }
    Ok(origins)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn lookup_from(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |name| map.get(name).cloned()
    }

    #[test]
    fn missing_api_key_is_rejected() {
        let result = AppConfig::from_lookup(lookup_from(&[]));
        assert!(matches!(result.unwrap_err(), ConfigError::MissingApiKey));
    }

    #[test]
    fn empty_api_key_is_rejected() {
        let result = AppConfig::from_lookup(lookup_from(&[("OPENAI_API_KEY", "   ")]));
        assert!(matches!(result.unwrap_err(), ConfigError::EmptyApiKey));
    }

    #[test]
    fn defaults_are_sane_and_loopback() {
        let config =
            AppConfig::from_lookup(lookup_from(&[("OPENAI_API_KEY", "sk-test")])).unwrap();
        assert_eq!(config.port, DEFAULT_PORT);
        assert!(config.bind_addr.is_loopback());
        assert!(!config.allow_non_loopback);
        assert_eq!(config.max_body_bytes, DEFAULT_MAX_BODY_BYTES);
        assert_eq!(config.max_concurrent, DEFAULT_MAX_CONCURRENT);
        assert_eq!(config.upstream_timeout_secs, DEFAULT_UPSTREAM_TIMEOUT_SECS);
        assert_eq!(config.allowed_origins, vec!["http://localhost:5173"]);
        // TASK-199: session identity is fail-closed by default and budgets
        // have sane restrictive defaults.
        assert!(!config.allow_anonymous_local);
        assert_eq!(config.session_ttl_secs, DEFAULT_SESSION_TTL_SECS);
        assert_eq!(config.max_calls_per_session, DEFAULT_MAX_CALLS_PER_SESSION);
        assert_eq!(config.max_calls_global, DEFAULT_MAX_CALLS_GLOBAL);
        assert_eq!(config.max_tokens_per_session, DEFAULT_MAX_TOKENS_PER_SESSION);
        assert_eq!(config.max_tokens_global, DEFAULT_MAX_TOKENS_GLOBAL);
    }

    #[test]
    fn invalid_port_is_rejected_not_defaulted() {
        let result = AppConfig::from_lookup(lookup_from(&[
            ("OPENAI_API_KEY", "sk-test"),
            ("PORT", "not-a-port"),
        ]));
        assert!(matches!(
            result.unwrap_err(),
            ConfigError::InvalidValue { .. }
        ));
    }

    #[test]
    fn port_zero_is_rejected() {
        let result = AppConfig::from_lookup(lookup_from(&[
            ("OPENAI_API_KEY", "sk-test"),
            ("PORT", "0"),
        ]));
        assert!(matches!(
            result.unwrap_err(),
            ConfigError::InvalidValue { .. }
        ));
    }

    #[test]
    fn invalid_token_threshold_is_rejected() {
        let result = AppConfig::from_lookup(lookup_from(&[
            ("OPENAI_API_KEY", "sk-test"),
            ("TOKEN_THRESHOLD", "soon"),
        ]));
        assert!(matches!(
            result.unwrap_err(),
            ConfigError::InvalidValue { .. }
        ));
    }

    #[test]
    fn wildcard_origin_is_rejected() {
        let result = AppConfig::from_lookup(lookup_from(&[
            ("OPENAI_API_KEY", "sk-test"),
            ("ALLOWED_ORIGINS", "*"),
        ]));
        assert!(matches!(
            result.unwrap_err(),
            ConfigError::InvalidValue { .. }
        ));
    }

    #[test]
    fn empty_origins_are_rejected() {
        let result = AppConfig::from_lookup(lookup_from(&[
            ("OPENAI_API_KEY", "sk-test"),
            ("ALLOWED_ORIGINS", " , ,"),
        ]));
        assert!(matches!(
            result.unwrap_err(),
            ConfigError::InvalidValue { .. }
        ));
    }

    #[test]
    fn non_loopback_bind_is_rejected_without_opt_in() {
        let result = AppConfig::from_lookup(lookup_from(&[
            ("OPENAI_API_KEY", "sk-test"),
            ("BIND_ADDR", "0.0.0.0"),
        ]));
        assert!(matches!(
            result.unwrap_err(),
            ConfigError::NonLoopbackBind { .. }
        ));
    }

    #[test]
    fn non_loopback_bind_requires_explicit_opt_in() {
        let config = AppConfig::from_lookup(lookup_from(&[
            ("OPENAI_API_KEY", "sk-test"),
            ("BIND_ADDR", "0.0.0.0"),
            ("AI_PROXY_ALLOW_NON_LOOPBACK", "1"),
        ]))
        .unwrap();
        assert!(!config.bind_addr.is_loopback());
        assert!(config.allow_non_loopback);
    }

    #[test]
    fn out_of_range_limits_are_rejected() {
        for (var, value) in [
            ("MAX_BODY_BYTES", "10"),
            ("MAX_BODY_BYTES", "999999999"),
            ("MAX_CONCURRENT_REQUESTS", "0"),
            ("MAX_CONCURRENT_REQUESTS", "65"),
            ("UPSTREAM_TIMEOUT_SECS", "0"),
            ("UPSTREAM_TIMEOUT_SECS", "301"),
            ("OPENAI_BASE_URL", "ftp://example.com"),
            ("OPENAI_MODEL", "  "),
        ] {
            let result = AppConfig::from_lookup(lookup_from(&[
                ("OPENAI_API_KEY", "sk-test"),
                (var, value),
            ]));
            assert!(
                matches!(result.unwrap_err(), ConfigError::InvalidValue { .. }),
                "{var}={value} must be rejected"
            );
        }
    }

    #[test]
    fn debug_output_redacts_the_api_key() {
        let secret = "sk-DO-NOT-LEAK-TASK300";
        let config = AppConfig::from_lookup(lookup_from(&[("OPENAI_API_KEY", secret)])).unwrap();
        for rendered in [format!("{config:?}"), format!("{config:#?}")] {
            assert!(
                !rendered.contains(secret),
                "Debug must never print the API key: {rendered}"
            );
            assert!(rendered.contains("<redacted>"), "got: {rendered}");
            assert!(rendered.contains("AppConfig"), "got: {rendered}");
        }
    }

    #[test]
    fn openai_base_url_requires_https_unless_loopback() {
        for allowed in [
            "https://api.openai.com/v1",
            "https://example.com/v1",
            "http://localhost:11434/v1",
            "http://127.0.0.1:8080/v1",
            "http://[::1]:8080/v1",
        ] {
            let config = AppConfig::from_lookup(lookup_from(&[
                ("OPENAI_API_KEY", "sk-test"),
                ("OPENAI_BASE_URL", allowed),
            ]))
            .unwrap_or_else(|e| panic!("{allowed} must be accepted: {e}"));
            assert_eq!(config.openai_base_url, allowed.trim_end_matches('/'));
        }
        for rejected in [
            "http://api.openai.com/v1",
            "http://example.com",
            "http://10.0.0.1:8080",
            "http://192.168.1.5",
            "http://0.0.0.0:8080",
            "http://localhost.evil.com",
            "http://[::2]:8080",
            "http://",
            "ftp://example.com",
        ] {
            let result = AppConfig::from_lookup(lookup_from(&[
                ("OPENAI_API_KEY", "sk-test"),
                ("OPENAI_BASE_URL", rejected),
            ]));
            assert!(
                matches!(result.unwrap_err(), ConfigError::InvalidValue { .. }),
                "{rejected} must be rejected (cleartext to a non-loopback host)"
            );
        }
    }

    #[test]
    fn validate_rejects_cleartext_remote_base_url() {
        let mut config =
            AppConfig::from_lookup(lookup_from(&[("OPENAI_API_KEY", "sk-test")])).unwrap();
        config.openai_base_url = "http://example.com/v1".to_string();
        assert!(matches!(
            config.validate().unwrap_err(),
            ConfigError::InvalidValue { .. }
        ));
    }
}
