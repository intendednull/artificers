#!/usr/bin/env bash
# Generates the full canonical THIRD_PARTY_NOTICES.md via scripts/license-audit.sh --generate
# (all Cargo.lock crates resolved with --all-features, plus bundled OFL-1.1 fonts and
# ACE-Music-V1-Flash soundtrack notices; AGENTS rule 10, native-spec §7).
#
# Normalizes line endings to LF so Windows Git Bash (where jq.exe emits CRLF) produces
# output byte-for-byte identical to Linux and macOS.
#
#   scripts/third-party-notices.sh [output-path]
set -euo pipefail

repo_root=$(cd "$(dirname "$0")/.." && pwd)
out=${1:-"${repo_root}/THIRD_PARTY_NOTICES.md"}

# Resolve relative output paths against the caller's working directory before delegating.
if [[ "$out" != /* && "$out" != [A-Za-z]:/* && "$out" != [A-Za-z]:\\* ]]; then
  out="${PWD}/${out}"
fi

mkdir -p "$(dirname "$out")"

tmp=$(mktemp)
trap 'rm -f "$tmp"' EXIT

bash "${repo_root}/scripts/license-audit.sh" --generate | tr -d '\r' > "$tmp"

if [[ ! -s "$tmp" ]]; then
  echo "third-party-notices: FAIL: generated empty notices output" >&2
  exit 1
fi

chmod 0644 "$tmp"
mv "$tmp" "$out"
