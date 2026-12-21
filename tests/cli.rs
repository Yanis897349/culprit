use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

use assert_cmd::prelude::*;
use predicates::prelude::*;
use tempfile::TempDir;

#[test]
fn run_finds_culprit_and_restores_head() {
    let repo = FixtureRepo::linear_history();
    let head = repo.git_stdout(&["rev-parse", "HEAD"]);
    let culprit = repo.git_stdout(&["rev-parse", "HEAD~1"]);
    repo.bisect("HEAD~3", "HEAD", "grep -qx ok status.txt")
        .assert()
        .success()
        .stdout(predicate::str::contains(format!("culprit: {culprit}")));
    repo.assert_restored(&head);
}

#[test]
fn detached_head_and_large_test_output_survive_a_run() {
    let repo = FixtureRepo::linear_history();
    run_git(repo.path(), &["checkout", "--detach"]);
    let head = repo.git_stdout(&["rev-parse", "HEAD"]);
    let culprit = repo.git_stdout(&["rev-parse", "HEAD~1"]);
    repo.bisect(
        "HEAD~3",
        "HEAD",
        "head -c 100000 /dev/zero >&2; test -z \"$CULPRIT_API_KEY\" && grep -qx ok status.txt",
    )
    .env("CULPRIT_API_KEY", "fixture")
    .assert()
    .success()
    .stdout(predicate::str::contains(format!("culprit: {culprit}")));
    assert_eq!(repo.git_stdout(&["rev-parse", "HEAD"]), head);
    assert_eq!(repo.git_stdout(&["branch", "--show-current"]), "");
}

#[test]
fn adjacent_endpoints_do_not_run_the_command_on_an_unrelated_checkout() {
    let repo = FixtureRepo::new();
    let good = repo.commit_file("status.txt", "ok\n", "good");
    let bad = repo.commit_file("status.txt", "broken\n", "bad");
    let head = repo.commit_file("note.txt", "later\n", "outside range");

    repo.bisect(&good, &bad, "touch unexpected")
        .assert()
        .success()
        .stdout(predicate::str::contains(format!("culprit: {bad}")));

    assert!(!repo.path().join("unexpected").exists());
    repo.assert_restored(&head);
}

#[test]
fn run_leaves_an_existing_bisect_intact() {
    let repo = FixtureRepo::linear_history();
    run_git(repo.path(), &["bisect", "start", "HEAD", "HEAD~3"]);
    let head = repo.git_stdout(&["rev-parse", "HEAD"]);
    let log = repo.git_stdout(&["bisect", "log"]);

    repo.bisect("HEAD~1", "HEAD", "true")
        .assert()
        .failure()
        .stderr(predicate::str::contains("bisect already in progress"));

    assert_eq!(repo.git_stdout(&["rev-parse", "HEAD"]), head);
    assert_eq!(repo.git_stdout(&["bisect", "log"]), log);
}

#[test]
fn an_unavailable_or_interrupted_command_never_identifies_a_culprit() {
    let repo = FixtureRepo::linear_history();
    let head = repo.git_stdout(&["rev-parse", "HEAD"]);
    for cmd in ["exit 126", "exit 127", "exit 130", "kill -TERM $$"] {
        repo.bisect("HEAD~3", "HEAD", cmd)
            .assert()
            .failure()
            .stdout(predicate::str::contains("Culprit found").not())
            .stderr(predicate::str::contains("test command aborted"));
        repo.assert_restored(&head);
    }
}

#[test]
fn inconclusive_skips_restore_the_original_branch() {
    let repo = FixtureRepo::linear_history();
    let head = repo.git_stdout(&["rev-parse", "HEAD"]);
    repo.bisect("HEAD~3", "HEAD", "exit 125")
        .assert()
        .failure()
        .stderr(predicate::str::contains("skip"));
    repo.assert_restored(&head);
}

