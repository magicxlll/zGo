#!/usr/bin/env bash
set -euo pipefail

export PATH="$HOME/.cargo/bin:$PATH"

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MACOS_DIR="${ROOT_DIR}/platforms/macos"
DIST_DIR="${ROOT_DIR}/dist/macos"
APP_DIR="${DIST_DIR}/zGo.app"
CONTENTS_DIR="${APP_DIR}/Contents"
MACOS_BIN_DIR="${CONTENTS_DIR}/MacOS"
RESOURCES_DIR="${CONTENTS_DIR}/Resources"

ICON_SRC="${ROOT_DIR}/assets/icons/zgo-icon.png"
COMPACT_HTML_SRC="${ROOT_DIR}/crates/zgo-ui/assets/compact.html"
INDEX_HTML_SRC="${ROOT_DIR}/crates/zgo-ui/assets/index.html"
TRANSLATE_HTML_SRC="${ROOT_DIR}/crates/zgo-ui/assets/translate.html"
SEARCH_HTML_SRC="${ROOT_DIR}/crates/zgo-ui/assets/search.html"
CAPTURE_HTML_SRC="${ROOT_DIR}/crates/zgo-ui/assets/capture.html"
CLIPBOARD_HTML_SRC="${ROOT_DIR}/crates/zgo-ui/assets/clipboard.html"
SCANNER_HTML_SRC="${ROOT_DIR}/crates/zgo-ui/assets/scanner.html"
PERMISSIONS_HTML_SRC="${ROOT_DIR}/crates/zgo-ui/assets/permissions.html"
PLIST_SRC="${MACOS_DIR}/Info.plist"
LIB_FFI="${ROOT_DIR}/target/release/libzgo_ffi.a"

ARCH="$(uname -m)"
case "${ARCH}" in
  arm64|x86_64) ;;
  *)
    echo "Unsupported architecture: ${ARCH}" >&2
    exit 1
    ;;
esac

echo "[1/4] Building Rust static library (zgo-ffi)..."
(cd "${ROOT_DIR}" && cargo build --release -p zgo-ffi)

if [[ ! -f "${LIB_FFI}" ]]; then
  echo "Missing static library: ${LIB_FFI}" >&2
  exit 1
fi

TMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/zgo-macos-build.XXXXXX")"
trap 'rm -rf "${TMP_DIR}"' EXIT

echo "[2/4] Generating AppIcon.icns from zgo-icon.png..."
ICONSET_DIR="${TMP_DIR}/AppIcon.iconset"
mkdir -p "${ICONSET_DIR}"

sips -z 16   16   "${ICON_SRC}" --out "${ICONSET_DIR}/icon_16x16.png"      >/dev/null
sips -z 32   32   "${ICON_SRC}" --out "${ICONSET_DIR}/icon_16x16@2x.png"   >/dev/null
sips -z 32   32   "${ICON_SRC}" --out "${ICONSET_DIR}/icon_32x32.png"      >/dev/null
sips -z 64   64   "${ICON_SRC}" --out "${ICONSET_DIR}/icon_32x32@2x.png"   >/dev/null
sips -z 128  128  "${ICON_SRC}" --out "${ICONSET_DIR}/icon_128x128.png"    >/dev/null
sips -z 256  256  "${ICON_SRC}" --out "${ICONSET_DIR}/icon_128x128@2x.png" >/dev/null
sips -z 256  256  "${ICON_SRC}" --out "${ICONSET_DIR}/icon_256x256.png"    >/dev/null
sips -z 512  512  "${ICON_SRC}" --out "${ICONSET_DIR}/icon_256x256@2x.png" >/dev/null
sips -z 512  512  "${ICON_SRC}" --out "${ICONSET_DIR}/icon_512x512.png"    >/dev/null
sips -z 1024 1024 "${ICON_SRC}" --out "${ICONSET_DIR}/icon_512x512@2x.png" >/dev/null

