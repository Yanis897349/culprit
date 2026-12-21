use std::{path::Path, process::Command};

use anyhow::{bail, Result};

use crate::{config::Config, git::GitRepo};

pub fn run(path: &Path) -> Result<()> {
    println!("Culprit doctor\n");
    check_git_binary()?;
    let repo = check_repo(path)?;
    check_ai_config(repo.root())?;
    Ok(())
}

fn check_git_binary() -> Result<()> {
    match Command::new("git").arg("--version").output() {
        Ok(output) if output.status.success() => {
            println!(
                "OK  git: {}",
                String::from_utf8_lossy(&output.stdout).trim()
            );
            Ok(())
        }
        Ok(output) => {
            let message = String::from_utf8_lossy(&output.stderr).trim().to_string();
            println!("ERR git: {message}");
            bail!("git check failed: {message}");
        }
        Err(error) => {
            println!("ERR git: {error}");
            Err(error.into())
        }
    }
}

fn check_repo(path: &Path) -> Result<GitRepo> {
    match GitRepo::open(path) {
        Ok(repo) => {
            println!("OK  repo: {}", repo.root().display());
            match repo.ensure_clean_worktree() {
                Ok(()) => println!("OK  worktree: clean"),
                Err(error) => println!("WARN worktree: {error}"),
            }
            Ok(repo)
        }
        Err(error) => {
            println!("ERR repo: {error}");
            Err(error)
        }
    }
}

fn check_ai_config(repo_root: &Path) -> Result<()> {
    let config = Config::load_for_repo(repo_root)?;
    println!(
        "OK  ai base url: {}",
        config.ai.provider_url()?.as_str().trim_end_matches('/')
    );
    println!("OK  ai model: {}", config.ai.model);
    if config.ai.available() {
        println!("OK  ai key: CULPRIT_API_KEY is set");
    } else {
        println!("WARN ai key: CULPRIT_API_KEY is not set, AI summaries are disabled");
    }
    Ok(())
}
