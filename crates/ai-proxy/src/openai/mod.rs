//! OpenAI API client integration.

mod client;
mod function_calling;

pub use client::{redact_secret, OpenAIClient, Usage};
pub use function_calling::{filter_forbidden_commands, CommandEnvelope};
