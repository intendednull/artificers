#!/usr/bin/env bash
# Every staged file is readable by any user, from a build written with private modes (issue #10).
set -euo pipefail
cd "$(dirname "$0")/.."
umask 077
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fail() { echo "stage files: $*" >&2; exit 1; }

mkdir -p "$tmp/web/music" "$tmp/stage/dist"
echo page > "$tmp/web/index.html"
echo '[]' > "$tmp/web/music/manifest.json"
echo relay > "$tmp/relay"
echo old > "$tmp/stage/dist/left-over"
chmod 0600 "$tmp/relay" "$tmp/web/index.html"
chmod 0400 "$tmp/web/music/manifest.json"
STRIP=true scripts/stage-files.sh "$tmp/relay" "$tmp/web" "$tmp/stage"

mode() { stat -c %a "$tmp/stage/$1"; }
[[ $(mode .) == 755 && $(mode dist) == 755 && $(mode dist/music) == 755 ]] || fail "a directory is closed"
[[ $(mode relay) == 755 ]] || fail "the relay is $(mode relay)"
[[ $(mode dist/index.html) == 644 ]] || fail "the page is $(mode dist/index.html)"
[[ $(mode dist/music/manifest.json) == 644 ]] || fail "the music list is $(mode dist/music/manifest.json)"
[[ ! -e $tmp/stage/dist/left-over ]] || fail "an old file stayed"
cmp -s "$tmp/web/music/manifest.json" "$tmp/stage/dist/music/manifest.json" || fail "a file changed"
[[ $(stat -c %a "$tmp/web/music") == 700 ]] || fail "the build itself was changed"
if STRIP=true scripts/stage-files.sh "$tmp/relay" "$tmp/none" "$tmp/stage" 2>/dev/null; then
  fail "a missing web build was accepted"
fi
[[ -f $tmp/stage/relay ]] || fail "a failed run removed the old stage"
echo "stage files: ok"
