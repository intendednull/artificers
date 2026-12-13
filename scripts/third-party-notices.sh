#!/usr/bin/env bash
# Generates THIRD-PARTY-NOTICES.txt from Cargo.lock via `cargo metadata --locked` (AGENTS rule 10,
# native-spec §7). Requires `cargo` and `jq`.
#
#   scripts/third-party-notices.sh [output-path]
set -euo pipefail
cd "$(dirname "$0")/.."

out=${1:-THIRD-PARTY-NOTICES.txt}
mkdir -p "$(dirname "$out")"

{
  cat <<'HEADER'
Runebreak — Third-Party Software Notices
========================================

Runebreak itself is dual-licensed under the MIT License and the Apache License,
Version 2.0 (see LICENSE-MIT and LICENSE-APACHE).

This release binary includes third-party crates resolved from Cargo.lock:

HEADER

  cargo metadata --format-version 1 --locked \
    | jq -r '
        [.packages[] | select(.source != null)]
        | sort_by(.name, .version)
        | .[]
        | "\(.name) \(.version) — \(.license // .license_file // "see repository")"
          + (if .repository then " (\(.repository))" else "" end)
      '
} > "$out"
