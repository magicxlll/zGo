#!/usr/bin/env bash
set -euo pipefail

# Safely harvests zGo lessons, reference cases & decisions into zapp-brain
# without modifying Git hooks or existing build pipelines.
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"

if [ "${ZAPP_BRAIN_SKIP_SYNC:-0}" = "1" ]; then
  exit 0
fi

BRAIN_BIN=""
if command -v zapp-brain >/dev/null 2>&1; then
  BRAIN_BIN="$(command -v zapp-brain)"
elif [ -x "$HOME/.zapp-brain/bin/zapp-brain" ]; then
  BRAIN_BIN="$HOME/.zapp-brain/bin/zapp-brain"
fi

if [ -z "$BRAIN_BIN" ]; then
  echo "[zapp-brain] CLI not installed on this runner; skipping brain harvest."
  exit 0
fi

# --preserve-profile keeps zGo's registered rust+webview/s1 profile intact
# (since zGo tracks project state in MEMORY.md instead of CONSTRAINTS.md).
ARGS=("harvest" "--app" "zgo" "--from-dir" "$ROOT_DIR" "--preserve-profile" "--push")
if [ "${ZAPP_BRAIN_NO_PUSH:-0}" = "1" ]; then
  ARGS+=("--no-push" "--no-pull")
fi

exec "$BRAIN_BIN" "${ARGS[@]}"
