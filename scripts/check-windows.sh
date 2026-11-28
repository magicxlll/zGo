#!/usr/bin/env bash
set -euo pipefail

export PATH="$HOME/.cargo/bin:$PATH"

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

echo "=== 1. Native workspace tests & formatting check ==="
cargo fmt --all -- --check
cargo test --workspace

echo "=== 2. Windows MSVC cross-build verification (x64 / x86 / ARM64) ==="
for target in x86_64-pc-windows-msvc i686-pc-windows-msvc aarch64-pc-windows-msvc; do
  echo "--- Building zgo-tsf for $target ---"
  cargo xwin build -p zgo-tsf --target "$target" --xwin-arch x86_64,x86,aarch64
done

for target in x86_64-pc-windows-msvc aarch64-pc-windows-msvc; do
  echo "--- Building zgo-host for $target ---"
  cargo xwin build -p zgo-host --target "$target" --xwin-arch x86_64,x86,aarch64
done

echo "All native tests and Windows MSVC cross-builds succeeded."
