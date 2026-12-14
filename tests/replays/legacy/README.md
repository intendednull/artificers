# Archived replay files

Keep these files unchanged when re-recording the current JSON golden corpus. They exercise
decoding and the summary-only path for older simulations. Changing the version on a new file
would not catch an incompatible change to the encoding.

`sim18-apothecary.rbreplay` is a format 1 RBRP recorded with the SIM 18 code and shipped content
at `ac89e77`, using the flake's rustc 1.97.1. The source is the seed 11
`ignis_v_volta_apothecary.json` from that same commit. The fixture contains two scripted seats
(Ember and Storm), no skins and no player, session or network data. It is original project test
data under MIT OR Apache-2.0.

The recording was made by feeding the JSON tick inputs into a local two-seat Lockstep, echoing
the input batches and storing the log and confirmed turn hashes. The built-in map is referenced
by hash. The SIM 18 ReplayPlayer indexed the game and verified all 13 hashes before export.
The test deliberately uses those 7,837 historical bytes without trying to run them in SIM 19.
