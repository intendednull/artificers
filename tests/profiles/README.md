# Profiles written by older clients

Test data for `crates/client/src/profile_store.rs`. The client of 26 December 2026 (commit
`5b64a2b2`), which had three slots for a player's own books, wrote these files through its own
storage code (the last one after the newer client). They contain only invented names. Never rewrite them with a newer client.

| File | Content |
| :--- | :--- |
| `empty-profile` | No creations |
| `three-slots` | A book in each slot. Two have a title on Spell 7, the second has an icon |
| `three-slots-and-extras` | The same after merging a backup: two more books without a slot |
| `only-third-slot` | One book, in the third slot |
| `before-emitters` | Three books with recipes from before emitters, in the oldest stored book format. The game cannot convert them, so they stay stored and out of the list |
| `back-from-old` | A list of 62 books, two of them untouched ready-made ones, from the client with the list. The old client then renamed the first book and saved |
