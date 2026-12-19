# Private playtest feedback

## Quick reference: where feedback is filed

- **Write path:** the browser posts to `POST /api/feedback` on the game origin. The relay
  validates the request and writes one object to the private Tigris bucket
  `artificers-feedback-<12 lowercase hex>`.
- **Object key:** `feedback/v1/<submitted_at>-<nonce>.json`
  - `submitted_at` is the relay's UTC Unix timestamp in seconds, zero-padded to 10 digits.
  - `nonce` is 32 lowercase hex characters from 128 random bits.
  - Example: `feedback/v1/1765971234-0123456789abcdef0123456789abcdef.json`
  - Keys sort newest-first because the timestamp is the leading field. The short id shown
    in the HTML inbox is the last 8 hex characters of the nonce.
- **One object per submission:** the relay uses S3 create-only writes (`If-None-Match: *`),
  so a key is never overwritten. The body is compact JSON with this shape:

  ```json
  {
    "version": 1,
    "submitted_at": 1765971234,
    "note": {
      "kind": "bug",
      "message": "The text the player typed.",
      "details": {
        "area": "match",
        "layout": "touch",
        "build": "bb94757a6c3a2be2"
      }
    }
  }
  ```

  `kind` is `bug`, `idea` or `other`. `details` is present only when the player leaves
  **Include game details** checked; `area` is one of `lab`, `spellcraft`, `wardrobe`,
  `canvas`, `lobby`, `practice`, `match`, `results`, `replay` or `other`; `layout` is
  `desktop` or `touch`; `build` is optional and, when present, 6–16 hex characters.
- **No public read path:** the relay has no list, read or delete endpoint. The bucket is
  private. Reading requires the separate owner-only reader credentials and
  `scripts/feedback-inbox.py` (see [Read the inbox](#read-the-inbox)).
- **Where the code lives:** relay intake and rate limits in `crates/relay/src/feedback.rs`,
  the Tigris writer and key format in `crates/relay/src/feedback/store.rs`, the browser form
  in `web/feedback/`, the owner-only reader in `scripts/feedback-inbox.py`, and its tests in
  `scripts/test-feedback-inbox.py` and `crates/relay/src/feedback/tests.rs`.
- **Playtest use:** agent and human playtest submissions land in this same inbox. The
  playtest report or ledger is a separate summary; this bucket is the raw record. Operator
  credential paths and local snapshot paths belong outside this public repository.

Players can send a bug, an idea or a general note from **Lab options**,
**Pause** or **Match Summary**. Press **F8** while playing or editing to
report the current screen. A standalone version lives at
[/feedback/index.html](https://artificers.fly.dev/feedback/index.html).
The walkable Lab has no extra button. In a browser the game stays on the
current screen. Online timers continue to run.

## What the player shares

The browser keeps each draft in a separate document. The game knows whether
the form is open. It never receives the draft as a game action, clipboard
operation, saved preference, screenshot, invite or QA snapshot. Closing the
form clears the draft. If the player chooses Copy text after an error, the
browser writes their message to the clipboard.

Send feedback posts the selected category and up to 1200 characters of plain
text to the same site. **Include game details** starts off. Checking it adds
only the displayed screen, desktop or touch layout and available public build
identifier. The form adds no player name, room code, URL, map, artwork, log
or replay. The browser sends its origin, omitting cookies and the current
page path. Don't type personal details or credentials in the note.

The receipt appears only after the private store acknowledges a new object.
On failure the form keeps the draft visible for a manual retry. A connection
lost during a write can leave delivery uncertain. Pressing Try again sends a
new request. Closing the tab loses unsent text.

## Storage boundary

The relay accepts only POST on `/api/feedback`, with the game's exact HTTPS
origin, `X-Artificers-Feedback: 1`, JSON and no cookies, authorization,
query or content encoding. It has no cross-origin response headers. These
checks constrain browsers. No account or player identity is required.
Treat every report as untrusted.

The maximum body is 8192 bytes. Each relay allows four concurrent requests
and five seconds to read a body. The current process permits six attempts
per minute from a source, 30 per minute in total and up to 120 writes in
24 hours. These limits reset on process restart. IPv4-mapped addresses fold
into IPv4, IPv6 addresses share a /64 limit. Only short-lived, process-keyed
hashes are used for the source limit. Reports contain no source addresses.
A flood can temporarily prevent submissions. The game has its own separate
limits for matches and parties.

The relay assigns a timestamp and 128 random bits to each new key under
`feedback/v1/` in the form described in [Quick reference](#quick-reference-where-feedback-is-filed).
S3 Signature V4 covers the contents and the create-only condition. The single HTTPS destination is Tigris. The writer disables proxy
discovery, redirects and automatic retries. It verifies certificates against
the bundled public roots and has an eight-second timeout. Errors return a
generic status. Never log request bodies, store replies, keys or signatures.

The bucket is private. Configure the deployed app with `ARTIFICERS_FEEDBACK_BUCKET`,
`ARTIFICERS_FEEDBACK_WRITER` and `ARTIFICERS_FEEDBACK_SECRET` through staged Fly
secrets. Give the writer only `s3:PutObject` for that prefix with default
permissions disabled. Keep the separate reader and administrative credentials
outside the game and its deployment. No list, read or delete endpoint exists
on the relay. Missing configuration makes submissions unavailable. Existing
notes stay private until the owner removes them.

## Read the inbox

The operator can check the count without printing report text or generate a
searchable HTML snapshot outside the repository. The reader needs bucket list
access and get access for the feedback prefix. Use an owner-only file with
the bucket name, Tigris endpoint and read-only credentials in the provider's
standard environment-file format:

```sh
AWS_ENDPOINT_URL_S3=https://fly.storage.tigris.dev
BUCKET_NAME=artificers-feedback-<12 lowercase hex>
AWS_ACCESS_KEY_ID=<read-only key id>
AWS_SECRET_ACCESS_KEY=<read-only secret>
```

The script rejects a credentials file inside the repository, a symlink, or a
file readable by other users. Use a private output directory. Never serve the
output with the game, a public preview or a shared file server.

```sh
python3 scripts/feedback-inbox.py --credentials "$READER_FILE"
python3 scripts/feedback-inbox.py --credentials "$READER_FILE" --html "$PRIVATE_DIR/feedback.html"
```

The snapshot contains the most recent 100 notes by default. Use `--limit`
for up to 500. The reader stops at 32 pages of 1000 keys and reports a
limit instead of showing a partial list. Open the local file in a browser. Filter by category or use
Find to locate a screen or phrase. Refresh the snapshot by running the same
command. Both the credentials and snapshot must be private to their owner.
The snapshot escapes text, includes no scripts, sends no network requests
and cannot change the stored reports.

## Verification

Run the relay tests, offline reader tests, and both browser flows. The browser
walk owns a loopback fixture that refuses the first attempt. It never forwards
the synthetic text. The ordinary desktop and mobile walks also open and
cancel the form from inside the Lab.

```sh
cargo nextest run --locked -p relay --lib feedback
python3 -B scripts/test-feedback-inbox.py
node scripts/ui-walk.mjs --feedback
node scripts/ui-walk.mjs --feedback --mobile --size 800x360 --safe-area 0,44,16,44
```

Before exposing new player data, require an independent critical read and
a real storage check with an isolated synthetic object. Verify denied public
reads, denied writer reads, denied reader writes and a refused overwrite.
Delete only the verified synthetic object. Repeat the desktop and phone
smoke checks against the release.
