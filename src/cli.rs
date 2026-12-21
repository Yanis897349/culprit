use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use clap::{Args, Parser, Subcommand};
use dialoguer::{theme::ColorfulTheme, Confirm, Input};

use crate::{
    ai::{AiClient, AiInput},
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

    let send_ai = should_send_ai(args.ai, args.yes, interactive)?;
    if send_ai {
        explain_report(
            &repo_path,
            &report.culprit,
            report.failing_output_tail(),
            true,
        )
        .await?;
    }

    Ok(())
}

async fn explain(args: ExplainArgs) -> Result<()> {
    let send_ai = should_send_ai(args.ai, args.yes, false)?;
    explain_report(&args.repo, &args.commit, None, send_ai).await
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

fn should_send_ai(ai_requested: bool, skip_prompt: bool, guided_flow: bool) -> Result<bool> {
    if ai_requested {
        return if skip_prompt {
            Ok(true)
        } else {
            should_prompt_for_ai()
        };
    }

    if guided_flow {
        return should_prompt_for_ai();
    }

    Ok(false)
}

fn should_prompt_for_ai() -> Result<bool> {
    Ok(Confirm::with_theme(&ColorfulTheme::default())
        .with_prompt("Send bounded commit context to your configured AI provider?")
        .default(false)
        .interact()?)
}

async fn explain_report(
    repo_path: &PathBuf,
    commit: &str,
    failing_output: Option<String>,
    send_ai: bool,
) -> Result<()> {
    let repo = GitRepo::open(repo_path)?;
    let local = repo.commit_context(commit, failing_output)?;
    output::print_commit_context(&local);

    if !send_ai {
        return Ok(());
    }

    let config = Config::load_for_repo(repo.root())?;
    if !config.ai.available() {
        bail!("CULPRIT_API_KEY is not set, local explanation was printed without AI");
    }

    let client = AiClient::new(config.ai)?;
    let summary = client.summarize(AiInput::from(local)).await?;
    output::print_ai_summary(&summary);
    Ok(())
}
