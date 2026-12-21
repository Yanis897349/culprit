# Culprit

Find the first commit that breaks a test. Culprit runs your command at Git's
bisect candidates, prints the commits it tried, then restores your checkout.
An optional second step asks your model provider to explain the change.

## Try it on four commits

You'll need stable Rust, Git and a POSIX shell. From this checkout, run

```sh
demo="$(mktemp -d)/demo"
./scripts/create-demo-repo.sh "$demo"
cargo run --locked -- run --repo "$demo" \
  --good HEAD~3 --bad HEAD --cmd 'grep -qx ok status.txt'
git -C "$demo" log -1 --oneline HEAD~1
```

The `culprit` line should match `HEAD~1`, the commit that changed `status.txt`
from `ok` to `broken`. The tip only adds a file.

## Use it in your repository

Install with `cargo install --locked --path .`. Run `culprit doctor` in the
target checkout, then `culprit run` for prompts or supply all three arguments.

```sh
culprit run --good v1.2.0 --bad HEAD --cmd 'cargo test failing_case'
culprit explain HEAD~1
```

Choose endpoints where you have already verified the outcome. Git can resolve
adjacent endpoints without running a test. Commands run via `sh -c` at the
repository root with your permissions. Only run code you trust.

| Test exit | What Culprit does |
| --- | --- |
| 0 | Marks the revision good |
| 1–124 | Marks it bad |
| 125 | Skips it, which can leave the result inconclusive |
| 126–127 | Stops to let you fix an unavailable command |
| 128 or higher, or a signal | Aborts the search |

Culprit refuses an active bisect and checks for tracked and untracked changes.
`--allow-dirty` bypasses the cleanliness check. It never stashes your edits.
Keep test artifacts outside tracked paths. If a test prevents restoration or
the process is killed, inspect `git status`, preserve your edits, then run
`git bisect reset` if a bisect remains active.

## Optional explanations

`culprit explain <ref>` prints a local change summary. Add `--ai` to review the
destination and confirm a request. Guided runs offer the same choice. A
scripted `run` without `--ai` stays local.

The provider receives the commit ID, up to 4,000 bytes of metadata, 8,000
bytes of diff statistics, a patch excerpt and up to 40 lines (8,000 bytes)
of failing output. These can contain secrets. Culprit truncates content and
does no secret redaction.

Set `CULPRIT_API_KEY` in the environment. Other environment variables override
the `[ai]` section of `.culprit.toml` in the target repository.

| Environment | TOML key | Default |
| --- | --- | --- |
| `CULPRIT_BASE_URL` | `base_url` | `https://api.openai.com/v1` |
| `CULPRIT_MODEL` | `model` | `gpt-4.1-mini` |
| `CULPRIT_MAX_DIFF_BYTES` | `max_diff_bytes` | 24,000, capped at 1 MiB |
| `CULPRIT_MAX_OUTPUT_TOKENS` | `max_output_tokens` | 800 |
| `CULPRIT_TIMEOUT_SECONDS` | `timeout_seconds` | 60 |

`--ai --yes` skips confirmation. For a custom provider, set
`CULPRIT_BASE_URL` explicitly in the invoking environment. The client
rejects redirects and responses over 1 MiB.

## Development

Run `./scripts/check.sh` for formatting, Clippy and tests. The CLI suite
creates temporary repositories. See [AGENTS.md](AGENTS.md) for focused checks.

[MIT license](LICENSE)
