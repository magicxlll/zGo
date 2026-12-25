#!/usr/bin/env bash
# Builds and opens zGo Key Trace. Run it from a terminal that has the Input Monitoring permission.
set -euo pipefail
DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN="${DIR}/../../target/key-trace"
mkdir -p "$(dirname "${BIN}")"
if [[ ! -x "${BIN}" || "${DIR}/main.swift" -nt "${BIN}" ]]; then
  xcrun swiftc -O -swift-version 5 -o "${BIN}" "${DIR}/main.swift"
fi
exec "${BIN}"
