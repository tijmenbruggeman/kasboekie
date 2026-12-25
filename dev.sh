#!/usr/bin/env bash
# Run the app and restart it whenever the code changes.
set -euo pipefail
cd "$(dirname "$0")"

if ! command -v watchexec >/dev/null; then
  echo "dev.sh needs watchexec. Install it with one of:" >&2
  echo "  brew install watchexec" >&2
  echo "  cargo install --locked watchexec-cli" >&2
  exit 1
fi

exec watchexec --restart --watch src --watch Cargo.toml -- cargo run -- "$@"
