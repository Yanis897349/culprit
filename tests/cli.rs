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
    let repo = FixtureRepo::new();
    let good = repo.commit_file("status.txt", "ok\n", "good");
    repo.commit_file("note.txt", "still ok\n", "unrelated");
    let culprit = repo.commit_file("status.txt", "broken\n", "introduce bug");
    repo.commit_file("note.txt", "still broken\n", "later commit");
    let original_head = repo.git_stdout(&["rev-parse", "HEAD"]);

    let mut command = Command::cargo_bin("culprit").unwrap();
    command.args([
        "run",
        "--repo",
        repo.path().to_str().unwrap(),
        "--good",
        &good,
        "--bad",
        "HEAD",
        "--cmd",
        "grep -q ok status.txt",
    ]);

    command
        .assert()
        .success()
        .stdout(predicate::str::contains("Culprit found"))
        .stdout(predicate::str::contains(culprit));

    assert_eq!(repo.git_stdout(&["rev-parse", "HEAD"]), original_head);
}

#[test]
fn yes_requires_ai_flag() {
    let repo = FixtureRepo::new();
    let good = repo.commit_file("status.txt", "ok\n", "good");
    repo.commit_file("status.txt", "broken\n", "bad");

    let mut command = Command::cargo_bin("culprit").unwrap();
    command.args([
        "run",
        "--repo",
        repo.path().to_str().unwrap(),
        "--good",
        &good,
        "--bad",
        "HEAD",
        "--cmd",
        "grep -q ok status.txt",
        "--yes",
    ]);

    command
        .assert()
        .failure()
        .stderr(predicate::str::contains("--ai"));
}

#[test]
fn ai_failure_after_bisect_restores_head() {
    let repo = FixtureRepo::new();
    let good = repo.commit_file("status.txt", "ok\n", "good");
    repo.commit_file("note.txt", "still ok\n", "unrelated");
    repo.commit_file("status.txt", "broken\n", "introduce bug");
    repo.commit_file("note.txt", "still broken\n", "later commit");
    let original_head = repo.git_stdout(&["rev-parse", "HEAD"]);

    let mut command = Command::cargo_bin("culprit").unwrap();
    command
        .args([
            "run",
            "--repo",
            repo.path().to_str().unwrap(),
            "--good",
            &good,
            "--bad",
            "HEAD",
            "--cmd",
            "grep -q ok status.txt",
            "--ai",
            "--yes",
        ])
        .env_remove("CULPRIT_API_KEY");

    command
        .assert()
        .failure()
        .stderr(predicate::str::contains("CULPRIT_API_KEY is not set"));

    assert_eq!(repo.git_stdout(&["rev-parse", "HEAD"]), original_head);
}

#[test]
fn run_rejects_dirty_worktree_by_default() {
    let repo = FixtureRepo::new();
    let good = repo.commit_file("status.txt", "ok\n", "good");
    repo.commit_file("status.txt", "broken\n", "bad");
    fs::write(repo.path().join("scratch.txt"), "untracked\n").unwrap();

    let mut command = Command::cargo_bin("culprit").unwrap();
    command.args([
        "run",
        "--repo",
        repo.path().to_str().unwrap(),
        "--good",
        &good,
        "--bad",
        "HEAD",
        "--cmd",
        "grep -q ok status.txt",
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

    let mut command = Command::cargo_bin("culprit").unwrap();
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

    let mut command = Command::cargo_bin("culprit").unwrap();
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

    let mut command = Command::cargo_bin("culprit").unwrap();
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

    let mut command = Command::cargo_bin("culprit").unwrap();
    command.args(["explain", &commit, "--repo", repo.path().to_str().unwrap()]);

    command
        .assert()
        .success()
        .stdout(predicate::str::contains("Local suspect context"))
        .stdout(predicate::str::contains(commit));
}

struct FixtureRepo {
    dir: TempDir,
}

impl FixtureRepo {
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        run_git(dir.path(), &["init"]);
        run_git(dir.path(), &["config", "user.name", "Culprit Test"]);
        run_git(dir.path(), &["config", "user.email", "culprit@example.com"]);
        run_git(dir.path(), &["config", "commit.gpgsign", "false"]);
        Self { dir }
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
