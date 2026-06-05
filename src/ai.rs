use std::time::Duration;

use anyhow::{Context, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize};

use crate::config::AiConfig;

#[derive(Debug, Clone)]
pub struct CommitContext {
    pub commit: String,
    pub metadata: String,
    pub stat: String,
    pub diff: String,
    pub failing_output: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AiInput {
    context: CommitContext,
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
                .timeout(Duration::from_secs(config.timeout_seconds))
                .build()
                .context("failed to build HTTP client")?,
            config,
        })
    }

    pub async fn summarize(&self, input: AiInput) -> Result<String> {
        let key = self
            .config
            .api_key
            .as_deref()
            .context("CULPRIT_API_KEY is required for AI summaries")?;
        let prompt = build_prompt(&input.context, self.config.max_diff_bytes);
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

        let response = self
            .http
            .post(self.config.chat_completions_url())
            .bearer_auth(key)
            .json(&request)
            .send()
            .await
            .context("AI request failed")?
            .error_for_status()
            .context("AI provider returned an error")?
            .json::<ChatResponse>()
            .await
            .context("failed to parse AI response")?;

        Ok(response
            .choices
            .into_iter()
            .next()
            .map(|choice| choice.message.content)
            .unwrap_or_else(|| "AI provider returned no summary.".to_string()))
    }
}

impl From<CommitContext> for AiInput {
    fn from(context: CommitContext) -> Self {
        Self { context }
    }
}

pub fn build_prompt(context: &CommitContext, max_diff_bytes: usize) -> String {
    let diff = truncate_bytes(&context.diff, max_diff_bytes);
    let failing_output = context
        .failing_output
        .as_deref()
        .map(|output| truncate_bytes(output, 8_000))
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
        diff = diff,
    )
}

pub fn truncate_bytes(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_string();
    }

    let mut end = max_bytes;
    while !text.is_char_boundary(end) {
        end -= 1;
    }

    format!("{}\n\n[trimmed to {max_bytes} bytes]", &text[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncates_on_utf8_boundary() {
        let text = "aébc";
        assert_eq!(truncate_bytes(text, 2), "a\n\n[trimmed to 2 bytes]");
    }

    #[test]
    fn prompt_contains_bounded_context() {
        let context = CommitContext {
            commit: "abc123".to_string(),
            metadata: "Author: Ada".to_string(),
            stat: "file.rs | 1 +".to_string(),
            diff: "0123456789".to_string(),
            failing_output: Some("failed assertion".to_string()),
        };

        let prompt = build_prompt(&context, 4);

        assert!(prompt.contains("abc123"));
        assert!(prompt.contains("failed assertion"));
        assert!(prompt.contains("[trimmed to 4 bytes]"));
    }
}
