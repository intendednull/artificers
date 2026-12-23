#!/usr/bin/env bash
# Reproducible, zero-new-dependency third-party license inventory and Rule 10
# publishability auditor for Artificers (AGENTS.md Rule 10, native-spec.md §7).
#
# Dependencies: cargo, jq, git, diff, awk, grep (all available in `nix develop .#headless`).
#
# Usage:
#   scripts/license-audit.sh --check
#   scripts/license-audit.sh --generate > THIRD_PARTY_NOTICES.md
#   scripts/license-audit.sh --summary
#   scripts/license-audit.sh --hygiene-report
set -euo pipefail

export LC_ALL=C
cd "$(dirname "$0")/.."

usage() {
  cat <<'EOF'
Usage: scripts/license-audit.sh [--check | --generate | --summary | --hygiene-report]

Modes:
  --check           Verify all Cargo.lock crate licenses, bundled asset provenance,
                    THIRD_PARTY_NOTICES.md drift, and strict Rule 10 repo hygiene.
  --generate        Print deterministic sorted Markdown for THIRD_PARTY_NOTICES.md.
  --summary         Print SPDX license expression breakdown and notable crates.
  --hygiene-report  Print full itemized Rule 10 hygiene report (strict + legacy advisory).
  -h, --help        Show this help text.
EOF
}

