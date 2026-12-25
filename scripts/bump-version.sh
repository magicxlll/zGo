#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TARGET_VERSION="${1:-}"

python3 - "$ROOT_DIR" "$TARGET_VERSION" <<'PY'
import pathlib
import re
import sys

root = pathlib.Path(sys.argv[1])
requested = sys.argv[2].strip().lstrip("vV")

cargo_path = root / "Cargo.toml"
cargo_text = cargo_path.read_text(encoding="utf-8")
m = re.search(r'(\[workspace\.package\][^\[]*?^version\s*=\s*")([^"]+)(")', cargo_text, re.M | re.S)
if not m:
    sys.exit("[FAIL] Could not find [workspace.package] version in Cargo.toml")
old_ver = m.group(2)

if requested:
    new_ver = requested
else:
    parts = old_ver.split(".")
    if len(parts) != 3 or not all(p.isdigit() for p in parts):
        sys.exit(f"[FAIL] Cannot auto-increment non-SemVer version: {old_ver!r}")
    new_ver = f"{parts[0]}.{parts[1]}.{int(parts[2]) + 1}"

if not re.match(r"^\d+\.\d+\.\d+$", new_ver):
    sys.exit(f"[FAIL] Invalid SemVer version: {new_ver!r} (expected X.Y.Z)")

if new_ver == old_ver:
    print(f"[OK] Version already {new_ver}")
    sys.exit(0)

def update_file(rel_path: str, transform):
    p = root / rel_path
    if not p.exists():
        print(f"[SKIP] Missing {rel_path}")
        return
    before = p.read_text(encoding="utf-8")
    after = transform(before)
    if after != before:
        p.write_text(after, encoding="utf-8")
        print(f"[OK] Updated {rel_path}")
    else:
        print(f"[WARN] No match changed in {rel_path}")

update_file(
    "Cargo.toml",
    lambda s: re.sub(
        r'(\[workspace\.package\][^\[]*?^version\s*=\s*")([^"]+)(")',
        lambda g: f"{g.group(1)}{new_ver}{g.group(3)}",
        s,
        count=1,
        flags=re.M | re.S,
    ),
)

update_file(
    "crates/zgo-windows/build.rs",
    lambda s: re.sub(
        r'(<assemblyIdentity\s+version=")\d+\.\d+\.\d+\.\d+(")',
        lambda g: f"{g.group(1)}{new_ver}.0{g.group(2)}",
        s,
        count=1,
    ),
)

update_file(
    "platforms/macos/Info.plist",
    lambda s: re.sub(
        r'(<key>CFBundle(?:ShortVersionString|Version)</key>\s*<string>)\d+\.\d+\.\d+(</string>)',
        lambda g: f"{g.group(1)}{new_ver}{g.group(2)}",
        s,
    ),
)

update_file(
    ".github/workflows/release.yml",
    lambda s: re.sub(
        r"(default:\s*')\d+\.\d+\.\d+(')",
        lambda g: f"{g.group(1)}{new_ver}{g.group(2)}",
        s,
        count=1,
    ),
)

update_file(
    "scripts/build-windows.sh",
    lambda s: re.sub(
        r"(zGo v)\d+\.\d+\.\d+( — Hướng dẫn chạy thử)",
        lambda g: f"{g.group(1)}{new_ver}{g.group(2)}",
        s,
        count=1,
    ),
)

for ui_rel in ("crates/zgo-ui/assets/compact.html", "crates/zgo-ui/assets/index.html"):
    update_file(
        ui_rel,
        lambda s, ov=old_ver, nv=new_ver: s.replace(ov, nv),
    )

update_file(
    "README.md",
    lambda s: re.sub(
        r"((?:# zGo|## Điểm nổi bật) \(`v)\d+\.\d+\.\d+(`\))",
        lambda g: f"{g.group(1)}{new_ver}{g.group(2)}",
        s,
    ),
)

print(f"Version bumped: {old_ver} -> {new_ver}")
PY