#[test]
fn invalid_endpoints_leave_no_session() {
    let repo = FixtureRepo::linear_history();
    let head = repo.git_stdout(&["rev-parse", "HEAD"]);
    for good in ["no-such-commit", "HEAD", "HEAD:status.txt"] {
        repo.bisect(good, "HEAD", "exit 1").assert().failure();
        repo.assert_restored(&head);
    }
}

#[test]
fn yes_requires_ai_flag() {
    let repo = FixtureRepo::new();
    let good = repo.commit_file("status.txt", "ok\n", "good");
    repo.commit_file("status.txt", "broken\n", "bad");

    let mut command = Command::new(env!("CARGO_BIN_EXE_culprit"));
    command.args([
        "run",
        "--repo",
        repo.path().to_str().unwrap(),
        "--good",
        &good,
        "--bad",
        "HEAD",
        "--cmd",
        "grep -qx ok status.txt",
        "--yes",
    ]);

    command
        .assert()
        .failure()
        .stderr(predicate::str::contains("--ai"));
}

#[test]
fn ai_failure_after_bisect_restores_head() {
    let repo = FixtureRepo::linear_history();
    let head = repo.git_stdout(&["rev-parse", "HEAD"]);
    repo.bisect("HEAD~3", "HEAD", "grep -qx ok status.txt")
        .args(["--ai", "--yes"])
        .env_remove("CULPRIT_API_KEY")
        .assert()
        .failure()
        .stderr(predicate::str::contains("CULPRIT_API_KEY is not set"));
    repo.assert_restored(&head);
}

#[test]
fn run_rejects_dirty_worktree_by_default() {
    let repo = FixtureRepo::new();
    let good = repo.commit_file("status.txt", "ok\n", "good");
    repo.commit_file("status.txt", "broken\n", "bad");
    fs::write(repo.path().join("scratch.txt"), "untracked\n").unwrap();

    let mut command = Command::new(env!("CARGO_BIN_EXE_culprit"));
    command.args([
        "run",
        "--repo",
        repo.path().to_str().unwrap(),
        "--good",
        &good,
        "--bad",
        "HEAD",
        "--cmd",
        "grep -qx ok status.txt",
    ]);

    command
        .assert()
        .failure()
        .stderr(predicate::str::contains("worktree is not clean"));
}

#[test]
fn doctor_reports_repo_and_ai_status() {
    let repo = FixtureRepo::new();
    repo.commit_file("status.txt", "ok\n", "good");

    let mut command = Command::new(env!("CARGO_BIN_EXE_culprit"));
    command
        .args(["doctor", "--repo", repo.path().to_str().unwrap()])
        .env_remove("CULPRIT_API_KEY");

    command
        .assert()
        .success()
        .stdout(predicate::str::contains("Culprit doctor"))
        .stdout(predicate::str::contains("OK  repo"))
        .stdout(predicate::str::contains("WARN ai key"));
}

#[test]
fn doctor_uses_repo_local_config() {
    let repo = FixtureRepo::new();
    repo.commit_file("status.txt", "ok\n", "good");
    fs::write(
        repo.path().join(".culprit.toml"),
        r#"
[ai]
base_url = "http://localhost:11434/v1"
model = "repo-local-model"
"#,
    )
    .unwrap();

    let mut command = Command::new(env!("CARGO_BIN_EXE_culprit"));
    command
        .args(["doctor", "--repo", repo.path().to_str().unwrap()])
        .env_remove("CULPRIT_API_KEY")
        .env_remove("CULPRIT_BASE_URL")
        .env_remove("CULPRIT_MODEL");

    command
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "OK  ai base url: http://localhost:11434/v1",
        ))
        .stdout(predicate::str::contains("OK  ai model: repo-local-model"));
}

#[test]
fn doctor_fails_outside_git_repo() {
    let dir = TempDir::new().unwrap();

    let mut command = Command::new(env!("CARGO_BIN_EXE_culprit"));
    command.args(["doctor", "--repo", dir.path().to_str().unwrap()]);

    command
        .assert()
        .failure()
        .stdout(predicate::str::contains("ERR repo"));
}