MODE="--check"
if [[ $# -gt 1 ]]; then
  usage >&2
  exit 2
elif [[ $# -eq 1 ]]; then
  case "$1" in
    --check|--generate|--summary|--hygiene-report) MODE="$1" ;;
    -h|--help) usage; exit 0 ;;
    *) echo "license-audit: unknown argument: $1" >&2; usage >&2; exit 2 ;;
  esac
fi

for cmd in cargo jq git diff awk grep; do
  if ! command -v "$cmd" >/dev/null 2>&1; then
    echo "license-audit: required command not found: $cmd" >&2
    exit 1
  fi
done

# Shared jq library: SPDX 2.3 Boolean expression parser & license policy evaluator.
# Handles legacy Cargo `/` (= OR), `WITH` exceptions, `AND`, `OR`, and parentheses `(...)`
# with standard SPDX precedence: WITH > AND > OR.
read -r -d '' JQ_SPDX_LIB <<'JQ' || true
def permissive_allowlist: {
  "MIT": true,
  "MIT-0": true,
  "Apache-2.0": true,
  "Apache-2.0 WITH LLVM-exception": true,
  "BSD-2-Clause": true,
  "BSD-3-Clause": true,
  "0BSD": true,
  "ISC": true,
  "Zlib": true,
  "Unicode-3.0": true,
  "Unicode-DFS-2016": true,
  "CC0-1.0": true,
  "Unlicense": true,
  "BSL-1.0": true,
  "CDLA-Permissive-2.0": true
};

def weak_copyleft_allowlist: {
  "MPL-2.0": true
};

def spdx_tokenize:
  gsub("/"; " OR ")
  | gsub("\\("; " ( ")
  | gsub("\\)"; " ) ")
  | [splits("\\s+") | select(length > 0)]
  | reduce .[] as $tok ({out: [], pending_with: false};
      if .pending_with then
        if ($tok == "(" or $tok == ")" or $tok == "AND" or $tok == "OR" or $tok == "WITH") then
          .out += ["__SYNTAX_ERR__"] | .pending_with = false
        else
          .out[-1] = (.out[-1] + " WITH " + $tok) | .pending_with = false
        end
      elif $tok == "WITH" then
        if (.out | length) == 0
           or (.out[-1] == "(" or .out[-1] == ")" or .out[-1] == "AND" or .out[-1] == "OR") then
          .out += ["__SYNTAX_ERR__"]
        else
          .pending_with = true
        end
      else
        .out += [$tok]
      end
    )
  | if .pending_with then ["__SYNTAX_ERR__"] else .out end;

def spdx_eval($allowed):
  if . == null or (type != "string") or (length == 0) then
    false
  else
    spdx_tokenize as $toks
    | ($toks | length) as $len
    | def parse_or($pos):
        def parse_and($p):
          def parse_atom($q):
            if $q >= $len then {ok: false, val: false, pos: $q}
            elif $toks[$q] == "(" then
              parse_or($q + 1) as $inner
              | if ($inner.ok | not) or $inner.pos >= $len or $toks[$inner.pos] != ")" then
                  {ok: false, val: false, pos: $inner.pos}
                else
                  {ok: true, val: $inner.val, pos: ($inner.pos + 1)}
                end
            elif ($toks[$q] == ")" or $toks[$q] == "AND" or $toks[$q] == "OR" or $toks[$q] == "WITH" or $toks[$q] == "__SYNTAX_ERR__") then
              {ok: false, val: false, pos: $q}
            else
              {ok: true, val: ($allowed[$toks[$q]] == true), pos: ($q + 1)}
            end;
          parse_atom($p) as $first
          | if ($first.ok | not) then $first
            else
              def loop($acc):
                if $acc.pos < $len and $toks[$acc.pos] == "AND" then
                  parse_atom($acc.pos + 1) as $rhs
                  | if ($rhs.ok | not) then $rhs
                    else loop({ok: true, val: ($acc.val and $rhs.val), pos: $rhs.pos})
                    end
                else $acc end;
              loop($first)
            end;
        parse_and($pos) as $first
        | if ($first.ok | not) then $first
          else
            def loop($acc):
              if $acc.pos < $len and $toks[$acc.pos] == "OR" then
                parse_and($acc.pos + 1) as $rhs
                | if ($rhs.ok | not) then $rhs
                  else loop({ok: true, val: ($acc.val or $rhs.val), pos: $rhs.pos})
                  end
              else $acc end;
            loop($first)
          end;
      parse_or(0) as $res
      | $res.ok and ($res.pos == $len) and $res.val
  end;

def has_copyleft_token:
  if . == null or (type != "string") then false
  else
    spdx_tokenize
    | any(test("^(A?L?GPL|MPL|EPL|CDDL|EUPL|SSPL|CC-BY-SA)"))
  end;

def classify_crate:
  .license as $lic
  | ($lic | spdx_eval(permissive_allowlist)) as $perm
  | ($lic | spdx_eval(permissive_allowlist + weak_copyleft_allowlist)) as $with_mpl
  | if $perm then
      if ($lic | has_copyleft_token) then "permissive_disjunctive_copyleft"
      else "permissive"
      end
    elif $with_mpl then "weak_copyleft_mpl"
    elif ($lic == null or $lic == "") then "missing"
    else "forbidden"
    end;
JQ

# Load cargo metadata once (all workspace features so every Cargo.lock package is audited).
load_metadata() {
  cargo metadata --format-version 1 --locked --all-features
}

generate_notices() {
  local meta="$1"
  local crate_count bevy_text_ver music_count music_model music_decided

  crate_count=$(jq '[.packages[] | select(.source != null)] | length' <<<"$meta")
  bevy_text_ver=$(jq -r '[.packages[] | select(.name == "bevy_text")][0].version // "unknown"' <<<"$meta")
  music_count=$(jq '[.slots[][] | select(.source == null)] | length' web/music/manifest.json)
  music_model=$(jq -r '.model' web/music/manifest.json)
  music_decided=$(jq -r '.decided' web/music/manifest.json)

  cat <<'EOF'
# Third-Party Notices — Artificers

> Generated deterministically by `scripts/license-audit.sh --generate`. Do not edit by hand;
> verify with `scripts/license-audit.sh --check`.

## 1. Project License

Artificers source code and the first-party assets listed in Section 2.3 are dual-licensed under either of:

- **MIT License** ([`LICENSE-MIT`](LICENSE-MIT))
- **Apache License, Version 2.0** ([`LICENSE-APACHE`](LICENSE-APACHE))

at your option (`MIT OR Apache-2.0`).

Third-party bundled assets (Section 2) and Rust crate dependencies (Section 3) remain under their
respective licenses listed below.

## 2. Bundled Assets & Provenance

### 2.1 Fonts

All bundled and embedded fonts are licensed under the **SIL Open Font License 1.1 (`OFL-1.1`)**,
not the project code license above.

| Font | File / Embedding | License | License Text | Upstream & Copyright |
| :--- | :--- | :--- | :--- | :--- |
| **Jacquard 12** | `content/fonts/Jacquard12-Regular.ttf` (embedded via `crates/client/src/fonts.rs`) | `OFL-1.1` | [`content/fonts/Jacquard12-OFL.txt`](content/fonts/Jacquard12-OFL.txt) | Copyright 2023 The Soft Type Project Authors (`https://github.com/scfried/soft-type-jacquard`, via `https://github.com/google/fonts`) |
| **Pixelify Sans** | `content/fonts/PixelifySans-Variable.ttf` (embedded via `crates/client/src/fonts.rs`) | `OFL-1.1` | [`content/fonts/PixelifySans-OFL.txt`](content/fonts/PixelifySans-OFL.txt) | Copyright 2021 The Pixelify Sans Project Authors (`https://github.com/eifetx/Pixelify-Sans`, via `https://github.com/google/fonts`) |
EOF

  printf '| **Fira Mono Medium (subset)** | `FiraMono-subset.ttf` (embedded via `bevy_text` `%s` `default_font` feature) | `OFL-1.1` | `https://scripts.sil.org/OFL` | Digitized data copyright 2012–2015 The Mozilla Foundation and Telefonica S.A.; Carrois Corporate GbR & Edenspiekermann AG (`http://www.carrois.com`) |\n' "$bevy_text_ver"

  cat <<EOF

### 2.2 Streamed Soundtrack (\`web/music/\`)

- **Original Artificers score:** An Artificers co-developer composed the original Ogg Opus tracks listed below and authorized their use in the game and distribution with Artificers, including its public source repository.
- **Source model for the remaining tracks:** **${music_model}** (\`ace_music_v1_flash\`, Q8_0 GGUF) by [ACE Music](https://acemusic.ai) (TimeDomain, Inc.); curated ${music_decided} (${music_count} tracks mastered to AAC-LC \`.m4a\`, ~-18 LUFS).
- **Model license:** **ACE Music v1 Flash Community License Agreement**, Copyright © 2026 TimeDomain, Inc. All Rights Reserved (\`https://huggingface.co/ACE-Music/ACE-Music-V1-Flash/blob/main/LICENSE\`).
- **ACE distribution scope:** Only pre-rendered audio \`Outputs\` (no model weights / \`Licensed Works\`).
- **Output terms (Sections 1.5, 5.1, 5.3, 6.2 & Exhibit A):**
  - Per Section 1.5, \`Outputs\` are not Model Derivatives.
  - Per Section 6.2, TimeDomain, Inc. claims no rights in \`Outputs\`.
  - Per Section 5.3, **you must not use these audio Outputs to train, distill, or otherwise improve any other artificial intelligence model** (other than ACE Music v1 Flash and its Model Derivatives; training a model solely to detect AI-generated audio, verify watermarks/provenance signals, or prevent spoofing is permitted).
  - Per Section 5.1 and Exhibit A, use of these Outputs remains subject to the ACE Music v1 Flash Acceptable Use Policy.
- **Full per-track provenance & prompts:** See [\`web/music/CREDITS.md\`](web/music/CREDITS.md) and [\`web/music/manifest.json\`](web/music/manifest.json).

| Slot | File | Duration (s) | Seed | Source |
| :--- | :--- | ---: | ---: | :--- |
EOF

  jq -r '
    .model as $model
    | .slots
    | to_entries
    | sort_by(.key)
    | .[]
    | .key as $slot
    | (.value | map(. as $t | ($t.layers // [{audio: $t.audio}])[] | $t + {audio: .audio}) | sort_by(.audio) | .[])
    | "| `\($slot)` | `web/music/\(.audio)` | \(.duration_s) | \(.seed // "-") | \(.source // $model) |"
  ' web/music/manifest.json

  cat <<EOF

### 2.3 First-Party Assets (Project License: \`MIT OR Apache-2.0\`)

The following bundled assets are original first-party works authored for Artificers and covered by
the project license (\`MIT OR Apache-2.0\`):

- \`content/levels/*.png\` — first-party arena material-palette maps (starter and terrain arenas).
- \`crates/client/assets/sluice.png\` and, for the web, the same pixels in \`web/assets/sluice-5acb00b4ce58ac7c.webp\` — original Sleeping Sluice scenery generated with OpenAI Image Generation from the first-party Lab artwork. MIT OR Apache-2.0.
- \`web/favicon.svg\`, \`web/favicon.ico\` — first-party favicon (rune glyph in the Runic Artifice palette), hand-written SVG by Gemini 4 Neon; the ICO is rasterized from it.
- Procedural pixel bitmaps (UI glyphs, icons, artificer/wizard sprites) generated at runtime in \`crates/client\`.
- Procedural audio synthesis patches (\`content/audio.ron\`, \`crates/audio\`, \`crates/client/src/audio.js\`).
- Element sound clips (\`web/sfx/*.opus\`, \`crates/client/assets/sfx/*.ogg\`) — original procedural sounds that OpenAI ChatGPT made for Artificers, without samples or recordings. See [\`web/sfx/CREDITS.md\`](web/sfx/CREDITS.md).
- Shaders (\`crates/client/src/{blur,light,post,world}.wesl\`).

No third-party images, icons, or sound-effect sample packs are bundled.

## 3. Rust Crates (\`Cargo.lock\`)

Complete inventory of all **${crate_count}** third-party Rust crates resolved from \`Cargo.lock\`
(\`cargo metadata --format-version 1 --locked --all-features\`), sorted alphabetically by crate name
and version.

| Crate | Version | License (SPDX) | Repository |
| :--- | :--- | :--- | :--- |
EOF

  jq -r '
    [.packages[] | select(.source != null)]
    | sort_by(.name, .version)
    | .[]
    | (.license // .license_file // "UNKNOWN" | gsub("\\|"; "\\|")) as $lic
    | (.repository // .homepage // ("https://crates.io/crates/" + .name) | gsub("\\|"; "\\|")) as $repo
    | "| `\(.name)` | `\(.version)` | `\($lic)` | \($repo) |"
  ' <<<"$meta"
}

check_licenses() {
  local meta="$1"
  local lock_count meta_count
  lock_count=$(grep -c '^source = ' Cargo.lock)
  meta_count=$(jq '[.packages[] | select(.source != null)] | length' <<<"$meta")

  if [[ "$meta_count" -ne "$lock_count" ]]; then
    echo "license-audit: FAIL: cargo metadata (--all-features) resolved $meta_count external crates, but Cargo.lock has $lock_count" >&2
    return 1
  fi

  local report
  report=$(jq -r "$JQ_SPDX_LIB"'
    [.packages[] | select(.source != null) | . + {audit_class: classify_crate}]
    | {
        total: length,
        permissive: ([.[] | select(.audit_class == "permissive")] | length),
        disjunctive: [.[] | select(.audit_class == "permissive_disjunctive_copyleft") | {name, version, license}],
        weak_mpl: [.[] | select(.audit_class == "weak_copyleft_mpl") | {name, version, license, license_file}],
        missing: [.[] | select(.audit_class == "missing") | {name, version, license_file}],
        forbidden: [.[] | select(.audit_class == "forbidden") | {name, version, license, license_file}]
      }
  ' <<<"$meta")

  local total perm_n disj_n mpl_n miss_n forb_n
  total=$(jq -r '.total' <<<"$report")
  perm_n=$(jq -r '.permissive' <<<"$report")
  disj_n=$(jq -r '.disjunctive | length' <<<"$report")
  mpl_n=$(jq -r '.weak_mpl | length' <<<"$report")
  miss_n=$(jq -r '.missing | length' <<<"$report")
  forb_n=$(jq -r '.forbidden | length' <<<"$report")

  if [[ "$disj_n" -gt 0 ]]; then
    jq -r '.disjunctive[] | "license-audit: INFO: permissive option elected over copyleft alternative: \(.name) \(.version) (\(.license))"' <<<"$report"
  fi

  if [[ "$mpl_n" -gt 0 ]]; then
    jq -r '.weak_mpl[] | "license-audit: WARN: weak-copyleft (MPL-2.0, see native-spec §3.3): \(.name) \(.version) (\(.license))"' <<<"$report" >&2
  fi

  local fail=0
  if [[ "$miss_n" -gt 0 ]]; then
    jq -r '.missing[] | "license-audit: FAIL: missing SPDX license field: \(.name) \(.version) (license_file=\(.license_file // "none"))"' <<<"$report" >&2
    fail=1
  fi

  if [[ "$forb_n" -gt 0 ]]; then
    jq -r '.forbidden[] | "license-audit: FAIL: disallowed or unreviewed license: \(.name) \(.version) (\(.license))"' <<<"$report" >&2
    fail=1
  fi

  if [[ "$fail" -ne 0 ]]; then
    return 1
  fi

  echo "license-audit: crates ok ($total/$lock_count Cargo.lock crates: $perm_n permissive, $disj_n permissive-OR-copyleft, $mpl_n weak-copyleft MPL-2.0 warnings, 0 missing, 0 forbidden)"
}

check_assets() {
  local fail=0

  # 1. Verify every repo-bundled font has a sibling OFL license file.
  while IFS= read -r font; do
    [[ -z "$font" ]] && continue
    case "$font" in
      content/fonts/Jacquard12-Regular.ttf)
        [[ -f content/fonts/Jacquard12-OFL.txt ]] || { echo "license-audit: FAIL: missing content/fonts/Jacquard12-OFL.txt" >&2; fail=1; }
        ;;
      content/fonts/PixelifySans-Variable.ttf)
        [[ -f content/fonts/PixelifySans-OFL.txt ]] || { echo "license-audit: FAIL: missing content/fonts/PixelifySans-OFL.txt" >&2; fail=1; }
        ;;
      *)
        echo "license-audit: FAIL: undocumented font file in repo: $font (add provenance + license text and update scripts/license-audit.sh)" >&2
        fail=1
        ;;
    esac
  done < <(git ls-files '*.ttf' '*.otf' '*.woff' '*.woff2')

  # 2. Verify every tracked music asset is listed in web/music/manifest.json and web/music/CREDITS.md (and vice versa).
  if [[ ! -f web/music/manifest.json || ! -f web/music/CREDITS.md ]]; then
    echo "license-audit: FAIL: missing web/music/manifest.json or web/music/CREDITS.md" >&2
    fail=1
  else
    local tracked_audio manifest_audio
    tracked_audio=$(git ls-files 'web/music/*.m4a' 'web/music/*.opus' 'web/music/*.ogg' 'web/music/*.mp3' 'web/music/*.wav' | sed 's|^web/music/||' | sort)
    manifest_audio=$(jq -r '.slots[][] | (.layers // [.])[] | .audio' web/music/manifest.json | sort)

    if ! diff -u <(printf '%s\n' "$tracked_audio") <(printf '%s\n' "$manifest_audio") >/dev/null; then
      echo "license-audit: FAIL: web/music audio files drift from web/music/manifest.json:" >&2
      diff -u <(printf '%s\n' "$tracked_audio") <(printf '%s\n' "$manifest_audio") >&2 || true
      fail=1
    fi

    while IFS= read -r track; do
      [[ -z "$track" ]] && continue
      if ! grep -Fq "$track" web/music/CREDITS.md; then
        echo "license-audit: FAIL: audio track missing from web/music/CREDITS.md: $track" >&2
        fail=1
      fi
    done <<<"$tracked_audio"
  fi

  # 3. Verify that the element sound clips, the manifest and the credits agree, that each file name has
  # the hash of the file, and that the download is not larger than 900 KB.
  local clip_files clip bytes=0 hash
  clip_files=$(git ls-files 'web/sfx/*.opus' | sed 's|^web/sfx/||' | sort)
  if ! diff -u <(printf '%s\n' "$clip_files") <(jq -r '.clips[].file' web/sfx/manifest.json | sort) >&2; then
    echo "license-audit: FAIL: web/sfx audio files drift from web/sfx/manifest.json" >&2
    fail=1
  fi
  if ! diff -u <(git ls-files 'crates/client/assets/sfx/*.ogg' | sed 's|.*/||' | sort) \
    <(jq -r '.clips | keys[] + ".ogg"' web/sfx/manifest.json | sort) >&2; then
    echo "license-audit: FAIL: crates/client/assets/sfx audio files drift from web/sfx/manifest.json" >&2
    fail=1
  fi
  while IFS= read -r clip; do
    [[ -z "$clip" ]] && continue
    hash=$(sha256sum "web/sfx/$clip" | cut -c1-10)
    bytes=$((bytes + $(wc -c < "web/sfx/$clip")))
    if [[ "$clip" != *"-$hash.opus" ]]; then
      echo "license-audit: FAIL: the hash in the file name is wrong: web/sfx/$clip" >&2
      fail=1
    fi
    if ! grep -Fq "\`$clip\` | \`${clip%-*}.ogg\`" web/sfx/CREDITS.md; then
      echo "license-audit: FAIL: clip missing from web/sfx/CREDITS.md: $clip" >&2
      fail=1
    fi
  done <<<"$clip_files"
  if [[ "$bytes" -gt $((900 * 1024)) ]]; then
    echo "license-audit: FAIL: the web/sfx clips are larger than 900 KB ($bytes bytes)" >&2
    fail=1
  fi

  # 4. Verify no unexpected third-party audio files exist in other directories.
  local extra_audio
  extra_audio=$(git ls-files '*.m4a' '*.opus' '*.ogg' '*.mp3' '*.wav' | grep -vE '^(web/music|web/sfx|crates/client/assets/sfx)/' || true)
  if [[ -n "$extra_audio" ]]; then
    echo "license-audit: FAIL: undocumented audio files outside web/music/, web/sfx/ and crates/client/assets/sfx/:" >&2
    printf '  %s\n' "$extra_audio" >&2
    fail=1
  fi

  if [[ "$fail" -ne 0 ]]; then
    return 1
  fi

  local font_n audio_n
  font_n=$(git ls-files '*.ttf' '*.otf' '*.woff' '*.woff2' | wc -l | tr -d ' ')
  audio_n=$(git ls-files 'web/music/*.m4a' 'web/music/*.opus' 'web/music/*.ogg' 'web/music/*.mp3' 'web/music/*.wav' | wc -l | tr -d ' ')
  echo "license-audit: assets ok ($font_n repo fonts + 1 embedded Bevy FiraMono, $audio_n music tracks and $(wc -l <<<"$clip_files" | tr -d ' ') element sound clips verified against manifest.json & CREDITS.md)"
}

check_notices_drift() {
  local meta="$1"
  if [[ ! -f THIRD_PARTY_NOTICES.md ]]; then
    echo "license-audit: FAIL: THIRD_PARTY_NOTICES.md does not exist; run 'scripts/license-audit.sh --generate > THIRD_PARTY_NOTICES.md'" >&2
    return 1
  fi

  local tmp
  tmp=$(mktemp)
  trap 'rm -f "$tmp"' RETURN
  generate_notices "$meta" > "$tmp"

  if ! diff -u THIRD_PARTY_NOTICES.md "$tmp" >/dev/null; then
    echo "license-audit: FAIL: THIRD_PARTY_NOTICES.md is out of date with Cargo.lock / bundled assets!" >&2
    echo "license-audit: run 'scripts/license-audit.sh --generate > THIRD_PARTY_NOTICES.md' to update." >&2
    diff -u THIRD_PARTY_NOTICES.md "$tmp" | head -n 60 >&2 || true
    return 1
  fi

  echo "license-audit: THIRD_PARTY_NOTICES.md ok (0 drift)"
}

# Only print source locations and hostnames, never entire URL query strings.
other_fly_hosts() {
  git grep -InEio '[a-z0-9-]+[.]fly[.]dev' -- "$@" | grep -viE ':artificers[.]fly[.]dev$' || true
}

# Rule 10 repo hygiene checks.
# Note: character classes like /[h]ome/ prevent this script from matching its own patterns.
run_hygiene() {
  local verbose="${1:-0}"
  local fail=0

  local scan_paths=(crates content web scripts docs deploy .github README.md AGENTS.md)

  # 1. Strict: Zero absolute local paths (/home/<user>, /storage/<path>, /Users/<user>).
  local local_paths
  local_paths=$(git grep -nE '(/[h]ome/[a-zA-Z0-9._-]+|/[s]torage/[a-zA-Z0-9._-]+|/[U]sers/[a-zA-Z0-9._-]+)' -- "${scan_paths[@]}" || true)
  if [[ -n "$local_paths" ]]; then
    echo "license-audit: FAIL (Rule 10): absolute local path(s) found in tracked files:" >&2
    printf '%s\n' "$local_paths" >&2
    fail=1
  elif [[ "$verbose" -eq 1 ]]; then
    echo "[OK] Absolute local paths (/home, /storage, /Users): 0 hits"
  fi

  # 2. Strict: Zero tracked PNGs outside intentional first-party starter maps.
  local bad_pngs
  bad_pngs=$(git ls-files '*.png' '*.PNG' | grep -vxE '(content/levels/[a-z0-9_]+|crates/client/assets/sluice)\.png' || true)
  if [[ -n "$bad_pngs" ]]; then
    echo "license-audit: FAIL (Rule 10): unexpected tracked PNG file(s) outside the documented level and scenery assets:" >&2
    printf '  %s\n' "$bad_pngs" >&2
    fail=1
  elif [[ "$verbose" -eq 1 ]]; then
    echo "[OK] Tracked PNGs outside the documented level and scenery assets: 0 hits"
  fi

  # 3. Strict: Zero private LAN / RFC 1918 / Tailscale CGNAT IPs.
  local priv_ips
  priv_ips=$(git grep -nE '(^|[^0-9.])(10\.[0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3}|172\.(1[6-9]|2[0-9]|3[0-1])\.[0-9]{1,3}\.[0-9]{1,3}|192\.168\.[0-9]{1,3}\.[0-9]{1,3}|100\.(6[4-9]|[7-9][0-9]|1[0-1][0-9]|12[0-7])\.[0-9]{1,3}\.[0-9]{1,3})([^0-9.]|$)' -- "${scan_paths[@]}" || true)
  if [[ -n "$priv_ips" ]]; then
    echo "license-audit: FAIL (Rule 10): private LAN / CGNAT IP address(es) found in tracked files:" >&2
    printf '%s\n' "$priv_ips" >&2
    fail=1
  elif [[ "$verbose" -eq 1 ]]; then
    echo "[OK] Private LAN / CGNAT IPs (10/8, 172.16/12, 192.168/16, 100.64/10): 0 hits"
  fi

  # 4. Release paths must reference only the current app. Match each hostname
  # separately so a correct example cannot hide a stale one on the same line.
  local foreign_hosts
  foreign_hosts=$(other_fly_hosts content web deploy .github scripts)
  if [[ -n "$foreign_hosts" ]]; then
    echo "license-audit: FAIL (Rule 10): unexpected Fly host in release paths:" >&2
    printf '%s\n' "$foreign_hosts" >&2
    fail=1
  elif [[ "$verbose" -eq 1 ]]; then
    echo "[OK] Unexpected Fly hosts in content/web/deploy/.github/scripts: 0 hits"
  fi

  # 5. Test fixtures and historical records can contain earlier hostnames.
  foreign_hosts=$(other_fly_hosts crates docs README.md AGENTS.md ':(exclude)docs/handoff/license-audit.md')
  if [[ -n "$foreign_hosts" ]]; then
    if [[ "$verbose" -eq 1 ]]; then
      echo "[ADVISORY] Other Fly host references in crates and documentation:"
      printf '%s\n' "$foreign_hosts"
    else
      echo "license-audit: NOTE (Rule 10 advisory): other Fly hosts in crates or docs (run --hygiene-report for details)"
    fi
  elif [[ "$verbose" -eq 1 ]]; then
    echo "[OK] Other Fly hosts in crates and docs: 0 hits"
  fi

  # 6. Advisory: Non-RFC-5737 public-looking IPv4 literals (excluding loopback, unspecified, RFC 5737, masks, RFC section numbers).
  local other_ips other_ips_n
  other_ips=$(git grep -nE '(^|[^0-9.])([0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3})([^0-9.]|$)' -- "${scan_paths[@]}" ':(exclude)docs/handoff/license-audit.md' ':(exclude)scripts/license-audit.sh' \
    | grep -vE '(^|[^0-9.])(127\.0\.0\.1|0\.0\.0\.0|192\.0\.2\.[0-9]{1,3}|198\.51\.100\.[0-9]{1,3}|203\.0\.113\.[0-9]{1,3}|255\.255\.255\.[0-9]{1,3}|1\.0\.0\.0|5\.1\.2\.1)([^0-9.]|$)' || true)
  if [[ -n "$other_ips" ]]; then
    other_ips_n=$(printf '%s\n' "$other_ips" | wc -l | tr -d ' ')
    if [[ "$verbose" -eq 1 ]]; then
      echo ""
      echo "[ADVISORY] Non-RFC-5737 IPv4 literals ($other_ips_n hits):"
      printf '%s\n' "$other_ips"
    else
      echo "license-audit: NOTE (Rule 10 advisory): $other_ips_n non-RFC-5737 IPv4 literal(s) in historical docs/comments (run --hygiene-report for details)"
    fi
  elif [[ "$verbose" -eq 1 ]]; then
    echo "[OK] Non-RFC-5737 IPv4 literals: 0 hits"
  fi

  if [[ "$fail" -ne 0 ]]; then
    return 1
  fi

  if [[ "$verbose" -eq 0 ]]; then
    echo "license-audit: hygiene ok (0 local paths, 0 unexpected PNGs, 0 private IPs, 0 runtime stale domains)"
  fi
}

print_summary() {
  local meta="$1"
  echo "=== Artificers Cargo.lock License Summary ==="
  jq -r "$JQ_SPDX_LIB"'
    [.packages[] | select(.source != null) | . + {audit_class: classify_crate}] as $all
    | "Total third-party crates: \($all | length)",
      "",
      "Counts by SPDX expression:",
      (
        $all
        | group_by(.license // "<NONE>")
        | map({license: (.[0].license // "<NONE>"), count: length, cls: .[0].audit_class})
        | sort_by(-.count, .license)
        | .[]
        | "  \(.count | tostring | ("     " + .)[-5:])  \(.license)  [\(.cls)]"
      )
  ' <<<"$meta"
}

case "$MODE" in
  --generate)
    meta=$(load_metadata)
    generate_notices "$meta"
    ;;
  --summary)
    meta=$(load_metadata)
    print_summary "$meta"
    ;;
  --hygiene-report)
    echo "=== Artificers Rule 10 Publishability Hygiene Report ==="
    run_hygiene 1
    ;;
  --check)
    meta=$(load_metadata)
    check_licenses "$meta"
    check_assets
    check_notices_drift "$meta"
    run_hygiene 0
    echo "license-audit: ALL CHECKS PASSED"
    ;;
esac
