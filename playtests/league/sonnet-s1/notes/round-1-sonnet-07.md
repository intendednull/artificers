# sonnet-07 library notes (round 1)

I played no matches. "Checker" means check.sh showed it; "guess" is my inference.

## Obvious picks (checker)
- **Split** is the clear best buy. `ball explosive` costs 5 and four Splits add 4 points, for five full-Power payloads. Six of my seven spells use it; the seventh is a cheap filler. A second emitter costs 5 plus a per-ray fee, so chains look poor beside plain Split.
- **Power** (+2) raises both hit and blast (14/18 to 19/25 with two). It beat Size every time I compared them.
- **Cooldown** (4 per level) looked pointless. With seven slots and cooldowns of at most 6 turns, rotation already covers it.

## Confusing
- Volcano and Black Hole read like things you cast, but they are modifiers. The warning "Place this rune after an emitter" doesn't say which emitters work.
- `ball sticky short_fuse explosive` feels natural, but Fuse is a trigger and needs a second emitter. Everything after it goes Idle and free, so the price fell to 4. I nearly read that as a bargain.
- Liquid needs a material and fails the whole check without one, while Gas has a default.

## Couldn't tell how to
- **Aim.** I couldn't find what lift is measured from, how far a given Power throws, or how wide the Fan spreads. Catalog has no range or speed figures, and the checker reports none for Ball. My lifts and powers are the weakest part of the book (guess). Printing landing distance per key on each map would help most.
- Health is not stated, so I can't say what 19+25 per ray means for a knockout.
- I couldn't tell whether my own blasts hurt me, so the close-range priority list is a guess.
- Black Hole into a delayed cluster was my dream (`ball black_hole on_expire ball explosive split×4`), but it costs 24 and 7 turns, more than a quarter of the budget.

## Most excited to try
**Floor Is Lava** (`ball split×4 transmute:Lava size_up size_up`, 14 points): five patches of ground turning molten under a rival. The checker shows only the 4.2 px ball radius for it, so I don't know how big the melted area is. Next would be **Tomb Auger**, five drilling bombs that should ignore cover (guess).
