use std::time::Duration;

use anyhow::{ensure, Context, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize};

use crate::{
    capture::{truncate_bytes, OUTPUT_BYTES},
    config::AiConfig,
};

#[derive(Debug, Clone)]
pub struct CommitContext {
    pub commit: String,
    pub metadata: String,
    pub stat: String,
    pub diff: String,
    pub failing_output: Option<String>,
}

pub struct AiClient {
    http: Client,
    config: AiConfig,
}

#[derive(Debug, Serialize)]
struct ChatRequest {
    model: String,
    messages: Vec<ChatMessage>,
    temperature: f32,
    max_tokens: u32,
}

#[derive(Debug, Serialize, Deserialize)]
struct ChatMessage {
    role: String,
    content: String,
}

#[derive(Debug, Deserialize)]
struct ChatResponse {
    choices: Vec<ChatChoice>,
}

#[derive(Debug, Deserialize)]
struct ChatChoice {
    message: ChatMessage,
}

impl AiClient {
    pub fn new(config: AiConfig) -> Result<Self> {
        Ok(Self {
            http: Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(config.timeout_seconds))
                .build()
                .context("failed to build HTTP client")?,
            config,
        })
    }

    pub async fn summarize(&self, input: &CommitContext) -> Result<String> {
        let key = self
            .config
            .api_key
            .as_deref()
            .context("CULPRIT_API_KEY is required for AI summaries")?;
        let prompt = build_prompt(input);
        let request = ChatRequest {
            model: self.config.model.clone(),
            temperature: 0.2,
            max_tokens: self.config.max_output_tokens,
            messages: vec![
                ChatMessage {
                    role: "system".to_string(),
                    content: "You are Culprit, a concise senior engineer explaining a suspected bug-introducing commit. Focus on evidence, risk, and next checks.".to_string(),
                },
                ChatMessage {
                    role: "user".to_string(),
                    content: prompt,
                },
            ],
        };

        let mut response = self
            .http
            .post(self.config.endpoint()?)
            .bearer_auth(key)
            .json(&request)
            .send()
            .await
            .context("AI request failed")?
            .error_for_status()
            .context("AI provider returned an error")?;
        ensure!(
            response.status().is_success(),
            "unexpected provider status {}",
            response.status()
        );
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            ensure!(
                body.len() + chunk.len() <= 1_048_576,
                "AI response exceeded 1 MiB"
            );
            body.extend_from_slice(&chunk);
        }
        let response: ChatResponse =
            serde_json::from_slice(&body).context("failed to parse AI response")?;
        response
            .choices
            .into_iter()
            .next()
            .map(|choice| choice.message.content)
            .filter(|text| !text.trim().is_empty())
            .context("AI provider returned no summary")
    }
}

fn build_prompt(context: &CommitContext) -> String {
    let failing_output = context
        .failing_output
        .as_deref()
        .map(|output| truncate_bytes(output, OUTPUT_BYTES))
        .unwrap_or("No failing output was captured.".to_string());

    format!(
        r#"Explain why this commit is suspected of introducing a bug.

Return:
1. Most likely cause
2. Evidence from the diff
3. Risky files or functions
4. Suggested next checks

Commit:
{commit}

Metadata:
{metadata}

Diff stat:
{stat}

Failing output tail:
{failing_output}

Trimmed diff:
{diff}
"#,
        commit = context.commit,
        metadata = context.metadata,
        stat = context.stat,
        failing_output = failing_output,
        diff = context.diff,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_contains_bounded_context() {
        let context = CommitContext {
            commit: "abc123".to_string(),
            metadata: "Author: Ada".to_string(),
            stat: "file.rs | 1 +".to_string(),
            diff: truncate_bytes("0123456789", 4),
            failing_output: Some("failed assertion".to_string()),
        };

        let prompt = build_prompt(&context);

        assert!(prompt.contains("abc123"));
        assert!(prompt.contains("failed assertion"));
        assert!(prompt.contains("[trimmed to 4 bytes]"));
    }
}
