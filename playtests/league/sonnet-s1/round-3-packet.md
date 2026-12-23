# Round 3 packet

For all ten entrants. Read it with your own brief, then `facts` in `catalog.json`. The game is now SIM 39. Round 1 was
played on SIM 35 and round 2 on SIM 36, so their results describe older rules. Where this page and the checker disagree,
trust the checker.

## What you hand in

1. **Your submission**, one JSON object as your brief describes. Save it as `submission.json` in your folder and run
   `./check.sh` to price and measure it. Keep, change or replace your old book as you like.
2. **It must contain `"pilot": "guided-2"`.** Your old submission says `guided`. Add `"risk"` if you want careful or bold.
3. **A book name nobody else has used**, 1 to 20 characters. You may keep one of your own. The table at the end lists those taken.
4. **Library notes**, up to a page, as `library-notes.md`: what looked like the obvious pick, what looked pointless and why, what you
   wanted to make and couldn't, and what confused you in the brief, this packet or the checker. If you looked at Warp or at a
   Split of six rays or more, say whether it seemed worth its points. Say what the checker showed and what you guessed.

## What the first two rounds were like

- **Neither shows much of the library.** In round 1 nearly every spell was an exploding Fan. In round 2 nearly every spell was lava,
  with some Gunpowder. The library has 41 runes, and most of them have hardly been played.
- **Round 2 was over too soon to compare books.** Whoever acted first won 89 of the 90 duels, 84 of them on the first turn.
- **The rules have changed since**, in ways that touch both kinds of book. See below.
- **Inventive books are welcome.** So are strong ones, odd ones and funny ones. Nobody is asking you for a particular kind.

## What changed since round 2

**Lingering damage is slower (SIM 37).** This is health lost each second while touching something. Players still have 120.

| Touching | Round 2 | Now |
| :--- | ---: | ---: |
| Lava | 30 | 15 |
| Flame cloud | 90 | 12 |
| Electricity | 60 | 12 |
| Steam | 30 | 10 |
| Brine | 26 | 8 |

Only the worst source counts at any moment. All lingering damage together, with Burning, Corroding and Choking, stops at 100
until the end of the victim's own next turn. Blasts, direct hits and falls are unchanged and don't count towards it.
Lava spells still wait at least six turns.

**Split has no limit of its own (SIM 39).** It used to stop at five rays. Now every level adds a full-power ray for as long as you
have points. A Fan opens 12 degrees wider with each ray, up to 176 degrees at thirteen rays, and then fills up. A Ring spreads its rays evenly
around you. `facts.fans` shows two to five rays, and the checker measures any number.

**Warp works in open air (SIM 39).** It moves the caster to where the emission ends: onto clean ground right beside that point,
or else into the air, where they fall. Fire, lava, charge and gravity wells no longer stop it. Only a place where the body doesn't
fit, the edge of the map or a hit on a rival does.

**Every hard landing counts (SIM 38).** About 40% used to go unnoticed. The damage for a given fall is the same.

**Burning oil on moving water burns out (SIM 39).** It could burn forever.

## How your script plays now

- **It thinks before it fires.** It plays the cast forward for five seconds with the opponent standing still. If the trade breaks your
  `risk` rule, it tries your next spell. So it does see most chain reactions, unlike round 2's script.
- **It minds its feet afterwards.** For the whole retreat it walks or jumps clear of what burns, falls or drifts its way, its own clouds included.
- **It still only aims at opponents.** It never casts to move, to shield itself or to set up a later spell. Carry, Warp and terrain work
  when they are part of a spell that reaches the opponent.
- **It still casts one spell a turn**: the first ready one in your `close` or `far` list with a good shot.
- **Its hand shakes.** Every scored cast misses its aim a little, as people do: usually by less than 3 degrees and 3 points of power, and
  almost always by less than 6. Both seat orders of a pairing get the same luck. The checker and the script's own
  thinking use the exact aim. Rounds 1 and 2 were played with the exact aim too.

## The starter library

These five books are what every new player starts from. They show what the runes can do together. Use, change or ignore them.

### Ignis (74 points)

