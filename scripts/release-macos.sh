#!/usr/bin/env bash
# Builds and signs the macOS package on this Mac and completes the draft GitHub release.
#
#   scripts/release-macos.sh             build, sign, check and package into dist/release (no network)
#   scripts/release-macos.sh --upload    also add the package and SHA256SUMS.txt to the draft release
#   scripts/release-macos.sh --publish   make the completed draft public; users then get the update
#
# Order: push tag vX.Y.Z, wait for the "zGo Release" workflow to create the draft with the Windows
# files, then run --upload, check the draft, and run --publish.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT_DIR}"
MODE="${1:-}"
APP="dist/macos/zGo.app"
OUT="dist/release"
ZIP="zGo-macos.zip"
SCANNER="scripts/release_scan.py"
WINDOWS_FILES=(zgo-x64.exe zgo-arm64.exe)
VERSION="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' platforms/macos/Info.plist)"
TAG="v${VERSION}"

fail() { echo "[FAIL] $*" >&2; exit 1; }

require_draft() {
  local draft
  draft="$(gh release view "${TAG}" --json isDraft -q .isDraft 2>/dev/null)" \
    || fail "No draft release ${TAG}; push the tag and wait for the zGo Release workflow."
  [[ "${draft}" == "true" ]] || fail "${TAG} is already public."
}

check_signature() {
  codesign --verify --deep --strict -R="$(cat platforms/macos/signing-requirement.txt)" "$1" \
    || fail "$1 does not carry the official zGo signature."
}

require_scanner() {
  [[ -f "${SCANNER}" ]] || fail "Missing release scanner: ${SCANNER}"
  command -v python3 >/dev/null 2>&1 || fail "python3 is required to run ${SCANNER}."
}

scan_release_files() {
  require_scanner
  local status=0
  python3 "${SCANNER}" "$@" || status=$?
  [[ "${status}" -eq 0 ]] || fail "Release scan failed (exit ${status}); aborting release."
}

case "${MODE}" in
  ""|--upload) ;;
  --publish)
    require_draft
    require_scanner
    WORK="$(mktemp -d)"
    trap 'rm -rf "${WORK}"' EXIT
    gh release download "${TAG}" --dir "${WORK}"
    for file in "${WINDOWS_FILES[@]}" "${ZIP}"; do
      grep -q "  ${file}\$" "${WORK}/SHA256SUMS.txt" || fail "SHA256SUMS.txt has no entry for ${file}; run --upload first."
    done
    (cd "${WORK}" && shasum -a 256 -c SHA256SUMS.txt) || fail "The draft does not match its checksums."
    ditto -xk "${WORK}/${ZIP}" "${WORK}/app"
    check_signature "${WORK}/app/zGo.app"
    scan_release_files "${WORK}"
    # The archived v0.1 releases carry higher version numbers, so say which one is the latest.
    gh release edit "${TAG}" --draft=false --latest
    echo "[OK] ${TAG} is public."
    exit 0
    ;;
  *) fail "Unknown option ${MODE}" ;;
esac

if [[ "${MODE}" == "--upload" ]]; then
  require_draft
  require_scanner
  [[ -z "$(git status --porcelain)" ]] || fail "Uncommitted changes; the package must match the tag."
  [[ "$(git rev-parse HEAD)" == "$(git rev-parse "${TAG}^{commit}")" ]] || fail "HEAD is not ${TAG}."
fi

ZGO_REQUIRE_FIXED_SIGNATURE=1 ./scripts/build-macos.sh
rm -rf "${OUT}"
mkdir -p "${OUT}"
ditto -c -k --keepParent "${APP}" "${OUT}/${ZIP}"

# Check what users will unpack, not only what was built.
CHECK_DIR="$(mktemp -d)"
trap 'rm -rf "${CHECK_DIR}"' EXIT
ditto -xk "${OUT}/${ZIP}" "${CHECK_DIR}"
check_signature "${CHECK_DIR}/zGo.app"

if [[ "${MODE}" == "--upload" ]]; then
  for file in "${WINDOWS_FILES[@]}"; do
    gh release download "${TAG}" --pattern "${file}" --dir "${OUT}"
  done
fi
(cd "${OUT}" && shasum -a 256 -- * > "${CHECK_DIR}/sums" && mv "${CHECK_DIR}/sums" SHA256SUMS.txt)

if [[ "${MODE}" == "--upload" ]]; then
  scan_release_files "${OUT}"
  gh release upload "${TAG}" "${OUT}/${ZIP}" "${OUT}/SHA256SUMS.txt" --clobber
  echo "[OK] Draft ${TAG} is complete. Check it, then run: scripts/release-macos.sh --publish"
else
  echo "[OK] Packaged ${TAG} in ${OUT}; nothing was uploaded."
fi
