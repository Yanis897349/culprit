# Working on Culprit

Use stable Rust with rustfmt and Clippy, Git and a POSIX shell. Run commands
from the repository root. Tests need no credentials.

| Change | Entry points | Focused check |
| --- | --- | --- |
| Candidate selection, reset, interrupts | `src/bisect.rs`, `src/git.rs` | `cargo test --locked --test cli` |
| Output limits and encoding | `src/capture.rs`, `src/ai.rs` | `cargo test --locked --bin culprit` |
| Flags, prompts, provider settings | `src/cli.rs`, `src/config.rs`, `src/doctor.rs` | `cargo test --locked --test cli` and `cargo run --locked -- run --help` |

- Exercise checkout changes in the disposable histories in `tests/cli.rs`.
  Assert the reported culprit field, branch or detached HEAD and remaining
  bisect state. A hash can also appear in the transcript. Cover both quoted
  and unquoted Git terms when changing completion detection.
- Resolve refs before starting. Never reset a session you did not start or
  discard user edits to make cleanup succeed.
- Keep local commands independent of provider credentials. Use only synthetic
  patches, logs and loopback providers in request tests. Keep the consent
  prompt, payload limits and README aligned when changing outbound data.
- For dependency updates, run `cargo deny --locked check advisories` and
  review the changed crates in `Cargo.lock`. Exercise a loopback request
  when changing the HTTP client.
- Run `./scripts/check.sh` before handoff. For manifest or packaging changes,
  verify a clean checkout with `cargo package --locked --target-dir target/package-check`.
  This keeps the packaged binary out of the integration tests’ target directory.