#[test]
fn explain_prints_local_context_without_ai_prompt() {
    let repo = FixtureRepo::new();
    let commit = repo.commit_file("status.txt", "ok\n", "good");

    let mut command = Command::new(env!("CARGO_BIN_EXE_culprit"));
    command.args(["explain", &commit, "--repo", repo.path().to_str().unwrap()]);

    command
        .assert()
        .success()
        .stdout(predicate::str::contains("Local suspect context"))
        .stdout(predicate::str::contains(commit));
}

#[test]
fn unattended_explanation_requires_explicit_custom_provider() {
    let repo = FixtureRepo::new();
    repo.commit_file("status.txt", "ok\n", "good");
    fs::write(
        repo.path().join(".culprit.toml"),
        "[ai]\nbase_url = \"http://127.0.0.1:1/v1\"\n",
    )
    .unwrap();
    Command::new(env!("CARGO_BIN_EXE_culprit"))
        .args(["explain", "HEAD", "--ai", "--yes", "--repo"])
        .arg(repo.path())
        .env_remove("CULPRIT_BASE_URL")
        .env("CULPRIT_API_KEY", "fixture")
        .assert()
        .failure()
        .stderr(predicate::str::contains("set CULPRIT_BASE_URL"));
}

#[test]
fn local_explanation_does_not_require_valid_ai_config_or_dump_file_content() {
    let repo = FixtureRepo::new();
    let head = repo.commit_file("status.txt", "private content\n", "good");
    fs::write(repo.path().join(".culprit.toml"), "invalid toml").unwrap();
    Command::new(env!("CARGO_BIN_EXE_culprit"))
        .args(["explain", "HEAD", "--repo"])
        .arg(repo.path())
        .assert()
        .success()
        .stdout(predicate::str::contains(head))
        .stdout(predicate::str::contains("private content").not());
}

struct FixtureRepo {
    dir: TempDir,
}

impl FixtureRepo {
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        run_git(dir.path(), &["init", "-b", "fixture"]);
        run_git(dir.path(), &["config", "user.name", "Culprit Test"]);
        run_git(dir.path(), &["config", "user.email", "culprit@example.com"]);
        run_git(dir.path(), &["config", "commit.gpgsign", "false"]);
        Self { dir }
    }

    fn linear_history() -> Self {
        let repo = Self::new();
        repo.commit_file("status.txt", "ok\n", "good");
        repo.commit_file("note.txt", "ok\n", "unrelated");
        repo.commit_file("status.txt", "broken\n", "introduce bug");
        repo.commit_file("note.txt", "later\n", "tip");
        repo
    }

    fn bisect(&self, good: &str, bad: &str, cmd: &str) -> assert_cmd::Command {
        let mut command = assert_cmd::Command::new(env!("CARGO_BIN_EXE_culprit"));
        command
            .timeout(std::time::Duration::from_secs(15))
            .arg("run")
            .arg("--repo")
            .arg(self.path())
            .args(["--good", good, "--bad", bad, "--cmd", cmd]);
        command
    }

    fn assert_restored(&self, head: &str) {
        assert_eq!(self.git_stdout(&["rev-parse", "HEAD"]), head);
        assert_eq!(self.git_stdout(&["branch", "--show-current"]), "fixture");
        assert!(!self.path().join(".git/BISECT_START").exists());
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn commit_file(&self, file: &str, contents: &str, message: &str) -> String {
        fs::write(self.path().join(file), contents).unwrap();
        run_git(self.path(), &["add", file]);
        run_git(self.path(), &["commit", "-m", message]);
        self.git_stdout(&["rev-parse", "HEAD"])
    }

    fn git_stdout(&self, args: &[&str]) -> String {
        String::from_utf8(run_git(self.path(), args).stdout)
            .unwrap()
            .trim()
            .to_string()
    }
}

fn run_git(path: &Path, args: &[&str]) -> Output {
    let output = Command::new("git")
        .arg("-C")
        .arg(path)
        .args(args)
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "git {} failed:\nstdout: {}\nstderr: {}",
        args.join(" "),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    output
}
