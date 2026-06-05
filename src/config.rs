use std::{env, fs, path::Path};

use anyhow::{Context, Result};
use serde::Deserialize;

const DEFAULT_BASE_URL: &str = "https://api.openai.com/v1";
const DEFAULT_MODEL: &str = "gpt-4.1-mini";
const DEFAULT_MAX_DIFF_BYTES: usize = 24_000;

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
}

impl Config {
    pub fn load() -> Result<Self> {
        Self::from_sources(Path::new(".culprit.toml"))
    }

    pub fn from_sources(path: &Path) -> Result<Self> {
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
                api_key: env::var("CULPRIT_API_KEY")
                    .ok()
                    .filter(|value| !value.is_empty()),
                base_url: env::var("CULPRIT_BASE_URL")
                    .ok()
                    .filter(|value| !value.is_empty())
                    .or(file_ai.base_url)
                    .unwrap_or_else(|| DEFAULT_BASE_URL.to_string()),
                model: env::var("CULPRIT_MODEL")
                    .ok()
                    .filter(|value| !value.is_empty())
                    .or(file_ai.model)
                    .unwrap_or_else(|| DEFAULT_MODEL.to_string()),
                max_diff_bytes: env::var("CULPRIT_MAX_DIFF_BYTES")
                    .ok()
                    .and_then(|value| value.parse().ok())
                    .or(file_ai.max_diff_bytes)
                    .unwrap_or(DEFAULT_MAX_DIFF_BYTES),
            },
        })
    }
}

impl AiConfig {
    pub fn available(&self) -> bool {
        self.api_key.is_some()
    }

    pub fn chat_completions_url(&self) -> String {
        format!("{}/chat/completions", self.base_url.trim_end_matches('/'))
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
        let config = Config::from_sources(&dir.path().join(".culprit.toml")).unwrap();

        assert_eq!(config.ai.base_url, DEFAULT_BASE_URL);
        assert_eq!(config.ai.model, DEFAULT_MODEL);
        assert_eq!(config.ai.max_diff_bytes, DEFAULT_MAX_DIFF_BYTES);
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
"#,
        )
        .unwrap();

        let config = Config::from_sources(&path).unwrap();

        assert_eq!(config.ai.base_url, "http://localhost:11434/v1");
        assert_eq!(config.ai.model, "local-model");
        assert_eq!(config.ai.max_diff_bytes, 1000);
        assert_eq!(config.ai.api_key, None);
    }
}
