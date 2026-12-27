#!/usr/bin/env python3
"""Pre-release secret scanner (Python 3.9+ stdlib only, macOS/Linux/Windows).

Contract:
  python3 scripts/release_scan.py FILE_OR_DIR...
  Exit 0: clean (WARN and PARTIAL do not fail)
  Exit 1: secret or sensitive file found (BLOCK)
  Exit 2: cannot scan / missing args / missing file / corrupt archive / size limit
No bypass flags are supported.

Token boundary behavior:
  - GitHub classic (ghp_/gho_/ghu_/ghs_/ghr_ + 36 chars): matches without
    word boundaries (including overlapping matches). The last 6 chars are the
    base62-encoded (0-9A-Za-z, zero-padded) CRC32 of the first 30 chars.
    Valid CRC32 -> BLOCK regardless of boundaries.
    Invalid CRC32 with both word boundaries -> still BLOCK.
    Invalid CRC32 without boundaries -> ignored (avoids Rust identifier noise).
  - github_pat_, sk-ant-, sk-proj-/svcacct-/admin-/live-, glpat-, xox?-, xapp-:
    matched without alphanumeric/underscore boundaries (catches concatenated
    strings inside Rust/Go/Dart binaries).
  - Telegram bot tokens: when the 35-char suffix starts with "AA", letter
    boundaries on both ends are relaxed (only leading digit guard remains).
    Other Telegram-shaped suffixes keep strict boundaries.
  - Limitation (AWS AKIA/ASIA and legacy prefix-less OpenAI sk- keys): strict
    alphanumeric/underscore boundaries are intentionally kept to avoid heavy
    false positives in compiled binaries and random base62 strings. Tokens
    concatenated directly onto letters/digits without separators may not match.
"""

from __future__ import annotations

import base64
import bz2
from collections import defaultdict
from dataclasses import dataclass, field
import gzip
import hashlib
import lzma
import os
from pathlib import Path
import posixpath
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
from typing import BinaryIO, Callable, Dict, List, Optional, Pattern, Set, Tuple
import zipfile
import zlib

CHUNK_SIZE = 4 * 1024 * 1024  # 4 MiB
OVERLAP_SIZE = 16 * 1024  # 16 KiB (even, covers large PEM keys & boundary splits)
MAX_NESTING_DEPTH = 4
MAX_DECOMPRESSED_BYTES = 2 * 1024 * 1024 * 1024  # 2 GiB total per top-level target
SPOOL_THRESHOLD = 16 * 1024 * 1024  # 16 MiB before spilling nested archive to temp file
HEADER_PEEK_SIZE = 512
MAX_WARN_LOCATIONS = 3

ZIP_EXTS = {".apk", ".aab", ".ipa", ".zip", ".jar", ".whl"}
RAW_PARTIAL_EXTS = {".exe", ".msi"}
UNSUPPORTED_ARCHIVE_EXTS = {".7z", ".rar", ".zst", ".zstd"}
MAC_PKG_EXT = ".pkg"
MAC_DMG_EXT = ".dmg"

# Sensitive filenames inside packages / directories (exact lowercase match or rules)
SENSITIVE_EXACT_NAMES = {
    "key.properties",
    ".release_token",
    ".dev.vars",
    "id_rsa",
    "id_ed25519",
}
SENSITIVE_SUFFIXES = (".jks", ".keystore", ".p12")

