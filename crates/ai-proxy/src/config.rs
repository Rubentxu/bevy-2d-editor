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

const MIN_MAX_BODY_BYTES: usize = 1024;
const MAX_MAX_BODY_BYTES: usize = 16 * 1024 * 1024;
const MIN_TOKEN_THRESHOLD: usize = 100;
const MAX_TOKEN_THRESHOLD: usize = 1_000_000;
const MAX_CONCURRENT_LIMIT: usize = 64;
const MAX_UPSTREAM_TIMEOUT_SECS: u64 = 300;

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

#[derive(Debug, Clone)]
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

        let allow_non_loopback = parse_opt_in_flag(lookup("AI_PROXY_ALLOW_NON_LOOPBACK"))?;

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
        if !(openai_base_url.starts_with("https://") || openai_base_url.starts_with("http://"))
        {
            return Err(invalid(
                "OPENAI_BASE_URL",
                &openai_base_url,
                "must start with http:// or https://",
            ));
        }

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
        if !(self.openai_base_url.starts_with("https://")
            || self.openai_base_url.starts_with("http://"))
        {
            return Err(invalid(
                "OPENAI_BASE_URL",
                &self.openai_base_url,
                "must start with http:// or https://",
            ));
        }
        if !self.bind_addr.is_loopback() && !self.allow_non_loopback {
            return Err(ConfigError::NonLoopbackBind {
                addr: self.bind_addr,
            });
        }
        Ok(())
    }

    /// Socket address the server should bind (validated loopback unless the
    /// operator explicitly opted in to a non-loopback bind).
    pub fn bind_socket_addr(&self) -> SocketAddr {
        SocketAddr::new(self.bind_addr, self.port)
    }
}

fn parse_opt_in_flag(raw: Option<String>) -> Result<bool, ConfigError> {
    match raw {
        None => Ok(false),
        Some(value) => match value.trim().to_ascii_lowercase().as_str() {
            "" | "0" | "false" | "no" => Ok(false),
            "1" | "true" | "yes" => Ok(true),
            _ => Err(invalid(
                "AI_PROXY_ALLOW_NON_LOOPBACK",
                &value,
                "must be one of 1/true/yes (opt-in) or 0/false/no",
            )),
        },
    }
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
}