ICON_ICNS="${TMP_DIR}/AppIcon.icns"
iconutil -c icns "${ICONSET_DIR}" -o "${ICON_ICNS}"

echo "[3/4] Compiling Swift host & packaging ${APP_DIR} (${ARCH})..."
rm -rf "${APP_DIR}"
mkdir -p "${MACOS_BIN_DIR}" "${RESOURCES_DIR}"

cp "${PLIST_SRC}" "${CONTENTS_DIR}/Info.plist"
cp "${COMPACT_HTML_SRC}" "${RESOURCES_DIR}/compact.html"
cp "${INDEX_HTML_SRC}" "${RESOURCES_DIR}/index.html"
cp "${TRANSLATE_HTML_SRC}" "${RESOURCES_DIR}/translate.html"
cp "${SEARCH_HTML_SRC}" "${RESOURCES_DIR}/search.html"
cp "${CAPTURE_HTML_SRC}" "${RESOURCES_DIR}/capture.html"
cp "${CLIPBOARD_HTML_SRC}" "${RESOURCES_DIR}/clipboard.html"
cp "${SCANNER_HTML_SRC}" "${RESOURCES_DIR}/scanner.html"
cp "${PERMISSIONS_HTML_SRC}" "${RESOURCES_DIR}/permissions.html"
cp "${ICON_ICNS}" "${RESOURCES_DIR}/AppIcon.icns"

swiftc -O -swift-version 5 \
  -target "${ARCH}-apple-macos12.0" \
  -I "${MACOS_DIR}" \
  -o "${MACOS_BIN_DIR}/zGo" \
  "${MACOS_DIR}/Sources/"*.swift \
  "${LIB_FFI}" \
  -framework AppKit \
  -framework AVFoundation \
  -framework WebKit \
  -framework ApplicationServices \
  -framework Carbon \
  -framework CoreGraphics \
  -framework Foundation \
  -framework PDFKit \
  -framework Vision

# One fixed certificate keeps the permissions users granted; see scripts/setup-macos-signing.sh.
SIGNING_DIR="${ZGO_SIGNING_DIR:-$HOME/.config/zgo-signing}"
SIGN_ARGS=(--force --deep)
if [[ -n "${ZGO_CODESIGN_IDENTITY:-}" ]]; then
  echo "[4/4] Signing ${APP_DIR} with '${ZGO_CODESIGN_IDENTITY}'..."
  SIGN_ARGS+=(--sign "${ZGO_CODESIGN_IDENTITY}")
elif [[ -f "${SIGNING_DIR}/certificate.sha1" ]]; then
  echo "[4/4] Signing ${APP_DIR} with the fixed zGo certificate..."
  security unlock-keychain -p "$(cat "${SIGNING_DIR}/password")" "${SIGNING_DIR}/zgo-signing.keychain-db"
  SIGN_ARGS+=(--sign "$(cat "${SIGNING_DIR}/certificate.sha1")" --keychain "${SIGNING_DIR}/zgo-signing.keychain-db")
elif [[ "${ZGO_REQUIRE_FIXED_SIGNATURE:-0}" == "1" ]]; then
  echo "No signing key in ${SIGNING_DIR}; run scripts/setup-macos-signing.sh first." >&2
  exit 1
else
  echo "[4/4] Ad-hoc signing ${APP_DIR}: macOS will ask for every permission again after each build."
  echo "      Run scripts/setup-macos-signing.sh once to avoid that."
  SIGN_ARGS+=(--sign -)
fi
codesign "${SIGN_ARGS[@]}" "${APP_DIR}"

# Releases must keep the identity that existing installations were granted permissions for.
if [[ "${ZGO_REQUIRE_FIXED_SIGNATURE:-0}" == "1" ]]; then
  codesign --verify --deep --strict -R="$(cat "${MACOS_DIR}/signing-requirement.txt")" "${APP_DIR}"
fi

echo "Done: ${APP_DIR}"
