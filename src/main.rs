use anyhow::Result;
use clap::Parser;

mod ai;
mod bisect;
mod capture;
mod cli;
mod config;
mod doctor;
mod git;
mod output;

#[tokio::main]
async fn main() -> Result<()> {
    let cli = cli::Cli::parse();
    cli::run(cli).await
}
