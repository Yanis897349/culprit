use std::{env, fs, path::Path};

use anyhow::{ensure, Context, Result};
use reqwest::Url;
use serde::Deserialize;

const DEFAULT_BASE_URL: &str = "https://api.openai.com/v1";
const DEFAULT_MODEL: &str = "gpt-4.1-mini";
const DEFAULT_MAX_DIFF_BYTES: usize = 24_000;
const DEFAULT_MAX_OUTPUT_TOKENS: u32 = 800;
const DEFAULT_TIMEOUT_SECONDS: u64 = 60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub ai: AiConfig,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiConfig {
    pub api_key: Option<String>,
    pub base_url: String,
    pub model: String,
    pub max_diff_bytes: usize,
    pub max_output_tokens: u32,
    pub timeout_seconds: u64,
}

#[derive(Debug, Deserialize, Default)]
struct FileConfig {
    ai: Option<FileAiConfig>,
}

#[derive(Debug, Deserialize, Default)]
struct FileAiConfig {
    base_url: Option<String>,
    model: Option<String>,
    max_diff_bytes: Option<usize>,
    max_output_tokens: Option<u32>,
    timeout_seconds: Option<u64>,
}

impl Config {
    pub fn load_for_repo(repo_root: &Path) -> Result<Self> {
        Self::from_sources(&repo_root.join(".culprit.toml"), |name| env::var(name).ok())
    }

    fn from_sources(path: &Path, lookup: impl Fn(&str) -> Option<String>) -> Result<Self> {
        let file = if path.exists() {
            let raw = fs::read_to_string(path)
                .with_context(|| format!("failed to read {}", path.display()))?;
            toml::from_str::<FileConfig>(&raw)
                .with_context(|| format!("failed to parse {}", path.display()))?
        } else {
            FileConfig::default()
        };

        let file_ai = file.ai.unwrap_or_default();
        Ok(Self {
            ai: AiConfig {
                api_key: lookup("CULPRIT_API_KEY").filter(|value| !value.is_empty()),
                base_url: lookup("CULPRIT_BASE_URL")
                    .filter(|value| !value.is_empty())
                    .or(file_ai.base_url)
                    .unwrap_or_else(|| DEFAULT_BASE_URL.to_string()),
                model: lookup("CULPRIT_MODEL")
                    .filter(|value| !value.is_empty())
                    .or(file_ai.model)
                    .unwrap_or_else(|| DEFAULT_MODEL.to_string()),
                max_diff_bytes: lookup("CULPRIT_MAX_DIFF_BYTES")
                    .and_then(|value| value.parse().ok())
                    .or(file_ai.max_diff_bytes)
                    .unwrap_or(DEFAULT_MAX_DIFF_BYTES)
                    .min(1_048_576),
                max_output_tokens: lookup("CULPRIT_MAX_OUTPUT_TOKENS")
                    .and_then(|value| value.parse().ok())
                    .or(file_ai.max_output_tokens)
                    .filter(|value| *value > 0)
                    .unwrap_or(DEFAULT_MAX_OUTPUT_TOKENS),
                timeout_seconds: lookup("CULPRIT_TIMEOUT_SECONDS")
                    .and_then(|value| value.parse().ok())
                    .or(file_ai.timeout_seconds)
                    .filter(|value| *value > 0)
                    .unwrap_or(DEFAULT_TIMEOUT_SECONDS),
            },
        })
    }
}

impl AiConfig {
    pub fn available(&self) -> bool {
        self.api_key.is_some()
    }

    pub fn provider_url(&self) -> Result<Url> {
        let url = Url::parse(&self.base_url).context("invalid AI base URL")?;
        ensure!(
            matches!(url.scheme(), "http" | "https")
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none(),
            "use an HTTP(S) base URL without credentials, query, or fragment"
        );
        Ok(url)
    }

    pub fn endpoint(&self) -> Result<Url> {
        let mut url = self.provider_url()?;
        url.set_path(&format!(
            "{}/chat/completions",
            url.path().trim_end_matches('/')
        ));
        Ok(url)
    }

    pub fn check_unattended_endpoint(&self) -> Result<()> {
        ensure!(
            self.base_url.trim_end_matches('/') == DEFAULT_BASE_URL
                || env::var("CULPRIT_BASE_URL").is_ok_and(|url| url == self.base_url),
            "set CULPRIT_BASE_URL to confirm a custom provider for --yes"
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::tempdir;

    use super::*;

    #[test]
    fn loads_defaults_without_file() {
        let dir = tempdir().unwrap();
        let config = Config::from_sources(&dir.path().join(".culprit.toml"), |_| None).unwrap();

        assert_eq!(config.ai.base_url, DEFAULT_BASE_URL);
        assert_eq!(config.ai.model, DEFAULT_MODEL);
        assert_eq!(config.ai.max_diff_bytes, DEFAULT_MAX_DIFF_BYTES);
        assert_eq!(config.ai.max_output_tokens, DEFAULT_MAX_OUTPUT_TOKENS);
        assert_eq!(config.ai.timeout_seconds, DEFAULT_TIMEOUT_SECONDS);
    }

    #[test]
    fn loads_ai_file_config_without_api_key() {
        let dir = tempdir().unwrap();
        let path = dir.path().join(".culprit.toml");
        fs::write(
            &path,
            r#"
[ai]
base_url = "http://localhost:11434/v1"
model = "local-model"
max_diff_bytes = 1000
max_output_tokens = 400
timeout_seconds = 10
"#,
        )
        .unwrap();

        let config = Config::from_sources(&path, |_| None).unwrap();

        assert_eq!(config.ai.base_url, "http://localhost:11434/v1");
        assert_eq!(config.ai.model, "local-model");
        assert_eq!(config.ai.max_diff_bytes, 1000);
        assert_eq!(config.ai.max_output_tokens, 400);
        assert_eq!(config.ai.timeout_seconds, 10);
        assert_eq!(config.ai.api_key, None);
        let config = Config::from_sources(&path, |name| match name {
            "CULPRIT_BASE_URL" => Some("https://provider.example/v1/".into()),
            "CULPRIT_MAX_DIFF_BYTES" => Some("9999999".into()),
            _ => None,
        })
        .unwrap();
        assert_eq!(
            config.ai.endpoint().unwrap().as_str(),
            "https://provider.example/v1/chat/completions"
        );
        assert_eq!(config.ai.max_diff_bytes, 1_048_576);
    }
}
