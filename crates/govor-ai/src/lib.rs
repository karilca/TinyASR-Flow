//! Optional local OpenAI-compatible AI text engine (Ollama `127.0.0.1:11434/v1` by default).
//! Enforces strict loopback-only URL policy unless explicitly opted in, treats all
//! transcripts as inert data inside delimiters, disables thinking, uses `temperature = 0`,
//! and validates every cleanup response before use.

pub mod benchmark;
pub mod client;
pub mod validator;

use std::future::Future;
use std::pin::Pin;

use govor_core::config::AppStyle;
use thiserror::Error;

pub use client::{LocalOpenAiEngine, setup_instructions};
pub use validator::{ValidationFailure, validate_cleanup_output};

pub const DEFAULT_OLLAMA_ENDPOINT: &str = "http://127.0.0.1:11434/v1";
pub const CLEANUP_TIMEOUT_MS: u64 = 4_000;
pub const COMMAND_TIMEOUT_MS: u64 = 30_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CleanupMode {
    Medium,
    High,
}

#[derive(Debug, Clone)]
pub struct AiConfig {
    pub endpoint: String,
    pub model: String,
    pub allow_remote: bool,
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            endpoint: DEFAULT_OLLAMA_ENDPOINT.to_string(),
            model: String::new(),
            allow_remote: false,
        }
    }
}

#[derive(Debug, Error)]
pub enum AiError {
    #[error("remote AI endpoint blocked: enable explicit opt-in to send text off this computer")]
    RemoteEndpointBlocked,
    #[error("invalid endpoint URL: {0}")]
    InvalidUrl(String),
    #[error("no AI model selected")]
    NoModelSelected,
    #[error("AI request timed out")]
    Timeout,
    #[error("AI request cancelled")]
    Cancelled,
    #[error("AI server error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("AI returned empty or malformed response")]
    BadResponse,
    #[error("AI cleanup output failed validation: {0}")]
    Validation(#[from] ValidationFailure),
}

/// Returns `true` strictly for loopback hosts (`127.0.0.1`, `localhost`, `::1`).
pub fn is_loopback_endpoint(raw_url: &str) -> bool {
    let trimmed = raw_url.trim();
    let Some(after_scheme) = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))
    else {
        return false;
    };
    let authority = after_scheme.split(['/', '?', '#']).next().unwrap_or("");
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, hp)| hp);
    let host = if let Some(rest) = host_port.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        host_port.split(':').next().unwrap_or("")
    };
    matches!(
        host.to_ascii_lowercase().as_str(),
        "127.0.0.1" | "localhost" | "::1"
    )
}

/// Async trait implemented by local OpenAI-compatible AI backends.
pub trait TextEngine: Send + Sync {
    fn list_models(
        &self,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<String>, AiError>> + Send + '_>>;

    fn cleanup(
        &self,
        text: &str,
        lang: &str,
        mode: CleanupMode,
        style: AppStyle,
        expected_placeholders: &[String],
        dictionary_terms: &[String],
    ) -> Pin<Box<dyn Future<Output = Result<String, AiError>> + Send + '_>>;

    fn command(
        &self,
        instruction: &str,
        selected_text: Option<&str>,
    ) -> Pin<Box<dyn Future<Output = Result<String, AiError>> + Send + '_>>;

    fn transform(
        &self,
        instruction: &str,
        selected_text: &str,
    ) -> Pin<Box<dyn Future<Output = Result<String, AiError>> + Send + '_>>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_guard_blocks_remote_hosts() {
        assert!(is_loopback_endpoint("http://127.0.0.1:11434/v1"));
        assert!(is_loopback_endpoint("http://localhost:11434/v1"));
        assert!(is_loopback_endpoint("http://[::1]:11434/v1"));
        assert!(!is_loopback_endpoint("https://api.openai.com/v1"));
        assert!(!is_loopback_endpoint("http://192.168.1.50:11434/v1"));
        assert!(!is_loopback_endpoint("http://localhost.evil.com/v1"));
    }
}
