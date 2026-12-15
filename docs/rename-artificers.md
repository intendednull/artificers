# Artificers naming guide

**Artificers** is the title on the web page, desktop window and macOS bundle. An **Artificer**
is one player character. The project uses `artificers` in filenames and `ARTIFICERS` in
environment variables.

## Native releases

The [desktop workflow](../.github/workflows/native.yml) builds the `client` binary and packages
it under the game name. The separate `artificers-cli` executable runs the release verification
checks. It stays out of the player archives.

| Target | Archive | Open after extraction |
| --- | --- | --- |
| Linux x86-64 | `artificers-<tag>-linux-x86_64.tar.gz` | `artificers` |
| Windows x86-64 | `artificers-<tag>-windows-x86_64.zip` | `artificers.exe` |
| macOS Apple Silicon | `artificers-<tag>-macos-arm64.zip` | `Artificers.app` |
| macOS Intel | `artificers-<tag>-macos-x86_64.zip` | `Artificers.app` |

Each release includes `SHA256SUMS.txt`. Inside each archive are both project licenses
and [third-party notices](../THIRD_PARTY_NOTICES.md). The macOS bundle identifier is
`dev.fly.artificers.client` and its executable is `Contents/MacOS/artificers`.

## Files and integrations

| Surface | Identifier |
| --- | --- |
| Guest profile and share bundle | `.artificers`, magic `ARPF` |
| Match replay | `.artreplay`, magic `ARRP`, share code `arrp1.` |
| Spellbook | `arb2.` for plain recipes, `arb3.` for books with custom item art |
| Item, skin and level codes | `ari1.`, `ars2.`, `arl1.` |
| Level and skin PNG chunks | `arLv`, `arSk` |
| Peer invitations | `arp1-invite-`, `arp1-answer-` |
| Room and party handoff headers | `ARHO`, `ARPH` |
| Browser canvas | `#artificers` |
| Browser QA bridges | `window.__artificers_ui`, `window.__artificers_game` |
| Native relay and silent mode | `ARTIFICERS_RELAY`, `ARTIFICERS_NO_AUDIO` |

Browser saves belong to their origin. Switching hosts or changing a database name or storage
key can leave old saves and reconnect credentials inaccessible. File import support depends
on the decoder for that build. Renaming a file does not convert it.

## Historical reports

Two earlier public titles preceded Artificers. Dated reports use the current project name,
bridge names and example paths for readability. `preview-one.example` and `preview-two.example`
stand for the original and subsequent preview deployments. Recorded results belong to the
builds named in each report. The pre-rename tree at `2acf409` preserves the original names,
commands and snapshots. Historical format comparisons may quote earlier prefixes.
