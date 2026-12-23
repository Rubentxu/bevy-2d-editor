//! OpenAI Chat Completions client using reqwest.

use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::function_calling::{parse_tool_calls, propose_commands_schema, CommandEnvelope};
use crate::config::{DEFAULT_OPENAI_BASE_URL, DEFAULT_UPSTREAM_TIMEOUT_SECS};
use crate::error::AppError;

/// Replace every occurrence of the secret in `text` with `[REDACTED]`.
///
/// Applied to all upstream-derived error strings so the configured API key
/// can never leak into an HTTP response or log line, even if a (fake or
/// real) upstream echoes credentials back in an error body.
pub fn redact_secret(secret: &str, text: &str) -> String {
    if secret.is_empty() {
        text.to_string()
    } else {
        text.replace(secret, "[REDACTED]")
    }
}

/// Maximum upstream error-body characters forwarded to the client.
const MAX_UPSTREAM_ERROR_CHARS: usize = 512;

/// Request body sent to OpenAI's /chat/completions endpoint.
#[derive(Debug, Serialize)]
struct ChatRequest<'a> {
    model: &'a str,
    messages: Vec<Message<'a>>,
    tools: Vec<Value>,
    #[serde(rename = "tool_choice")]
    tool_choice: ToolChoice,
}

#[derive(Debug, Serialize)]
struct Message<'a> {
    role: &'a str,
    content: &'a str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "lowercase")]
enum ToolChoice {
    Auto,
}

/// Token usage reported by an OpenAI-compatible provider (TASK-199).
/// All fields are optional: some providers omit `usage` entirely, in
/// which case no tokens are accounted (calls are always accounted).
#[derive(Debug, Deserialize, Clone, Copy, Default)]
pub struct Usage {
    #[serde(default)]
    pub prompt_tokens: Option<u64>,
    #[serde(default)]
    pub completion_tokens: Option<u64>,
    #[serde(default)]
    pub total_tokens: Option<u64>,
}

impl Usage {
    /// Total tokens for budget accounting: the provider-reported total,
    /// or prompt+completion when only the parts are reported.
    pub fn total(&self) -> Option<u64> {
        self.total_tokens
            .or_else(|| match (self.prompt_tokens, self.completion_tokens) {
                (Some(p), Some(c)) => Some(p.saturating_add(c)),
                (Some(p), None) => Some(p),
                (None, Some(c)) => Some(c),
                (None, None) => None,
            })
    }
}

/// OpenAI API response body.
#[derive(Debug, Deserialize)]
struct ChatResponse {
    // The model that was used
    #[serde(default)]
    model: Option<String>,
    /// Choices array — we use the first choice's message.
    #[serde(default)]
    choices: Vec<Choice>,
    /// Provider-reported token usage, when present.
    #[serde(default)]
    usage: Option<Usage>,
}

#[derive(Debug, Deserialize)]
struct Choice {
    message: ResponseMessage,
}

#[derive(Debug, Deserialize)]
struct ResponseMessage {
    #[serde(default)]
    tool_calls: Vec<Value>,
    #[serde(default)]
    content: Option<String>,
}

/// Client for calling the OpenAI Chat Completions API with function-calling.
#[derive(Clone)]
pub struct OpenAIClient {
    http: Client,
    api_key: String,
    model: String,
    endpoint: String,
}

impl OpenAIClient {
    /// Create a new OpenAI client against the default OpenAI endpoint.
    pub fn new(api_key: String, model: String) -> Self {
        Self::with_endpoint(
            api_key,
            model,
            DEFAULT_OPENAI_BASE_URL.to_string(),
            DEFAULT_UPSTREAM_TIMEOUT_SECS,
        )
    }

