#!/usr/bin/env sh
set -eu

target="${1:-/tmp/culprit-demo}"

if [ -e "$target" ]; then
  echo "Target already exists: $target" >&2
  exit 1
fi

mkdir -p "$target"
git -C "$target" init -b main >/dev/null
git -C "$target" config user.name "Culprit Demo"
git -C "$target" config user.email "demo@example.com"
git -C "$target" config commit.gpgsign false

printf "ok\n" > "$target/status.txt"
git -C "$target" add status.txt
git -C "$target" commit -m "good: status starts ok" >/dev/null

printf "ok\n" > "$target/status.txt"
printf "notes are still healthy\n" > "$target/notes.txt"
git -C "$target" add status.txt notes.txt
git -C "$target" commit -m "chore: add notes" >/dev/null

printf "broken\n" > "$target/status.txt"
git -C "$target" add status.txt
git -C "$target" commit -m "feat: change status marker" >/dev/null

printf "later work\n" > "$target/later.txt"
git -C "$target" add later.txt
git -C "$target" commit -m "chore: add later work" >/dev/null

cat <<EOF
Created demo repo at $target

Try:
  cd "$target"
  culprit run --good HEAD~3 --bad HEAD --cmd "grep -qx ok status.txt"
EOF