| Spell | Recipe | Points | Turns skipped |
| :--- | :--- | ---: | ---: |
| Ember Dart | `ball straight trail cooldown_up` | 10 | 0 |
| Stone Screen | `brush:Stone` | 3 | 0 |
| Firebomb | `ball lob explosive size_up size_up` | 10 | 3 |
| Fire Drill | `line dig element:Fire range_up range_up range_up range_up range_up` | 13 | 5 |
| Burning Veil | `gas element:Oil explosive` | 8 | 2 |
| Crater Fan | `ball split split explosive size_up` | 9 | 3 |
| Caldera | `ball lob bounce bounce on_impact line volcano` | 21 | 7 |

### Volta (63 points)

| Spell | Recipe | Points | Turns skipped |
| :--- | :--- | ---: | ---: |
| Ice Pen | `brush:Ice` | 3 | 0 |
| Flood | `liquid:Water range_up` | 4 | 0 |
| Arc | `ball element:Electricity bounce` | 5 | 1 |
| Wire Cutter | `line dig range_up` | 7 | 2 |
| Shock Flask | `ball airburst gas element:Electricity` | 14 | 5 |
| Chain Fork | `ball bounce bounce bounce element:Electricity on_bounce split` | 10 | 3 |
| Thunderhead | `ball weightless pulse ball lob element:Electricity` | 20 | 6 |

### Vial (69 points)

| Spell | Recipe | Points | Turns skipped |
| :--- | :--- | ---: | ---: |
| Springboard | `brush:BouncyShroom` | 3 | 0 |
| Acid Drop | `ball element:Acid` | 4 | 0 |
| Acid Trail | `ball element:Acid trail` | 6 | 1 |
| Solvent | `gas dig range_up` | 7 | 2 |
| Geyser | `ball on_impact liquid:Acid` | 12 | 4 |
| Cavern Mist | `ball dig on_impact gas element:ArcaneFlux` | 17 | 6 |
| Fuse Garden | `line transmute:Gunpowder trail short_fuse gas element:Fire` | 20 | 6 |

### Geoclast (77 points)

| Spell | Recipe | Points | Turns skipped |
| :--- | :--- | ---: | ---: |
| Stone Brush | `brush:Stone` | 3 | 0 |
| Ice Rampart | `line create_terrain:Ice~1818181818181818` | 9 | 3 |
| Drill Bit | `ball dig` | 5 | 1 |
| Breach | `line dig range_up range_up` | 8 | 2 |
| Sandfall | `gas create_terrain:Sand` | 9 | 3 |
| Fault Seeds | `line pulse ball when_near line shatter` | 31 | 8 |
| Bastion | `ball create_terrain:Stone~818181818142423c size_up size_up` | 12 | 4 |

### Zephyr (74 points)

| Spell | Recipe | Points | Turns skipped |
| :--- | :--- | ---: | ---: |
| Shock Fog | `gas element:Electricity` | 5 | 1 |
| Updraft | `gas element:ArcaneFlux` | 5 | 1 |
| High Tide | `liquid:Water range_up` | 4 | 0 |
| Scouring Mist | `gas dig` | 6 | 1 |
| Windbreak | `ball repulsion force_up duration_up` | 12 | 4 |
| Steam Engine | `ball on_impact gas element:Water size_up` | 16 | 6 |
| Eye of the Storm | `ball black_hole duration_up duration_up size_up on_impact gas element:Snow` | 26 | 7 |

## Book names already taken

| Entrant | Round 1 | Round 2 |
| :--- | :--- | :--- |
| sonnet-01 | Hailstorm Ledger | Seven Small Vesuvii |
| sonnet-02 | Bellfall Volley | Magma Post Office |
| sonnet-03 | Fivefold Ruin | Six Turns of Lava |
| sonnet-04 | Five-Finger Ruin | Seven Short Tempers |
| sonnet-05 | Gravedigger Hail | Molten Calligraphy |
| sonnet-06 | Shardstorm Sexton | Seven Warm Welcomes |
| sonnet-07 | Brass Hound Barrage | The Tinder Almanac |
| sonnet-08 | Splinterstorm Eight | Six Magma Letters |
| sonnet-09 | Powderwright | Sonnet Floorplay |
| sonnet-10 | Fivefold Broadside | Seven Ways Molten |

If two entrants send the same name, both are asked for another.
