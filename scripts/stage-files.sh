#!/usr/bin/env bash
# Copies the relay and the web build into the deploy stage, readable by the image's `nonroot` user
# whatever the modes in the working tree or the umask (issue #10: music/ was 0700 and gave 404s).
#
#   scripts/stage-files.sh RELAY WEB_DIR STAGE_DIR
#
# Replaces STAGE_DIR. `STRIP=true` copies the relay as it is (for scripts/test-stage-files.sh).
set -euo pipefail
relay=${1:?relay binary} web=${2:?web build} stage=${3:?stage directory}
[[ -f $relay && -f $web/index.html ]] || { echo "stage: no relay at $relay or no web build in $web" >&2; exit 1; }

rm -rf "$stage"
mkdir -p "$stage"
if [[ ${STRIP:-} == true ]]; then cp "$relay" "$stage/relay"; else strip -o "$stage/relay" "$relay"; fi
cp -r "$web" "$stage/dist"
chmod -R u+rwX,go+rX "$stage"
chmod a+rx "$stage/relay"

unreadable=$(find "$stage" \( ! -perm -a+r -o -type d ! -perm -a+x \) -print)
if [[ -n $unreadable || ! -x $stage/relay ]]; then
  echo "stage: not readable by every user:" "$unreadable" >&2; exit 1
fi
