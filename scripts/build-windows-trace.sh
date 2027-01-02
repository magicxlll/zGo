#!/usr/bin/env bash
# Builds a diagnostic zGo that can record typing. Publish its output only when the owner asks for it.
# Usage: build-windows-trace.sh [HOST:PORT]   (where tools/trace_receiver.py listens)
set -euo pipefail

export PATH="$HOME/.cargo/bin:$PATH"
cd "$(dirname "${BASH_SOURCE[0]}")/.."

OUT="dist/trace"
mkdir -p "$OUT"
# A separate target directory keeps this binary from ever being picked up as a release build.
ZGO_TRACE_SINK="${1:-}" cargo xwin build --release \
  --target x86_64-pc-windows-msvc \
  --target-dir target/trace \
  -p zgo-windows --features trace \
  --config "target.x86_64-pc-windows-msvc.rustflags=['--remap-path-prefix=$HOME=home','--remap-path-prefix=$PWD=zgo','-Clink-arg=/PDBALTPATH:zgo.pdb']"
cp target/trace/x86_64-pc-windows-msvc/release/zgo.exe "$OUT/zgo-trace-x64.exe"
ls -lh "$OUT"
