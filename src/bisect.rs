use std::{
    io::{self, Read},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

use anyhow::{bail, ensure, Context, Result};

use crate::git::GitRepo;

const OUTPUT_BYTES: usize = 8_000;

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

impl BisectRunner {
    pub fn new(repo: GitRepo) -> Self {
        Self { repo }
    }

    pub fn run(&self, options: BisectOptions) -> Result<BisectReport> {
        self.repo.ensure_no_bisect()?;
        ensure!(!options.command.trim().is_empty(), "empty test command");
        let good = self.repo.resolve_commit(&options.good)?;
        let bad = self.repo.resolve_commit(&options.bad)?;
        ensure!(good != bad, "good and bad resolve to the same commit");
        let interrupted = install_interrupt_handler()?;
        let started = Instant::now();

        self.repo.git_success(&["bisect", "start"])?;
        // Every ordinary exit after start goes through this reset, including
        // invalid ranges, inconclusive skips and an interrupted test command.
        let result = self.search(&good, &bad, &options.command, &interrupted);
        if let Err(reset) = self.repo.git_success(&["bisect", "reset"]) {
            let cause = result.err().map(|e| format!("{e:#}\n")).unwrap_or_default();
            bail!("{cause}Could not restore the checkout. Check git status and run git bisect reset: {reset:#}");
        }
        let (culprit, steps) = result?;
        Ok(BisectReport {
            good: options.good,
            bad: options.bad,
            command: options.command,
            culprit,
            steps,
            elapsed: started.elapsed(),
        })
    }

    fn search(
        &self,
        good: &str,
        bad: &str,
        command: &str,
        interrupted: &AtomicBool,
    ) -> Result<(String, Vec<BisectStep>)> {
        let mut steps = Vec::new();
        self.repo.git_success(&["bisect", "bad", bad])?;
        let mut result = self.repo.git_success(&["bisect", "good", good])?;
        loop {
            ensure!(!interrupted.load(Ordering::Relaxed), "bisect interrupted");
            // Git may already know the answer when the endpoints are adjacent.
            if let Some(found) = parse_first_bad_commit(&result.stdout) {
                return Ok((found, steps));
            }
            let commit = self.repo.resolve_commit("HEAD")?;
            let (outcome, output_tail) = run_test_command(&self.repo, command)
                .with_context(|| format!("test command aborted at {commit}"))?;
            ensure!(!interrupted.load(Ordering::Relaxed), "bisect interrupted");
            result = self.repo.git_success(&["bisect", &outcome.to_string()])?;
            steps.push(BisectStep {
                commit,
                outcome,
                output_tail,
            });
        }
    }
}

// A terminal interrupt reaches both the CLI and its foreground test. Defer
// exiting until the command returns and the original checkout is restored.
fn install_interrupt_handler() -> Result<Arc<AtomicBool>> {
    let flag = Arc::new(AtomicBool::new(false));
    let active = Arc::downgrade(&flag);
    ctrlc::set_handler(move || {
        if let Some(flag) = active.upgrade() {
            if !flag.swap(true, Ordering::Relaxed) {
                return;
            }
        }
        std::process::exit(130);
    })?;
    Ok(flag)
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
    fn from_code(code: Option<i32>) -> Result<Self> {
        match code {
            Some(0) => Ok(Self::Good),
            Some(125) => Ok(Self::Skip),
            Some(1..=124) => Ok(Self::Bad),
            Some(status @ (126 | 127)) => {
                bail!("command unavailable (exit {status}), check --cmd and PATH")
            }
            Some(status) => bail!("exit status {status}"),
            None => bail!("terminated by a signal"),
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

fn run_test_command(repo: &GitRepo, command: &str) -> Result<(TestOutcome, String)> {
    let (reader, writer) = io::pipe()?;
    let mut child = Command::new("sh")
        .args(["-c", command])
        .current_dir(repo.root())
        .env_remove("CULPRIT_API_KEY")
        .stdin(Stdio::null())
        .stdout(writer.try_clone()?)
        .stderr(writer)
        .spawn()
        .context("failed to spawn shell for test command")?;
    let tail = read_tail(reader);
    let status = child.wait()?;
    Ok((TestOutcome::from_code(status.code())?, tail?))
}

fn read_tail(mut stream: impl Read) -> io::Result<String> {
    let mut bytes = Vec::with_capacity(2 * OUTPUT_BYTES);
    let mut block = [0; OUTPUT_BYTES];
    loop {
        let n = stream.read(&mut block)?;
        if n == 0 {
            break;
        }
        bytes.extend_from_slice(&block[..n]);
        bytes.drain(..bytes.len().saturating_sub(OUTPUT_BYTES));
    }
    let text = String::from_utf8_lossy(&bytes);
    let mut lines: Vec<_> = text.lines().rev().take(40).collect();
    lines.reverse();
    Ok(lines.join("\n"))
}

fn parse_first_bad_commit(output: &str) -> Option<String> {
    let oid = output
        .lines()
        .next()?
        .strip_suffix(" is the first bad commit")?;
    (matches!(oid.len(), 40 | 64) && oid.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| oid.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_test_exit_codes() {
        for (code, outcome) in [
            (0, TestOutcome::Good),
            (1, TestOutcome::Bad),
            (124, TestOutcome::Bad),
            (125, TestOutcome::Skip),
        ] {
            assert_eq!(TestOutcome::from_code(Some(code)).unwrap(), outcome);
        }
        for code in [Some(126), Some(127), Some(130), Some(255), None] {
            assert!(TestOutcome::from_code(code).is_err());
        }
    }

    #[test]
    fn only_accepts_git_completion_lines() {
        for size in [40, 64] {
            let id = "a".repeat(size);
            let line = format!("{id} is the first bad commit\n");
            assert_eq!(parse_first_bad_commit(&line), Some(id));
            assert_eq!(parse_first_bad_commit(&format!("Bisecting:\n{line}")), None);
        }
        assert_eq!(
            parse_first_bad_commit("unrelated is the first bad commit"),
            None
        );
    }

    #[test]
    fn keeps_the_end_of_long_lines_and_multiline_output() {
        let long = format!("{}failure", "x".repeat(OUTPUT_BYTES * 8));
        let tail = read_tail(long.as_bytes()).unwrap();
        assert_eq!(tail.len(), OUTPUT_BYTES);
        assert!(tail.ends_with("failure"));
        let lines = format!("first\n{}last\n", "a\n".repeat(39));
        assert_eq!(read_tail(lines.as_bytes()).unwrap(), lines[6..].trim_end());
    }
}
