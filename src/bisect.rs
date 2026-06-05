use std::{
    process::Command,
    time::{Duration, Instant},
};

use anyhow::{bail, Context, Result};

use crate::git::{CommandResult, GitRepo};

#[derive(Debug, Clone)]
pub struct BisectOptions {
    pub good: String,
    pub bad: String,
    pub command: String,
}

#[derive(Debug, Clone)]
pub struct BisectReport {
    pub good: String,
    pub bad: String,
    pub command: String,
    pub culprit: String,
    pub steps: Vec<BisectStep>,
    pub elapsed: Duration,
}

#[derive(Debug, Clone)]
pub struct BisectStep {
    pub commit: String,
    pub outcome: TestOutcome,
    pub output_tail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TestOutcome {
    Good,
    Bad,
    Skip,
}

pub struct BisectRunner {
    repo: GitRepo,
}

struct BisectSession<'a> {
    repo: &'a GitRepo,
    active: bool,
}

impl BisectRunner {
    pub fn new(repo: GitRepo) -> Self {
        Self { repo }
    }

    pub fn run(&self, options: BisectOptions) -> Result<BisectReport> {
        let started = Instant::now();
        let mut session = BisectSession::start(&self.repo, &options)?;
        let mut steps = Vec::new();

        let culprit = loop {
            let commit = self.repo.current_commit()?;
            let command_result = run_test_command(&self.repo, &options.command)
                .with_context(|| format!("failed to run test command at {commit}"))?;
            let outcome = TestOutcome::from_code(command_result.code);
            let output_tail = tail_lines(&command_result.combined(), 40);

            let mark = match outcome {
                TestOutcome::Good => "good",
                TestOutcome::Bad => "bad",
                TestOutcome::Skip => "skip",
            };
            let bisect_result = self.repo.git(&["bisect", mark])?;

            steps.push(BisectStep {
                commit,
                outcome,
                output_tail,
            });

            if let Some(found) = parse_first_bad_commit(&bisect_result.combined()) {
                break found;
            }

            if !bisect_result.success() {
                bail!(
                    "git bisect {mark} failed: {}",
                    bisect_result.combined_trimmed()
                );
            }
        };

        session.reset()?;

        Ok(BisectReport {
            good: options.good,
            bad: options.bad,
            command: options.command,
            culprit,
            steps,
            elapsed: started.elapsed(),
        })
    }
}

impl BisectReport {
    pub fn failing_output_tail(&self) -> Option<String> {
        self.steps
            .iter()
            .rev()
            .find(|step| step.outcome == TestOutcome::Bad)
            .map(|step| step.output_tail.clone())
    }
}

impl TestOutcome {
    pub fn from_code(code: Option<i32>) -> Self {
        match code {
            Some(0) => Self::Good,
            Some(125) => Self::Skip,
            _ => Self::Bad,
        }
    }
}

impl std::fmt::Display for TestOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Good => write!(f, "good"),
            Self::Bad => write!(f, "bad"),
            Self::Skip => write!(f, "skip"),
        }
    }
}

impl<'a> BisectSession<'a> {
    fn start(repo: &'a GitRepo, options: &BisectOptions) -> Result<Self> {
        repo.git_success(&["bisect", "start"])?;
        let session = Self { repo, active: true };

        if let Err(error) = session.repo.git_success(&["bisect", "bad", &options.bad]) {
            let _ = session.repo.git(&["bisect", "reset"]);
            return Err(error);
        }
        if let Err(error) = session.repo.git_success(&["bisect", "good", &options.good]) {
            let _ = session.repo.git(&["bisect", "reset"]);
            return Err(error);
        }

        Ok(session)
    }

    fn reset(&mut self) -> Result<()> {
        if self.active {
            self.repo.git_success(&["bisect", "reset"])?;
            self.active = false;
        }
        Ok(())
    }
}

impl Drop for BisectSession<'_> {
    fn drop(&mut self) {
        if self.active {
            let _ = self.repo.git(&["bisect", "reset"]);
        }
    }
}

fn run_test_command(repo: &GitRepo, command: &str) -> Result<CommandResult> {
    let output = Command::new("sh")
        .arg("-c")
        .arg(command)
        .current_dir(repo.root())
        .output()
        .context("failed to spawn shell for test command")?;
    Ok(CommandResult::from(output))
}

fn parse_first_bad_commit(output: &str) -> Option<String> {
    output
        .lines()
        .find_map(|line| line.strip_suffix(" is the first bad commit"))
        .map(str::to_string)
}

pub fn tail_lines(text: &str, max_lines: usize) -> String {
    let lines = text.lines().collect::<Vec<_>>();
    let start = lines.len().saturating_sub(max_lines);
    lines[start..].join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_test_exit_codes() {
        assert_eq!(TestOutcome::from_code(Some(0)), TestOutcome::Good);
        assert_eq!(TestOutcome::from_code(Some(1)), TestOutcome::Bad);
        assert_eq!(TestOutcome::from_code(Some(125)), TestOutcome::Skip);
        assert_eq!(TestOutcome::from_code(None), TestOutcome::Bad);
    }

    #[test]
    fn parses_git_bisect_success_message() {
        let output = "abc123 is the first bad commit\ncommit abc123\n";
        assert_eq!(parse_first_bad_commit(output), Some("abc123".to_string()));
    }

    #[test]
    fn trims_output_tail() {
        let text = "1\n2\n3\n4";
        assert_eq!(tail_lines(text, 2), "3\n4");
    }
}
