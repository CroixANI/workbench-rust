#!/usr/bin/env bash
# Every check a change must pass, in one command. CI runs exactly this.
# Run from the repository root: bash checks/all.sh
set -euo pipefail

echo "== format";  cargo fmt --check
echo "== lint";    cargo clippy --all-targets -- -D warnings
echo "== tests";   cargo test --quiet
echo "== scripts"; for file in ui/*.js; do node --check "$file"; done
echo "== chats";   cargo build --quiet && python3 checks/e2e_chats.py target/debug/workbench
echo "== rules";   python3 checks/quality.py --self-test && python3 checks/quality.py
echo "All checks passed."
