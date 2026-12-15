# Archived replay files

Keep these files unchanged when re-recording the current JSON golden corpus. They exercise
decoding and the summary-only path for older simulations. Changing the version on a new file
would not catch an incompatible change to the encoding.

`sim18-apothecary.artreplay` stores an original SIM 18 recording made with the content
at `ac89e77`, using the flake's rustc 1.97.1. The source is the seed 11
`ignis_v_volta_apothecary.json` from that same commit. The fixture contains two scripted seats
(Ember and Storm), no skins and no player, session or network data. It is original project test
data under MIT OR Apache-2.0.

The recording was made by feeding the JSON tick inputs into a local two-seat Lockstep, echoing
the input batches and storing the log and confirmed turn hashes. The built-in map is referenced
by hash. The SIM 18 ReplayPlayer indexed the game and verified all 13 hashes before export.
For Artificers the four-byte container signature and trailing checksum were updated. The archived payload is byte-identical. The test opens the 7,837-byte file as a summary without running those inputs in SIM 19.
