use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use clap::{Args, Parser, Subcommand};
use dialoguer::{theme::ColorfulTheme, Confirm, Input};

use crate::{
    ai::{AiClient, CommitContext},
    bisect::{BisectOptions, BisectRunner},
    config::Config,
    doctor,
    git::GitRepo,
    output,
};

#[derive(Debug, Parser)]
#[command(name = "culprit")]
#[command(about = "AI-powered Git bisect assistant", version)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Find the commit that introduced a failing behavior.
    Run(RunArgs),
    /// Explain a known suspect commit.
    Explain(ExplainArgs),
    /// Check local Git and AI configuration.
    Doctor(DoctorArgs),
}

#[derive(Debug, Args)]
pub struct RunArgs {
    /// Known good commit or ref.
    #[arg(long)]
    pub good: Option<String>,
    /// Known bad commit or ref.
    #[arg(long)]
    pub bad: Option<String>,
    /// Shell test. Exit 0 for good, 1–124 for bad, 125 to skip, 126+ to abort.
    #[arg(long = "cmd")]
    pub command: Option<String>,
    /// Allow running with uncommitted or untracked changes.
    #[arg(long)]
    pub allow_dirty: bool,
    /// Generate an AI explanation after finding the culprit.
    #[arg(long)]
    pub ai: bool,
    /// Do not prompt before sending bounded diff/test context to AI.
    #[arg(long, requires = "ai")]
    pub yes: bool,
    /// Repository path. Defaults to the current directory.
    #[arg(long, default_value = ".")]
    pub repo: PathBuf,
}

#[derive(Debug, Args)]
pub struct ExplainArgs {
    /// Commit SHA or ref to explain.
    pub commit: String,
    /// Generate an AI explanation.
    #[arg(long)]
    pub ai: bool,
    /// Do not prompt before sending bounded diff context to AI.
    #[arg(long, requires = "ai")]
    pub yes: bool,
    /// Repository path. Defaults to the current directory.
    #[arg(long, default_value = ".")]
    pub repo: PathBuf,
}

#[derive(Debug, Args)]
pub struct DoctorArgs {
    /// Repository path. Defaults to the current directory.
    #[arg(long, default_value = ".")]
    pub repo: PathBuf,
}

pub async fn run(cli: Cli) -> Result<()> {
    match cli.command {
        Command::Run(args) => run_bisect(args).await,
        Command::Explain(args) => explain(args).await,
        Command::Doctor(args) => doctor::run(&args.repo),
    }
}

async fn run_bisect(mut args: RunArgs) -> Result<()> {
    let interactive = args.good.is_none() || args.bad.is_none() || args.command.is_none();
    if interactive {
        fill_run_args(&mut args)?;
    }

    let good = args.good.context("--good is required")?;
    let bad = args.bad.context("--bad is required")?;
    let command = args.command.context("--cmd is required")?;
    let repo_path = args.repo.clone();
    let repo = GitRepo::open(&repo_path)?;

    if !args.allow_dirty {
        repo.ensure_clean_worktree()?;
    }

    let runner = BisectRunner::new(repo);
    let report = runner.run(BisectOptions { good, bad, command })?;
    output::print_bisect_report(&report);

    if args.ai || interactive {
        explain_report(
            GitRepo::open(repo_path)?,
            &report.culprit,
            report.failing_output_tail(),
            true,
            args.yes,
        )
        .await?;
    }
    Ok(())
}

async fn explain(args: ExplainArgs) -> Result<()> {
    explain_report(
        GitRepo::open(args.repo)?,
        &args.commit,
        None,
        args.ai,
        args.yes,
    )
    .await
}

fn fill_run_args(args: &mut RunArgs) -> Result<()> {
    let theme = ColorfulTheme::default();
    if args.good.is_none() {
        args.good = Some(
            Input::with_theme(&theme)
                .with_prompt("Known good ref")
                .interact_text()?,
        );
    }
    if args.bad.is_none() {
        args.bad = Some(
            Input::with_theme(&theme)
                .with_prompt("Known bad ref")
                .default("HEAD".to_string())
                .interact_text()?,
        );
    }
    if args.command.is_none() {
        args.command = Some(
            Input::with_theme(&theme)
                .with_prompt("Test command")
                .interact_text()?,
        );
    }
    Ok(())
}

async fn explain_report(
    repo: GitRepo,
    revision: &str,
    failing_output: Option<String>,
    request_ai: bool,
    skip_prompt: bool,
) -> Result<()> {
    let commit = repo.resolve_commit(revision)?;
    let stat = repo.show_stat(&commit)?;
    output::print_commit_context(&commit, &stat);
    if !request_ai {
        return Ok(());
    }

    let config = Config::load_for_repo(repo.root())?.ai;
    let endpoint = config.endpoint()?;
    if skip_prompt {
        config.check_unattended_endpoint()?;
    } else if !Confirm::with_theme(&ColorfulTheme::default())
        .with_prompt(format!("Send metadata, diff stat, up to {} diff bytes and any failing output tail to {endpoint}?", config.max_diff_bytes))
        .default(false)
        .interact()?
    {
        return Ok(());
    }
    if !config.available() {
        bail!("CULPRIT_API_KEY is not set, local explanation was printed without AI");
    }

    let input = CommitContext {
        metadata: repo.show_metadata(&commit)?,
        diff: repo.show_diff(&commit, config.max_diff_bytes)?,
        commit,
        stat,
        failing_output,
    };
    let summary = AiClient::new(config)?.summarize(&input).await?;
    output::print_ai_summary(&summary);
    Ok(())
}
