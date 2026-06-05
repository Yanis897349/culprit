use std::{path::Path, process::Command};

use anyhow::Result;

use crate::{config::Config, git::GitRepo};

pub fn run(path: &Path) -> Result<()> {
    println!("Culprit doctor\n");
    check_git_binary();
    check_repo(path);
    check_ai_config()?;
    Ok(())
}

fn check_git_binary() {
    match Command::new("git").arg("--version").output() {
        Ok(output) if output.status.success() => {
            println!(
                "OK  git: {}",
                String::from_utf8_lossy(&output.stdout).trim()
            );
        }
        Ok(output) => {
            println!(
                "ERR git: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        Err(error) => {
            println!("ERR git: {error}");
        }
    }
}

fn check_repo(path: &Path) {
    match GitRepo::open(path) {
        Ok(repo) => {
            println!("OK  repo: {}", repo.root().display());
            match repo.ensure_clean_worktree() {
                Ok(()) => println!("OK  worktree: clean"),
                Err(error) => println!("WARN worktree: {error}"),
            }
        }
        Err(error) => println!("ERR repo: {error}"),
    }
}

fn check_ai_config() -> Result<()> {
    let config = Config::load()?;
    println!("OK  ai base url: {}", config.ai.base_url);
    println!("OK  ai model: {}", config.ai.model);
    if config.ai.available() {
        println!("OK  ai key: CULPRIT_API_KEY is set");
    } else {
        println!("WARN ai key: CULPRIT_API_KEY is not set; AI summaries are disabled");
    }
    Ok(())
}
