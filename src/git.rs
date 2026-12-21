use std::{
    io::{self, Read},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

use anyhow::{bail, Context, Result};

use crate::capture::truncate_bytes;

#[derive(Debug, Clone)]
pub struct GitRepo {
    root: PathBuf,
}

#[derive(Debug, Clone)]
pub struct CommandResult {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl GitRepo {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let output = Command::new("git")
            .env_remove("CULPRIT_API_KEY")
            .arg("-C")
            .arg(path.as_ref())
            .args(["rev-parse", "--show-toplevel"])
            .output()
            .context("failed to run git")?;

        if !output.status.success() {
            bail!("{} is not inside a Git repository", path.as_ref().display());
        }

        Ok(Self {
            root: PathBuf::from(String::from_utf8(output.stdout)?.trim_end_matches(['\r', '\n'])),
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn git(&self, args: &[&str]) -> Result<CommandResult> {
        let output = Command::new("git")
            .env_remove("CULPRIT_API_KEY")
            .arg("-C")
            .arg(&self.root)
            .args(args)
            .env("LC_ALL", "C")
            .env("LANGUAGE", "C")
            .output()
            .with_context(|| format!("failed to run git {}", args.join(" ")))?;

        Ok(CommandResult::from(output))
    }

    pub fn git_success(&self, args: &[&str]) -> Result<CommandResult> {
        let result = self.git(args)?;
        if !result.success() {
            bail!(
                "git {} failed: {}",
                args.join(" "),
                result.combined_trimmed()
            );
        }
        Ok(result)
    }

    pub fn ensure_clean_worktree(&self) -> Result<()> {
        let status = self.git_success(&["status", "--porcelain"])?;
        if !status.stdout.trim().is_empty() {
            bail!("worktree is not clean, commit, stash, or pass --allow-dirty");
        }
        Ok(())
    }

    pub fn ensure_no_bisect(&self) -> Result<()> {
        // Linked worktrees keep per-checkout state outside the working directory.
        let path = self.git_success(&["rev-parse", "--git-path", "BISECT_START"])?;
        if self.root.join(path.stdout.trim_end()).try_exists()? {
            bail!("git bisect already in progress, finish or reset it first");
        }
        Ok(())
    }

    pub fn resolve_commit(&self, revision: &str) -> Result<String> {
        let result = self.git_success(&[
            "rev-parse",
            "--verify",
            "--end-of-options",
            &format!("{revision}^{{commit}}"),
        ])?;
        Ok(result.stdout.trim().to_owned())
    }

    pub fn show_stat(&self, commit: &str) -> Result<String> {
        self.show_limited(commit, &["--stat", "--oneline", "--summary"], 8_000)
    }

    pub fn show_metadata(&self, commit: &str) -> Result<String> {
        self.show_limited(commit, &["--no-patch", "--format=fuller"], 4_000)
    }

    pub fn show_diff(&self, commit: &str, limit: usize) -> Result<String> {
        self.show_limited(commit, &["--format="], limit)
    }

    fn show_limited(&self, commit: &str, flags: &[&str], limit: usize) -> Result<String> {
        let mut child = Command::new("git")
            .env_remove("CULPRIT_API_KEY")
            .arg("-C")
            .arg(&self.root)
            .args([
                "show",
                "--no-color",
                "--no-ext-diff",
                "--no-textconv",
                "--no-renames",
            ])
            .args(flags)
            .args([commit, "--"])
            .stdout(Stdio::piped())
            .spawn()?;
        let mut stdout = child.stdout.take().context("missing git output")?;
        let mut bytes = Vec::new();
        // Drain the remainder without retaining an entire generated file in memory.
        let read = stdout
            .by_ref()
            .take(limit.saturating_add(1) as u64)
            .read_to_end(&mut bytes)
            .and_then(|_| io::copy(&mut stdout, &mut io::sink()));
        drop(stdout);
        let status = child.wait()?;
        read?;
        if !status.success() {
            bail!("git show {commit} failed ({status})");
        }
        Ok(truncate_bytes(&String::from_utf8_lossy(&bytes), limit))
    }
}

impl CommandResult {
    pub fn success(&self) -> bool {
        self.code == Some(0)
    }

    pub fn combined(&self) -> String {
        match (self.stdout.is_empty(), self.stderr.is_empty()) {
            (false, false) => format!("{}\n{}", self.stdout, self.stderr),
            (false, true) => self.stdout.clone(),
            (true, false) => self.stderr.clone(),
            (true, true) => String::new(),
        }
    }

    pub fn combined_trimmed(&self) -> String {
        self.combined().trim().to_string()
    }
}

impl From<Output> for CommandResult {
    fn from(output: Output) -> Self {
        Self {
            code: output.status.code(),
            stdout: String::from_utf8_lossy(&output.stdout).to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).to_string(),
        }
    }
}
