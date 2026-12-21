use std::{
    path::{Path, PathBuf},
    process::{Command, Output},
};

use anyhow::{bail, Context, Result};

use crate::ai::CommitContext;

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

    pub fn commit_context(
        &self,
        commit: &str,
        failing_output: Option<String>,
    ) -> Result<CommitContext> {
        let metadata = self
            .git_success(&["show", "--no-patch", "--format=fuller", commit])?
            .stdout;
        let stat = self
            .git_success(&[
                "show",
                "--stat",
                "--oneline",
                "--summary",
                "--no-renames",
                commit,
            ])?
            .stdout;
        let diff = self
            .git_success(&["show", "--format=", "--no-ext-diff", "--no-renames", commit])?
            .stdout;

        Ok(CommitContext {
            commit: commit.to_string(),
            metadata,
            stat,
            diff,
            failing_output,
        })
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
