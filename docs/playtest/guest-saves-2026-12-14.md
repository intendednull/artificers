# Local creations and backup files

## What players should see

Save a spellbook, a custom Anvil drawing, a World Canvas map or an outfit.
Reload the page at the same address in the same browser. Open the editor
again or choose that creation for a match. A different browser, site address
or device has its own library.

Open **Settings → Profile**. On desktop you can also click your name on
the title screen. The panel shows where changes are stored, counts the
creations and lets you set your default player name for new rooms.

- **Save backup** makes a local file. On supported phones the system share
  sheet lets you choose a destination. The file contains your profile name,
  books, maps, artwork, epitaph, and selected sound and accessibility settings.
  Treat the file as private.
- **Open backup** shows a preview before changing anything. Check the number of
  skipped or inactive items. **Merge** keeps local preferences and makes copies
  when the same creation was edited twice. **Cancel** leaves everything alone.
  **Replace…** has a second confirmation. It removes local creations absent
  from the file. Keep your old backup if you might want to go back.
- **Extra copies** appears when you have more creations than editor slots.
  Swapping an extra into the editor keeps the previous creation in the library.
  Equipping a different outfit affects your next room. Players and their
  replays can see the artwork. Room uploads omit the epitaph.
- **Session only** means a reload can lose changes. Download a backup before
  leaving. Browser data can be cleared or evicted, even after a successful save.

## If an existing save is unreadable

**Recovery** appears only after the browser successfully reads a bounded
record that cannot be opened without loss. Use **Download original** for
a private, byte-for-byte copy. This uses a direct binary download. If the file
came from a newer version, keep it for that version. A backup from earlier
can be opened into the temporary session before starting fresh.

A save that validates in full stays editable after a build update. The next
write records the current build stamp and preserves the original items.
A newer file format, or a partial read from a different build, shows
**Reload to update** and offers only the original download. A partial read with
this build's exact stamp, a failed checksum, a truncated file or other
unrecognizable data can still be recovered.

**Start fresh** shows the current session counts and a separate confirmation
across the panel. Confirming replaces the unreadable record with the current
session. It compares both the original bytes and the revision inside one
transaction. If either changed, the other tab keeps its save. A failed or
timed-out database read never enables this action.

The Anvil marks a newer item design before showing its default substitute.
An unchanged save retains the newer pixels. The button explicitly says
**Replace newer art** once a different design is ready.

## Storage and review scope

The browser adapter uses IndexedDB database `artificer-workshop`, store `kv`.
It reads `profile.v1` and `profile.rev` together before the application starts,
with a two-second timeout. Failure, a damaged record or an unsupported version
leaves the stored bytes alone. The write timer waits 500 ms after a change and
also flushes on hide or exit. Abrupt termination can still interrupt a write.

Each write compares revisions inside a single read-write transaction.
The optional persistence request runs only during a creation gesture.
A mismatch pauses the writer. Rust validates both copies and uses the last
successful revision as the base for a three-way merge. The write retries
against the newer revision. A tab never replaces a live editor draft in place.
Reload after a merge to see the new slot assignments. Continued editing of a
stale slot gives the new edit its own id and keeps the intervening copy.

The browser and backup routes share the bounded RBPF decoder. File input
rejects files over 4 MiB before reading bytes. Closing the panel invalidates any
pending file selection. Only explicit confirmation applies a validated preview.
The decoder accepts painted spellbooks as Format 3 and plain books as Format 2.
The editor restores each book and its item art together, including conflict
copies. A template from a newer build uses a default drawing while this
client keeps the unfamiliar pixels and kind in the stored book. Changing
a different item or editing a spell preserves them. Editing an item also
preserves its original creator credit. The name, master volume, effects, ambience, mute, colourblind mode,
outline and reduced flash have defined fields. Device controls, key bindings,
display quality, room credentials and Party state stay out of the file.
No accounts, server writes or automatic file uploads are involved.

This pass covers the browser library and manual backups. Native file storage,
feat tracking and cloud sync are separate work. Current match replays still
need their own export. Test the iOS Files picker and share sheet on hardware
before claiming device coverage.

## Regression routes

- `cargo test -p client profile_store` covers independent edits and simultaneous
  first saves, full shelves, stale views, Anvil drawing ownership, outfit swaps,
  corrupt files and exclusion of device data.
- Suites A, E and G exercise Profile from Settings, the title shortcut, the
  Wardrobe return path, and the import and copy controls.
- `node scripts/ui-walk.mjs --profile` runs against a temporary browser profile
  on a local origin. Also run with `--mobile --size 800x360`. The test uses a real
  browser reload, two documents, an actual download and file picker, oversized
  and damaged input, storage denial, original-byte recovery, an intervening
  edit with an unchanged revision and a confirmed fresh start. It never uses a live room.

### World Canvas at capacity

The editor has eight active map slots. Saving a new or imported map uses
the next unused slot. If all are occupied, it offers eight named thumbnails.
Choosing a thumbnail never writes. Only the separate Replace action can
change that slot. Cancel or Escape keeps the current board and history.
Export is available even when all eight slots are occupied. Undo and Redo
across an import both clear the destination. An ordinary brush stroke
keeps its original slot.

Use `node scripts/ui-walk.mjs --map-slots` against a fresh local build.
The check creates eight synthetic maps in a fresh browser profile and
compares their thumbnails before and after cancellation, replacement and
a full page reload. It refuses external origins.