_BASE62_ALPHABET = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz"
_IDENT_BYTES = frozenset(b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz_")


class ScanError(Exception):
    """Raised when a file or archive cannot be safely scanned (exit 2)."""


class DecompressionLimitError(ScanError):
    """Raised when decompressed byte budget is exceeded (always exit 2)."""


class _SeekableSpool:
    """Wrap SpooledTemporaryFile with stream predicates missing in Python 3.9."""

    def __init__(self, max_size: int = SPOOL_THRESHOLD) -> None:
        self._file = tempfile.SpooledTemporaryFile(max_size=max_size)

    def write(self, data: bytes) -> int:
        return self._file.write(data)

    def read(self, size: int = -1) -> bytes:
        return self._file.read(size)

    def readline(self, size: int = -1) -> bytes:
        return self._file.readline(size)

    def readinto(self, b: bytearray) -> int:
        data = self._file.read(len(b))
        n = len(data)
        b[:n] = data
        return n

    def seek(self, offset: int, whence: int = 0) -> int:
        return self._file.seek(offset, whence)

    def tell(self) -> int:
        return self._file.tell()

    def flush(self) -> None:
        self._file.flush()

    def seekable(self) -> bool:
        return True

    def readable(self) -> bool:
        return True

    def writable(self) -> bool:
        return True

    @property
    def closed(self) -> bool:
        return self._file.closed

    def close(self) -> None:
        self._file.close()


class _PrefixedStream:
    """Prepend already-peeked header bytes back onto a sequential stream."""

    def __init__(self, prefix: bytes, stream: BinaryIO) -> None:
        self._prefix = prefix
        self._stream = stream

    def read(self, size: int = -1) -> bytes:
        if self._prefix:
            if size is None or size < 0:
                rest = self._stream.read()
                out = self._prefix + rest
                self._prefix = b""
                return out
            if size <= len(self._prefix):
                out = self._prefix[:size]
                self._prefix = self._prefix[size:]
                return out
            out = self._prefix
            self._prefix = b""
            return out + self._stream.read(size - len(out))
        return self._stream.read(size)


@dataclass
class DecompressionBudget:
    limit: int = MAX_DECOMPRESSED_BYTES
    used: int = 0

    def consume(self, amount: int, location: str) -> None:
        self.used += amount
        if self.used > self.limit:
            raise DecompressionLimitError(
                f"Decompressed size limit exceeded ({self.limit} bytes) at {location}"
            )


@dataclass(frozen=True)
class PatternRule:
    level: str  # "BLOCK" or "WARN"
    kind: str
    regex: Pattern[bytes]
    group: int = 0
    validator: Optional[Callable[[bytes], bool]] = None
    must_contain_any: Tuple[bytes, ...] = ()


def _base62_encode(num: int, width: int = 6) -> str:
    chars: List[str] = []
    for _ in range(width):
        num, rem = divmod(num, 62)
        chars.append(_BASE62_ALPHABET[rem])
    return "".join(reversed(chars))


def github_classic_crc32_valid(token: bytes) -> bool:
    """Verify GitHub classic token CRC32 (last 6 base62 chars of first 30 body chars)."""
    if len(token) != 40 or token[3:4] != b"_":
        return False
    body = token[4:]
    crc = zlib.crc32(body[:30]) & 0xFFFFFFFF
    expected = _base62_encode(crc, 6).encode("ascii")
    return body[30:] == expected


def _validate_access_token_value(raw: bytes) -> bool:
    """Reject empty or obvious template placeholders like <token> / ${TOKEN}."""
    if not raw:
        return False
    text = raw.decode("ascii", errors="ignore")
    if text.startswith(("$", "<", "{", "%")):
        return False
    if set(text) <= {"*"}:
        return False
    upper = text.upper()
    if upper in {"REDACTED", "TOKEN", "YOUR_TOKEN", "PLACEHOLDER", "CHANGEME", "EXAMPLE"}:
        return False
    return True


def _validate_pem_body(raw_body: bytes) -> bool:
    """Ensure a PEM private key contains a real base64-encoded binary key body."""
    compact = re.sub(rb"\s+", b"", raw_body)
    if len(compact) < 64 or len(compact) % 4 != 0:
        return False
    if not re.fullmatch(rb"[A-Za-z0-9+/]+={0,2}", compact):
        return False
    try:
        decoded = base64.b64decode(compact, validate=True)
    except Exception:
        return False
    if len(decoded) < 48:
        return False
    if len(set(decoded)) < 4:
        return False
    return True


def _validate_openai_legacy_candidate(raw: bytes) -> bool:
    """Require mixed case + digit in legacy 48-char sk- candidates to reduce noise."""
    body = raw[3:]
    if body.startswith(b"ant-"):
        return False
    return (
        any(48 <= b <= 57 for b in body)
        and any(65 <= b <= 90 for b in body)
        and any(97 <= b <= 122 for b in body)
    )


def _validate_telegram_token(raw: bytes) -> bool:
    """Check suffix after colon is 35 chars and contains at least one ASCII letter."""
    parts = raw.split(b":", 1)
    if len(parts) != 2:
        return False
    suffix = parts[1]
    if len(suffix) != 35:
        return False
    return any((65 <= b <= 90) or (97 <= b <= 122) for b in suffix)


def _build_rules() -> Tuple[Pattern[bytes], List[PatternRule]]:
    # Build pattern tokens piecewise so static source scanners do not flag this file.
    gh_classic_prefix = b"(?:" + b"gh" + b"p|" + b"gh" + b"o|" + b"gh" + b"u|" + b"gh" + b"s|" + b"gh" + b"r)"
    gh_pat_prefix = b"github" + b"_pat" + b"_"
    pem_begin = b"-----BEG" + b"IN (?:[A-Z0-9 ]+ )?PRI" + b"VATE KEY-----"
    pem_end = b"-----E" + b"ND (?:[A-Z0-9 ]+ )?PRI" + b"VATE KEY-----"
    ant_prefix = b"sk-" + b"ant-"
    oai_typed_prefix = b"sk-" + b"(?:proj|svcacct|admin|live)-"
    oai_t3_mid = b"T3Bl" + b"bkFJ"
    slack_prefix = b"xox" + b"[baprs]-"
    slack_app_prefix = b"xa" + b"pp-"
    gl_prefix = b"glp" + b"at-"
    aws_prefix = b"(?:AK" + b"IA|AS" + b"IA)"
    google_prefix = b"AI" + b"za"
    mac_users = b"/Us" + b"ers/"
    mac_volumes = b"/Vol" + b"umes/"
    win_users = b"[Cc]:\\\\+" + b"Us" + b"ers\\\\+"

    # Overlapping lookahead match without word boundaries; CRC/boundary checked in code.
    gh_classic_rx = re.compile(rb"(?=(" + gh_classic_prefix + rb"_[A-Za-z0-9]{36}))")

    rules = [
        # --- BLOCK ---
        PatternRule(
            "BLOCK",
            "github_token_fine_grained",
            re.compile(gh_pat_prefix + rb"[A-Za-z0-9]{22}_[A-Za-z0-9]{59}"),
            must_contain_any=(gh_pat_prefix,),
        ),
        PatternRule(
            "BLOCK",
            "url_x_access_token",
            re.compile(rb"x-access-token:([^\s@/'\"<>\\]+)@", re.IGNORECASE),
            group=1,
            validator=_validate_access_token_value,
            must_contain_any=(b"@",),
        ),
        PatternRule(
            "BLOCK",
            "pem_private_key",
            re.compile(pem_begin + rb"\s+([A-Za-z0-9+/=\s]{64,}?)" + pem_end),
            group=1,
            validator=_validate_pem_body,
            must_contain_any=(b"PRI" + b"VATE KEY-----",),
        ),
        PatternRule(
            "BLOCK",
            "anthropic_api_key",
            re.compile(ant_prefix + rb"[A-Za-z0-9_-]{32,}"),
            must_contain_any=(ant_prefix,),
        ),
        PatternRule(
            "BLOCK",
            "openai_api_key",
            re.compile(oai_typed_prefix + rb"[A-Za-z0-9_-]{32,}"),
            must_contain_any=(b"sk-",),
        ),
        PatternRule(
            "BLOCK",
            "openai_api_key",
            re.compile(rb"(?<![A-Za-z0-9_])sk-[A-Za-z0-9]{20}" + oai_t3_mid + rb"[A-Za-z0-9]{20}(?![A-Za-z0-9_])"),
            must_contain_any=(oai_t3_mid,),
        ),
        PatternRule(
            "BLOCK",
            "openai_api_key",
            re.compile(rb"(?<![A-Za-z0-9_])sk-[A-Za-z0-9]{48}(?![A-Za-z0-9_])"),
            validator=_validate_openai_legacy_candidate,
            must_contain_any=(b"sk-",),
        ),
        PatternRule(
            "BLOCK",
            "slack_token",
            re.compile(slack_prefix + rb"[A-Za-z0-9-]{20,}"),
            must_contain_any=(b"xox",),
        ),
        PatternRule(
            "BLOCK",
            "slack_token",
            re.compile(
                slack_app_prefix + rb"[0-9]-[A-Z0-9]{8,}-[0-9]{8,}-[A-Za-z0-9]{32,}"
            ),
            must_contain_any=(slack_app_prefix,),
        ),
        PatternRule(
            "BLOCK",
            "gitlab_token",
            re.compile(gl_prefix + rb"[A-Za-z0-9_-]{20,}"),
            must_contain_any=(gl_prefix,),
        ),
        PatternRule(
            "BLOCK",
            "aws_access_key",
            re.compile(rb"(?<![A-Za-z0-9_])" + aws_prefix + rb"[0-9A-Z]{16}(?![A-Za-z0-9_])"),
            must_contain_any=(b"AK" + b"IA", b"AS" + b"IA"),
        ),
        # Telegram AA-prefixed suffix: relax letter boundaries on both ends.
        PatternRule(
            "BLOCK",
            "telegram_bot_token",
            re.compile(rb"(?<!\d)\d{8,10}:AA[A-Za-z0-9_-]{33}"),
            validator=_validate_telegram_token,
            must_contain_any=(b":AA",),
        ),
        # Other Telegram suffixes: keep strict boundaries.
        PatternRule(
            "BLOCK",
            "telegram_bot_token",
            re.compile(rb"(?<![A-Za-z0-9_:/-])\d{8,10}:(?!AA)[A-Za-z0-9_-]{35}(?![A-Za-z0-9_-])"),
            validator=_validate_telegram_token,
            must_contain_any=(b":",),
        ),
        # --- WARN ---
        PatternRule(
            "WARN",
            "google_api_key",
            re.compile(rb"(?<![A-Za-z0-9_])" + google_prefix + rb"[0-9A-Za-z_-]{35}(?![A-Za-z0-9_])"),
            must_contain_any=(google_prefix,),
        ),
        PatternRule(
            "WARN",
            "local_path_user",
            re.compile(mac_users + rb"[A-Za-z0-9._-]+"),
            must_contain_any=(mac_users,),
        ),
        PatternRule(
            "WARN",
            "local_path_volume",
            re.compile(mac_volumes + rb"[A-Za-z0-9._-]+/"),
            must_contain_any=(mac_volumes,),
        ),
        PatternRule(
            "WARN",
            "local_path_windows_user",
            re.compile(win_users + rb"[A-Za-z0-9._-]+"),
            must_contain_any=(b"Us" + b"ers\\",),
        ),
        PatternRule(
            "WARN",
            "gmail_address",
            re.compile(rb"(?<![A-Za-z0-9._%+-])[A-Za-z0-9._%+-]{1,64}@gmail\.com(?![A-Za-z0-9.-])", re.IGNORECASE),
            must_contain_any=(b"@",),
        ),
    ]
    return gh_classic_rx, rules


GH_CLASSIC_RX, RULES = _build_rules()
UTF16LE_RUN_RE = re.compile(rb"(?:[\x20-\x7e\r\n\t]\x00){8,}")


def sha256_hex(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def is_sensitive_filename(entry_path: str) -> bool:
    normalized = entry_path.replace("\\", "/")
    base = posixpath.basename(normalized).lower()
    if not base or base == ".env.example":
        return False
    if base == ".env" or base.startswith(".env."):
        return True
    if base in SENSITIVE_EXACT_NAMES:
        return True
    return base.endswith(SENSITIVE_SUFFIXES)


def archive_kind(path_str: str) -> Optional[str]:
    low = path_str.lower()
    if low.endswith(".tar.gz") or low.endswith(".tgz"):
        return "tar.gz"
    if low.endswith(".tar.bz2") or low.endswith(".tbz2") or low.endswith(".tbz"):
        return "tar.bz2"
    if low.endswith(".tar.xz") or low.endswith(".txz"):
        return "tar.xz"
    if low.endswith(".tar"):
        return "tar"
    if low.endswith(".gz"):
        return "gz"
    if low.endswith(".bz2"):
        return "bz2"
    if low.endswith(".xz"):
        return "xz"
    _, ext = os.path.splitext(low)
    if ext in ZIP_EXTS:
        return "zip"
    if ext in UNSUPPORTED_ARCHIVE_EXTS:
        return "unsupported_partial"
    if ext == MAC_DMG_EXT:
        return "dmg"
    if ext == MAC_PKG_EXT:
        return "pkg"
    if ext in RAW_PARTIAL_EXTS:
        return "raw_partial"
    return None


def detect_magic_kind(header: bytes) -> Optional[str]:
    """Identify archive format from initial bytes regardless of file extension."""
    if not header:
        return None
    if header.startswith(b"PK\x03\x04"):
        return "zip"
    if len(header) >= 3 and header[:3] == b"\x1f\x8b\x08":
        return "gz"
    if (
        len(header) >= 10
        and header[:3] == b"BZh"
        and 49 <= header[3] <= 57
        and header[4:10] == b"1AY&SY"
    ):
        return "bz2"
    if header.startswith(b"\xfd7zXZ\x00"):
        return "xz"
    if len(header) >= 262 and header[257:262] == b"ustar":
        return "tar"
    if header.startswith(b"7z\xbc\xaf\x27\x1c"):
        return "unsupported_partial"
    if header.startswith(b"Rar!\x1a\x07\x00") or header.startswith(b"Rar!\x1a\x07\x01\x00"):
        return "unsupported_partial"
    if header.startswith(b"\x28\xb5\x2f\xfd"):
        return "unsupported_partial"
    return None


def _strip_single_stream_ext(name: str, kind: str) -> str:
    ext = f".{kind}"
    if name.lower().endswith(ext):
        return name[: -len(ext)]
    return ""


def _read_file_header(file_path: Path) -> bytes:
    with file_path.open("rb") as fh:
        return fh.read(HEADER_PEEK_SIZE)


@dataclass
class Finding:
    level: str
    kind: str
    location: str
    fp8: str


@dataclass
class Scanner:
    allowlist: Set[str] = field(default_factory=set)
    files_scanned: int = 0
    allowlisted: int = 0
    errors: List[str] = field(default_factory=list)
    partials: List[str] = field(default_factory=list)
    block_findings: List[Finding] = field(default_factory=list)
    warn_findings: Dict[str, List[Finding]] = field(default_factory=lambda: defaultdict(list))
    _seen: Set[Tuple[str, str, str, str]] = field(default_factory=set)
    _seen_partials: Set[str] = field(default_factory=set)

    def add_partial(self, location: str) -> None:
        if location not in self._seen_partials:
            self._seen_partials.add(location)
            self.partials.append(location)

    def record(self, level: str, kind: str, location: str, raw_value: bytes) -> None:
        full_hash = sha256_hex(raw_value)
        if full_hash in self.allowlist:
            self.allowlisted += 1
            return
        key = (level, kind, location, full_hash)
        if key in self._seen:
            return
        self._seen.add(key)
        finding = Finding(level=level, kind=kind, location=location, fp8=full_hash[:8])
        if level == "BLOCK":
            self.block_findings.append(finding)
        else:
            self.warn_findings[kind].append(finding)

    def check_sensitive_name(self, entry_path: str, display_location: str) -> None:
        if is_sensitive_filename(entry_path):
            normalized = entry_path.replace("\\", "/")
            self.record("BLOCK", "sensitive_file", display_location, normalized.encode("utf-8", errors="replace"))

    def _scan_slice_rules(
        self,
        buf: bytes,
        location: str,
        is_first_chunk: bool = True,
        is_eof: bool = True,
    ) -> None:
        # GitHub classic: overlapping matches without boundaries; CRC32 overrides boundary check.
        if b"gh" in buf and b"_" in buf:
            buf_len = len(buf)
            for m in GH_CLASSIC_RX.finditer(buf):
                val = m.group(1)
                if github_classic_crc32_valid(val):
                    self.record("BLOCK", "github_token_classic", location, val)
                    continue
                start = m.start(1)
                end = m.end(1)
                left_ok = (start == 0 and is_first_chunk) or (start > 0 and buf[start - 1] not in _IDENT_BYTES)
                right_ok = (end == buf_len and is_eof) or (end < buf_len and buf[end] not in _IDENT_BYTES)
                if left_ok and right_ok:
                    self.record("BLOCK", "github_token_classic", location, val)

        for rule in RULES:
            needles = rule.must_contain_any
            if needles and not any(n in buf for n in needles):
                continue
            for m in rule.regex.finditer(buf):
                val = m.group(rule.group)
                if rule.validator and not rule.validator(val):
                    continue
                self.record(rule.level, rule.kind, location, val)

    def scan_buffer(
        self,
        buf: bytes,
        location: str,
        scan_utf16: bool = False,
        is_first_chunk: bool = True,
        is_eof: bool = True,
    ) -> None:
        if not buf:
            return
        self._scan_slice_rules(buf, location, is_first_chunk=is_first_chunk, is_eof=is_eof)

        if scan_utf16:
            for u_match in UTF16LE_RUN_RE.finditer(buf):
                ascii_slice = u_match.group(0)[::2]
                self._scan_slice_rules(ascii_slice, location, is_first_chunk=True, is_eof=True)

    def scan_stream(
        self,
        stream: BinaryIO,
        location: str,
        budget: Optional[DecompressionBudget] = None,
        scan_utf16: bool = False,
    ) -> None:
        self.files_scanned += 1
        chunk_sz = max(1, CHUNK_SIZE)
        overlap_sz = max(0, OVERLAP_SIZE)
        if overlap_sz % 2 == 1:
            overlap_sz += 1

        try:
            chunk = stream.read(chunk_sz)
        except (
            OSError,
            EOFError,
            zipfile.BadZipFile,
            tarfile.TarError,
            gzip.BadGzipFile,
            lzma.LZMAError,
            zlib.error,
        ) as exc:
            raise ScanError(f"Failed reading {location}: {exc}") from exc

        if not chunk:
            return

        bom_utf16 = chunk[:2] == b"\xff\xfe"
        tail = b""
        is_first_chunk = True
        while chunk:
            if budget is not None:
                budget.consume(len(chunk), location)
            try:
                next_chunk = stream.read(chunk_sz)
            except (
                OSError,
                EOFError,
                zipfile.BadZipFile,
                tarfile.TarError,
                gzip.BadGzipFile,
                lzma.LZMAError,
                zlib.error,
            ) as exc:
                raise ScanError(f"Failed reading {location}: {exc}") from exc

            buf = tail + chunk
            self.scan_buffer(
                buf,
                location,
                scan_utf16=(scan_utf16 or bom_utf16),
                is_first_chunk=is_first_chunk,
                is_eof=(not next_chunk),
            )
            if overlap_sz > 0:
                tail = buf[-overlap_sz:]
            else:
                tail = b""
            chunk = next_chunk
            is_first_chunk = False

    def _copy_to_spool(
        self, stream: BinaryIO, location: str, budget: DecompressionBudget
    ) -> _SeekableSpool:
        spool = _SeekableSpool(max_size=SPOOL_THRESHOLD)
        while True:
            chunk = stream.read(CHUNK_SIZE)
            if not chunk:
                break
            budget.consume(len(chunk), location)
            spool.write(chunk)
        spool.seek(0)
        return spool

    def scan_zip_source(
        self,
        source: BinaryIO | _SeekableSpool | str,
        display_path: str,
        depth: int,
        budget: DecompressionBudget,
    ) -> None:
        try:
            zf = zipfile.ZipFile(source, "r")  # type: ignore[arg-type]
        except (zipfile.BadZipFile, zipfile.LargeZipFile, OSError, ValueError) as exc:
            raise ScanError(f"Corrupt or unreadable zip archive {display_path}: {exc}") from exc

        with zf:
            for info in zf.infolist():
                if info.is_dir():
                    continue
                inner_name = info.filename
                entry_loc = f"{display_path}!{inner_name}"
                self.check_sensitive_name(inner_name, entry_loc)

                if info.flag_bits & 0x1:
                    raise ScanError(f"Encrypted zip member cannot be scanned: {entry_loc}")

                kind = archive_kind(inner_name)
                try:
                    with zf.open(info, "r") as member_stream:
                        self._dispatch_member_stream(member_stream, inner_name, entry_loc, kind, depth, budget)
                except DecompressionLimitError:
                    raise
                except ScanError:
                    raise
                except Exception as exc:
                    raise ScanError(f"Corrupt zip member {entry_loc}: {exc}") from exc

    def scan_tar_source(
        self,
        source: BinaryIO | _SeekableSpool | str,
        mode: str,
        display_path: str,
        depth: int,
        budget: DecompressionBudget,
    ) -> None:
        try:
            if isinstance(source, str):
                tf = tarfile.open(name=source, mode=mode)
            else:
                tf = tarfile.open(fileobj=source, mode=mode)  # type: ignore[arg-type]
        except (tarfile.TarError, gzip.BadGzipFile, lzma.LZMAError, zlib.error, EOFError, OSError, ValueError) as exc:
            raise ScanError(f"Corrupt or unreadable tar archive {display_path}: {exc}") from exc

        with tf:
            try:
                for member in tf:
                    if not member.isreg():
                        continue
                    inner_name = member.name
                    entry_loc = f"{display_path}!{inner_name}"
                    self.check_sensitive_name(inner_name, entry_loc)
                    member_stream = tf.extractfile(member)
                    if member_stream is None:
                        continue
                    with member_stream:
                        kind = archive_kind(inner_name)
                        self._dispatch_member_stream(member_stream, inner_name, entry_loc, kind, depth, budget)
            except DecompressionLimitError:
                raise
            except ScanError:
                raise
            except Exception as exc:
                raise ScanError(f"Corrupt tar archive {display_path}: {exc}") from exc

    def scan_single_compressed_source(
        self,
        source: BinaryIO | _SeekableSpool | str,
        kind: str,
        display_path: str,
        depth: int,
        budget: DecompressionBudget,
        from_magic_only: bool = False,
    ) -> None:
        raw_base = os.path.basename(display_path)
        if "!" in raw_base:
            raw_base = raw_base.split("!")[-1]
        inner_base = _strip_single_stream_ext(raw_base, kind) if not from_magic_only else ""
        if inner_base:
            inner_loc = f"{display_path}!{inner_base}"
            self.check_sensitive_name(inner_base, inner_loc)
        else:
            inner_loc = f"{display_path}!stream"

        try:
            if kind == "gz":
                comp: BinaryIO = gzip.open(source, "rb") if isinstance(source, str) else gzip.GzipFile(fileobj=source, mode="rb")  # type: ignore[arg-type,assignment]
            elif kind == "bz2":
                comp = bz2.BZ2File(source, mode="rb")  # type: ignore[arg-type,assignment]
            elif kind == "xz":
                comp = lzma.LZMAFile(source, mode="rb")  # type: ignore[arg-type,assignment]
            else:
                raise ScanError(f"Unsupported compressed stream kind: {kind}")
        except (gzip.BadGzipFile, lzma.LZMAError, zlib.error, OSError, ValueError) as exc:
            raise ScanError(f"Corrupt or unreadable {kind} file {display_path}: {exc}") from exc

        with comp:
            try:
                inner_kind = archive_kind(inner_base) if inner_base else None
                self._dispatch_member_stream(comp, inner_base, inner_loc, inner_kind, depth, budget)
            except DecompressionLimitError:
                raise
            except ScanError:
                raise
            except Exception as exc:
                raise ScanError(f"Corrupt {kind} stream {display_path}: {exc}") from exc

    def _run_archive_kind(
        self,
        source: BinaryIO | _SeekableSpool | str,
        kind: str,
        display_path: str,
        depth: int,
        budget: DecompressionBudget,
        from_magic_only: bool = False,
    ) -> None:
        if kind == "zip":
            self.scan_zip_source(source, display_path, depth, budget)
        elif kind == "tar":
            self.scan_tar_source(source, "r:", display_path, depth, budget)
        elif kind == "tar.gz":
            self.scan_tar_source(source, "r:gz", display_path, depth, budget)
        elif kind == "tar.bz2":
            self.scan_tar_source(source, "r:bz2", display_path, depth, budget)
        elif kind == "tar.xz":
            self.scan_tar_source(source, "r:xz", display_path, depth, budget)
        elif kind in ("gz", "bz2", "xz"):
            self.scan_single_compressed_source(
                source, kind, display_path, depth, budget, from_magic_only=from_magic_only
            )
        else:
            raise ScanError(f"Unexpected archive kind: {kind}")

    def _dispatch_member_stream(
        self,
        stream: BinaryIO,
        inner_name: str,
        entry_loc: str,
        kind: Optional[str],
        depth: int,
        budget: DecompressionBudget,
    ) -> None:
        from_magic_only = False
        active_stream: BinaryIO = stream
        if kind is None:
            header = stream.read(HEADER_PEEK_SIZE)
            if not header:
                return
            active_stream = _PrefixedStream(header, stream)  # type: ignore[assignment]
            magic_kind = detect_magic_kind(header)
            if magic_kind is not None:
                kind = magic_kind
                from_magic_only = True

        if kind in ("zip", "tar", "tar.gz", "tar.bz2", "tar.xz", "gz", "bz2", "xz"):
            if depth >= MAX_NESTING_DEPTH:
                self.add_partial(entry_loc)
                self.scan_stream(active_stream, entry_loc, budget=budget, scan_utf16=False)
                return
            spool = self._copy_to_spool(active_stream, entry_loc, budget)
            try:
                self._run_archive_kind(
                    spool, kind, entry_loc, depth + 1, budget, from_magic_only=from_magic_only
                )
            except DecompressionLimitError:
                raise
            except ScanError:
                if not from_magic_only:
                    raise
                self.add_partial(entry_loc)
                spool.seek(0)
                self.scan_stream(spool, entry_loc, budget=None, scan_utf16=False)
            finally:
                spool.close()
        elif kind in ("raw_partial", "dmg", "pkg"):
            self.add_partial(entry_loc)
            self.scan_stream(active_stream, entry_loc, budget=budget, scan_utf16=True)
        elif kind == "unsupported_partial":
            self.add_partial(entry_loc)
            self.scan_stream(active_stream, entry_loc, budget=budget, scan_utf16=False)
        else:
            self.scan_stream(active_stream, entry_loc, budget=budget, scan_utf16=False)

    def _scan_dmg_macos(self, file_path: Path, display_path: str, depth: int, budget: DecompressionBudget) -> None:
        mount_dir = tempfile.mkdtemp(prefix="release_scan_dmg_")
        attached = False
        try:
            proc = subprocess.run(
                [
                    "hdiutil",
                    "attach",
                    "-readonly",
                    "-nobrowse",
                    "-noautoopen",
                    "-mountpoint",
                    mount_dir,
                    str(file_path),
                ],
                stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                check=False,
            )
            if proc.returncode != 0:
                err_msg = proc.stderr.decode("utf-8", errors="replace").strip()
                raise ScanError(f"Failed to attach dmg {display_path}: {err_msg or 'hdiutil error'}")
            attached = True
            self._scan_extracted_tree(Path(mount_dir), display_path, depth, budget, count_budget=True)
        finally:
            if attached:
                detach = subprocess.run(
                    ["hdiutil", "detach", mount_dir],
                    stdin=subprocess.DEVNULL,
                    stdout=subprocess.PIPE,
                    stderr=subprocess.PIPE,
                    check=False,
                )
                if detach.returncode != 0:
                    detach = subprocess.run(
                        ["hdiutil", "detach", "-force", mount_dir],
                        stdin=subprocess.DEVNULL,
                        stdout=subprocess.PIPE,
                        stderr=subprocess.PIPE,
                        check=False,
                    )
                if detach.returncode == 0:
                    try:
                        os.rmdir(mount_dir)
                    except OSError:
                        pass
            else:
                try:
                    os.rmdir(mount_dir)
                except OSError:
                    pass

    def _scan_pkg_macos(self, file_path: Path, display_path: str, depth: int, budget: DecompressionBudget) -> None:
        tmp_dir = tempfile.mkdtemp(prefix="release_scan_pkg_")
        expand_dir = Path(tmp_dir) / "expanded"
        try:
            proc = subprocess.run(
                ["pkgutil", "--expand-full", str(file_path), str(expand_dir)],
                stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                check=False,
            )
            if proc.returncode != 0:
                err_msg = proc.stderr.decode("utf-8", errors="replace").strip()
                raise ScanError(f"Failed to expand pkg {display_path}: {err_msg or 'pkgutil error'}")
            self._scan_extracted_tree(expand_dir, display_path, depth, budget, count_budget=True)
        finally:
            shutil.rmtree(tmp_dir, ignore_errors=True)

    def _scan_extracted_tree(
        self,
        root_dir: Path,
        prefix_display: str,
        depth: int,
        budget: DecompressionBudget,
        count_budget: bool,
    ) -> None:
        for dirpath, dirnames, filenames in os.walk(root_dir, followlinks=False):
            dirnames.sort()
            filenames.sort()
            for fname in filenames:
                fpath = Path(dirpath) / fname
                if fpath.is_symlink() or not fpath.is_file():
                    continue
                rel = fpath.relative_to(root_dir).as_posix()
                disp = f"{prefix_display}!{rel}"
                if count_budget:
                    try:
                        budget.consume(fpath.stat().st_size, disp)
                    except OSError as exc:
                        raise ScanError(f"Cannot stat {disp}: {exc}") from exc
                self.check_sensitive_name(rel, disp)
                self._scan_file_impl(fpath, disp, depth + 1, budget, check_name=False)

    def _scan_file_impl(
        self,
        file_path: Path,
        display_path: str,
        depth: int,
        budget: DecompressionBudget,
        check_name: bool = True,
    ) -> None:
        if check_name:
            self.check_sensitive_name(file_path.name, display_path)

        kind = archive_kind(str(file_path))
        from_magic_only = False
        if kind is None:
            header = _read_file_header(file_path)
            magic_kind = detect_magic_kind(header)
            if magic_kind is not None:
                kind = magic_kind
                from_magic_only = True

        is_macos = sys.platform == "darwin"

        if kind in ("zip", "tar", "tar.gz", "tar.bz2", "tar.xz", "gz", "bz2", "xz"):
            if depth >= MAX_NESTING_DEPTH:
                self.add_partial(display_path)
                with file_path.open("rb") as fh:
                    self.scan_stream(fh, display_path, scan_utf16=False)
                return
            try:
                self._run_archive_kind(
                    str(file_path), kind, display_path, depth + 1, budget, from_magic_only=from_magic_only
                )
            except DecompressionLimitError:
                raise
            except ScanError:
                if not from_magic_only:
                    raise
                self.add_partial(display_path)
                with file_path.open("rb") as fh:
                    self.scan_stream(fh, display_path, scan_utf16=False)
        elif kind == "dmg":
            if is_macos and shutil.which("hdiutil"):
                self._scan_dmg_macos(file_path, display_path, depth, budget)
            else:
                self.add_partial(display_path)
                with file_path.open("rb") as fh:
                    self.scan_stream(fh, display_path, scan_utf16=True)
        elif kind == "pkg":
            if is_macos and shutil.which("pkgutil"):
                self._scan_pkg_macos(file_path, display_path, depth, budget)
            else:
                self.add_partial(display_path)
                with file_path.open("rb") as fh:
                    self.scan_stream(fh, display_path, scan_utf16=True)
        elif kind == "raw_partial":
            self.add_partial(display_path)
            with file_path.open("rb") as fh:
                self.scan_stream(fh, display_path, scan_utf16=True)
        elif kind == "unsupported_partial":
            self.add_partial(display_path)
            with file_path.open("rb") as fh:
                self.scan_stream(fh, display_path, scan_utf16=False)
        else:
            with file_path.open("rb") as fh:
                self.scan_stream(fh, display_path, scan_utf16=False)

    def scan_target(self, target_str: str) -> None:
        target = Path(target_str)
        if not target.exists():
            self.errors.append(f"Target does not exist: {target_str}")
            return

        if target.is_dir():
            for dirpath, dirnames, filenames in os.walk(target, followlinks=False):
                dirnames.sort()
                filenames.sort()
                for fname in filenames:
                    fpath = Path(dirpath) / fname
                    if fpath.is_symlink() or not fpath.is_file():
                        continue
                    budget = DecompressionBudget()
                    try:
                        self._scan_file_impl(fpath, str(fpath), 0, budget)
                    except ScanError as exc:
                        self.errors.append(str(exc))
                    except OSError as exc:
                        self.errors.append(f"Cannot read {fpath}: {exc}")
        elif target.is_file():
            budget = DecompressionBudget()
            try:
                self._scan_file_impl(target, str(target), 0, budget)
            except ScanError as exc:
                self.errors.append(str(exc))
            except OSError as exc:
                self.errors.append(f"Cannot read {target}: {exc}")
        else:
            self.errors.append(f"Unsupported target type: {target_str}")

    def report_and_exit_code(self) -> int:
        for p in self.partials:
            print(f"PARTIAL {p}")

        for f in self.block_findings:
            print(f"BLOCK {f.kind} {f.location} {f.fp8}")

        warn_total = 0
        for kind in sorted(self.warn_findings.keys()):
            items = self.warn_findings[kind]
            warn_total += len(items)
            print(f"WARN {kind} count={len(items)}")
            for f in items[:MAX_WARN_LOCATIONS]:
                print(f"WARN {f.kind} {f.location} {f.fp8}")

        for err in self.errors:
            print(f"ERROR {err}", file=sys.stderr)

        if self.errors:
            exit_code = 2
        elif self.block_findings:
            exit_code = 1
        else:
            exit_code = 0

        print(
            f"SUMMARY files={self.files_scanned} block={len(self.block_findings)} "
            f"warn={warn_total} partial={len(self.partials)} "
            f"errors={len(self.errors)} allowlisted={self.allowlisted} exit={exit_code}"
        )
        return exit_code


def load_allowlist(allow_path: Path) -> Set[str]:
    if not allow_path.exists():
        return set()
    entries: Set[str] = set()
    for idx, raw_line in enumerate(allow_path.read_text(encoding="utf-8").splitlines(), start=1):
        line = raw_line.strip()
        if not line or line.startswith("#"):
            continue
        parts = line.split(None, 1)
        if len(parts) < 2 or not parts[1].strip():
            raise ScanError(f"Invalid allowlist entry at {allow_path}:{idx} (expected '<sha256> <reason>')")
        digest = parts[0].lower()
        if not re.fullmatch(r"[0-9a-f]{64}", digest):
            raise ScanError(f"Invalid SHA-256 fingerprint at {allow_path}:{idx} (must be 64 hex chars)")
        entries.add(digest)
    return entries


def main(argv: Optional[List[str]] = None) -> int:
    args = sys.argv[1:] if argv is None else argv
    if not args:
        print("Usage: python3 scripts/release_scan.py FILE_OR_DIR...", file=sys.stderr)
        return 2

    allow_path = Path(__file__).resolve().parent / "release_scan_allow.txt"
    try:
        allowlist = load_allowlist(allow_path)
    except (ScanError, OSError, UnicodeDecodeError) as exc:
        print(f"ERROR {exc}", file=sys.stderr)
        return 2

    scanner = Scanner(allowlist=allowlist)
    for target in args:
        scanner.scan_target(target)
    return scanner.report_and_exit_code()


if __name__ == "__main__":
    sys.exit(main())
