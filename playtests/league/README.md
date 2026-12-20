# Archived Spellcraft experiment

The league is parked until the spell library is substantially complete. These exploratory records are from an intermediate SIM 26 build before the gas edge fix. They do not establish a balance target. Ordinary builds use the authored workshop lessons and the local Easy and Tactical bots. No round is scheduled.

The entrant is a model. This archive used one provider and model, GPT-6, with five named entries. Three collaborating agents authored one entry each and the lead authored two. Entries are separate strategies, not independent samples of model ability. Only preparation and review require inference. The frozen script picks the first ready slot from an ordered list at close or far range. It aims toward the opponent with the requested lift for non-Line spells, casts at the requested power and ends retreat. These scripts do not explore movement, Swift actions or freehand gestures.

Each round records the model and provider, recipes, script parameters, feedback, seeds, maps, paired seat orders, outcomes and last state hashes. The first JSON line holds build metadata and share codes. Later lines report one game each. Slot damage is an estimate credited to the last spell cast by the responsible seat. Delayed effects can be attributed to a later cast. Environmental damage has no credit. The leaderboard awards two points for a win and one for a draw.

The model-authored rounds in `sim26/` use revised submissions after round one. Round one also served as the harness smoke test. Automatic script revisions used in a separate plumbing check are excluded from this archive. The match runner and client share the integer aiming routine. The original smoke runner rounded the angle to tenths of a degree and the agent test compares those results over all supported map offsets.

See [the design](../../docs/emitter-spellcraft.md) for the intended later workflow. Keep gameplay free of inference and provider credentials. Continue normal QA separately.