    /// Create a client against a configurable OpenAI-compatible base URL
    /// (`{base}/chat/completions`) with an explicit upstream timeout.
    /// Tests point this at a loopback fake provider; production uses the
    /// validated `OPENAI_BASE_URL` from configuration.
    pub fn with_endpoint(
        api_key: String,
        model: String,
        base_url: String,
        timeout_secs: u64,
    ) -> Self {
        let endpoint = format!("{}/chat/completions", base_url.trim_end_matches('/'));
        let http = Client::builder()
            .timeout(std::time::Duration::from_secs(timeout_secs.max(1)))
            .build()
            .expect("reqwest Client must be buildable");
        Self {
            http,
            api_key,
            model,
            endpoint,
        }
    }

    /// Full chat-completions endpoint URL (never contains the API key).
    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    /// Call OpenAI with a user prompt and return parsed `CommandEnvelope`s.
    ///
    /// # Errors
    /// Returns `AppError::OpenAIError` on network failure, HTTP non-2xx, or API error.
    pub async fn propose_commands(
        &self,
        system_prompt: &str,
        user_prompt: &str,
    ) -> Result<(Vec<CommandEnvelope>, String, Option<Usage>), AppError> {
        let tool_schema = propose_commands_schema();

        let request_body = ChatRequest {
            model: &self.model,
            messages: vec![
                Message {
                    role: "system",
                    content: system_prompt,
                },
                Message {
                    role: "user",
                    content: user_prompt,
                },
            ],
            tools: vec![tool_schema],
            tool_choice: ToolChoice::Auto,
        };

        let response = self
            .http
            .post(&self.endpoint)
            .header("Authorization", format!("Bearer {}", self.api_key))
            .header("Content-Type", "application/json")
            .json(&request_body)
            .send()
            .await
            .map_err(|e| {
                AppError::OpenAIError(redact_secret(
                    &self.api_key,
                    &format!("request failed: {}", e),
                ))
            })?;

        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            let body = redact_secret(&self.api_key, &body);
            let truncated: String = body.chars().take(MAX_UPSTREAM_ERROR_CHARS).collect();
            return Err(AppError::OpenAIError(format!(
                "HTTP {}: {}",
                status.as_u16(),
                truncated
            )));
        }

        let chat_resp: ChatResponse = response.json().await.map_err(|e| {
            AppError::OpenAIError(redact_secret(
                &self.api_key,
                &format!("failed to parse response: {}", e),
            ))
        })?;

        let model = chat_resp.model.unwrap_or_else(|| self.model.clone());

        let choice = chat_resp
            .choices
            .into_iter()
            .next()
            .ok_or_else(|| AppError::OpenAIError("no choices in response".to_string()))?;

        let tool_calls = choice.message.tool_calls;

        // Extract rationale from content if available
        let rationale = choice.message.content.filter(|c| !c.is_empty());

        let usage = chat_resp.usage;
        let envelopes = parse_tool_calls(tool_calls, &model, rationale);
        Ok((envelopes, model, usage))
    }
}

#[cfg(test)]
mod tests {
    // Integration tests using wiremock are in the integration test file.
    // Unit tests for the client itself are minimal since it requires network.

    use super::*;

    #[test]
    fn test_openai_client_creation() {
        let client = OpenAIClient::new("sk-test".to_string(), "gpt-4o".to_string());
        assert_eq!(client.model, "gpt-4o");
    }

    #[test]
    fn test_redact_secret_removes_all_occurrences() {
        let redacted = redact_secret("sk-SENTINEL", "key sk-SENTINEL leaked sk-SENTINEL");
        assert!(!redacted.contains("sk-SENTINEL"));
        assert!(redacted.contains("[REDACTED]"));
    }

    #[test]
    fn test_endpoint_uses_configured_base_url_without_key() {
        let client = OpenAIClient::with_endpoint(
            "sk-SENTINEL".to_string(),
            "gpt-4o".to_string(),
            "http://127.0.0.1:1234/v1".to_string(),
            5,
        );
        assert_eq!(client.endpoint(), "http://127.0.0.1:1234/v1/chat/completions");
        assert!(!client.endpoint().contains("sk-SENTINEL"));
    }
}
