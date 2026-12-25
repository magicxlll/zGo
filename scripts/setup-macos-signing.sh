#!/usr/bin/env bash
# Creates (once) or imports the self-signed certificate that signs every zGo.app build.
#
# macOS ties Accessibility, Input Monitoring and folder permissions to the code signature. Ad-hoc
# signatures change with every build, so each update looked like a new app. One fixed certificate
# keeps the same identity, and the permissions survive updates. No paid certificate, administrator
# password or trust setting is needed.
#
#   scripts/setup-macos-signing.sh            create the key if this Mac has none
#   scripts/setup-macos-signing.sh --import   import ZGO_SIGNING_P12_BASE64 / ZGO_SIGNING_PASSWORD (CI)
#
# The private key stays in ZGO_SIGNING_DIR, outside the repository. Losing it means users must grant
# the permissions once more, so keep a backup of that folder.
set -euo pipefail
umask 077

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SIGNING_DIR="${ZGO_SIGNING_DIR:-$HOME/.config/zgo-signing}"
P12="${SIGNING_DIR}/zgo-signing.p12"
PASSWORD_FILE="${SIGNING_DIR}/password"
KEYCHAIN="${SIGNING_DIR}/zgo-signing.keychain-db"
FINGERPRINT_FILE="${SIGNING_DIR}/certificate.sha1"
REQUIREMENT_FILE="${ROOT_DIR}/platforms/macos/signing-requirement.txt"
OPENSSL=/usr/bin/openssl

if [[ -f "${FINGERPRINT_FILE}" ]]; then
  echo "[OK] Signing key already present in ${SIGNING_DIR}"
  exit 0
fi

mkdir -p "${SIGNING_DIR}"
chmod 700 "${SIGNING_DIR}"

if [[ "${1:-}" == "--import" ]]; then
  : "${ZGO_SIGNING_P12_BASE64:?missing}" "${ZGO_SIGNING_PASSWORD:?missing}"
  printf '%s' "${ZGO_SIGNING_P12_BASE64}" | base64 -D > "${P12}"
  printf '%s' "${ZGO_SIGNING_PASSWORD}" > "${PASSWORD_FILE}"
else
  if [[ -e "${P12}" ]]; then
    echo "[FAIL] ${P12} exists but setup is incomplete; move it away or restore a backup first." >&2
    exit 1
  fi
  WORK="$(mktemp -d)"
  trap 'rm -rf "${WORK}"' EXIT
  "${OPENSSL}" rand -hex 24 | tr -d '\n' > "${PASSWORD_FILE}"
  cat > "${WORK}/cert.cnf" <<'CNF'
[req]
distinguished_name = dn
x509_extensions = v3
prompt = no
[dn]
CN = zGo Local Code Sign
[v3]
basicConstraints = critical, CA:false
keyUsage = critical, digitalSignature
extendedKeyUsage = critical, codeSigning
CNF
  "${OPENSSL}" req -x509 -newkey rsa:3072 -sha256 -nodes -days 7300 -config "${WORK}/cert.cnf" \
    -keyout "${WORK}/key.pem" -out "${WORK}/cert.pem" 2>/dev/null
  "${OPENSSL}" pkcs12 -export -inkey "${WORK}/key.pem" -in "${WORK}/cert.pem" \
    -name "zGo Local Code Sign" -out "${P12}" -passout "file:${PASSWORD_FILE}"
fi

PASSWORD="$(cat "${PASSWORD_FILE}")"
FINGERPRINT="$("${OPENSSL}" pkcs12 -in "${P12}" -nokeys -passin "file:${PASSWORD_FILE}" 2>/dev/null \
  | "${OPENSSL}" x509 -noout -fingerprint -sha1 | cut -d= -f2 | tr -d ':' | tr 'A-F' 'a-f')"
[[ "${#FINGERPRINT}" == 40 ]] || { echo "[FAIL] Could not read the certificate." >&2; exit 1; }

# A keychain of its own: the login keychain and its search list stay untouched.
security delete-keychain "${KEYCHAIN}" >/dev/null 2>&1 || true
security create-keychain -p "${PASSWORD}" "${KEYCHAIN}"
security set-keychain-settings "${KEYCHAIN}"
security unlock-keychain -p "${PASSWORD}" "${KEYCHAIN}"
security import "${P12}" -k "${KEYCHAIN}" -P "${PASSWORD}" -T /usr/bin/codesign >/dev/null
security set-key-partition-list -S apple-tool:,apple: -s -k "${PASSWORD}" "${KEYCHAIN}" >/dev/null

REQUIREMENT="identifier \"dev.zgo.ime\" and certificate leaf = H\"${FINGERPRINT}\""
if [[ ! -f "${REQUIREMENT_FILE}" ]]; then
  (umask 022 && printf '%s\n' "${REQUIREMENT}" > "${REQUIREMENT_FILE}")
  echo "[OK] Wrote ${REQUIREMENT_FILE#"${ROOT_DIR}"/} (public, commit it)"
elif [[ "$(cat "${REQUIREMENT_FILE}")" != "${REQUIREMENT}" ]]; then
  echo "[WARN] This key differs from the official one in ${REQUIREMENT_FILE#"${ROOT_DIR}"/}." >&2
  echo "       Builds from this Mac need their own permissions." >&2
fi

# Written last: its presence marks a complete setup.
printf '%s' "${FINGERPRINT}" > "${FINGERPRINT_FILE}"
echo "[OK] Signing key ready in ${SIGNING_DIR}. Back this folder up and never commit it."
