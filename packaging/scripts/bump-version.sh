#!/usr/bin/env bash
# Bump the Islet workspace version.
#
# Usage:
#   ./packaging/scripts/bump-version.sh <version>
#
# Examples:
#   ./packaging/scripts/bump-version.sh 0.2.0
#   ./packaging/scripts/bump-version.sh v0.2.0
#
# Updates [workspace.package].version in Cargo.toml and keeps the matching
# workspace package versions in Cargo.lock in sync.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
CARGO_TOML="$ROOT/Cargo.toml"
CARGO_LOCK="$ROOT/Cargo.lock"

usage() {
    sed -n '3,12p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
}

if [[ "${1:-}" == "-h" || "${1:-}" == "--help" ]]; then
    usage
    exit 0
fi

if [[ $# -ne 1 ]]; then
    usage >&2
    echo "error: expected exactly one version argument" >&2
    exit 1
fi

if [[ ! -f "$CARGO_TOML" ]]; then
    echo "error: Cargo.toml not found at $CARGO_TOML" >&2
    exit 1
fi

if ! command -v python3 >/dev/null 2>&1; then
    echo "error: python3 is required" >&2
    exit 1
fi

NEW_VERSION="${1#v}"
if [[ ! "$NEW_VERSION" =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-[0-9A-Za-z.-]+)?(\+[0-9A-Za-z.-]+)?$ ]]; then
    echo "error: invalid version '$1' (expected SemVer like 0.2.0)" >&2
    exit 1
fi

python3 - "$CARGO_TOML" "$CARGO_LOCK" "$NEW_VERSION" <<'PY'
from __future__ import annotations

import os
import re
import sys
import tempfile
from pathlib import Path

toml_path = Path(sys.argv[1])
lock_path = Path(sys.argv[2])
new_version = sys.argv[3]


def write_atomic(path: Path, text: str) -> None:
    fd, tmp_name = tempfile.mkstemp(prefix=path.name + ".", dir=path.parent)
    tmp_path = Path(tmp_name)
    try:
        with os.fdopen(fd, "w", encoding="utf-8", newline="") as handle:
            handle.write(text)
        os.replace(tmp_path, path)
    finally:
        if tmp_path.exists():
            tmp_path.unlink()


def package_name(cargo_toml: Path) -> str | None:
    text = cargo_toml.read_text(encoding="utf-8")
    in_package = False
    for line in text.splitlines():
        stripped = line.strip()
        if stripped.startswith("[") and not stripped.startswith("[["):
            in_package = stripped == "[package]"
            continue
        if in_package:
            match = re.match(r'^name\s*=\s*"([^"]+)"', stripped)
            if match:
                return match.group(1)
    return None


toml_text = toml_path.read_text(encoding="utf-8")
lines = toml_text.splitlines(keepends=True)
old_version: str | None = None
in_workspace_package = False
version_index: int | None = None

for index, line in enumerate(lines):
    stripped = line.strip()
    if stripped.startswith("[") and not stripped.startswith("[["):
        in_workspace_package = stripped == "[workspace.package]"
        continue
    if in_workspace_package:
        match = re.match(r'^(\s*version\s*=\s*")([^"]*)(".*)$', line.rstrip("\n"))
        if match:
            old_version = match.group(2)
            version_index = index
            break

if old_version is None or version_index is None:
    print("error: [workspace.package].version not found in Cargo.toml", file=sys.stderr)
    sys.exit(1)

if old_version == new_version:
    print(f"Version is already {new_version}; nothing to do.")
    sys.exit(0)

line = lines[version_index]
lines[version_index] = re.sub(
    r'^(\s*version\s*=\s*")[^"]*(")',
    rf'\g<1>{new_version}\g<2>',
    line,
    count=1,
)
write_atomic(toml_path, "".join(lines))

# Keep workspace crates' own package entries in Cargo.lock aligned, so locked
# builds continue to work immediately after the bump.
if lock_path.is_file():
    workspace_section = re.search(
        r'(?ms)^\[workspace\]\s*$.*?^members\s*=\s*\[(.*?)^\]',
        toml_text,
    )
    members: set[str] = set()
    if workspace_section:
        for member in re.findall(r'"([^"]+)"', workspace_section.group(1)):
            name = package_name(toml_path.parent / member / "Cargo.toml")
            if name:
                members.add(name)

    if members:
        lock_text = lock_path.read_text(encoding="utf-8")
        lock_lines = lock_text.splitlines(keepends=True)
        in_package_block = False
        current_name: str | None = None
        changed = False
        for index, line in enumerate(lock_lines):
            stripped = line.strip()
            if stripped == "[[package]]":
                in_package_block = True
                current_name = None
                continue
            if stripped.startswith("[") and stripped != "[[package]]":
                in_package_block = False
                current_name = None
                continue
            if not in_package_block:
                continue
            name_match = re.match(r'^name\s*=\s*"([^"]+)"', stripped)
            if name_match:
                current_name = name_match.group(1)
                continue
            if current_name in members and stripped == f'version = "{old_version}"':
                lock_lines[index] = line.replace(old_version, new_version, 1)
                changed = True
        if changed:
            write_atomic(lock_path, "".join(lock_lines))

print(f"Bumped version: {old_version} -> {new_version}")
PY
