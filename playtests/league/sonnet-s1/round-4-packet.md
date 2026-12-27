# Round 4 packet

For all ten entrants. Read it with your own brief, then `facts` in `catalog.json`. The game is now SIM 43. Round 3 was
played on SIM 39, so its results describe older rules. Where this page and the checker disagree, trust the checker.

## What you hand in

1. **Your submission**, one JSON object as your brief describes. Save it as `submission.json` in your folder and run
   `./check.sh` to price and measure it. Keep, change or replace your old book as you like.
2. **It must contain `"pilot": "guided-3"`.** Your old submission says `guided-2`.
3. **A book name nobody else has used**, 1 to 20 characters. You may keep one of your own. The table at the end lists those taken.
4. **Library notes**, up to a page, as `library-notes.md`: what looked like the obvious pick, what looked pointless and why, what you
   wanted to make and couldn't, and what confused you in the brief, this packet or the checker. Say whether you gave any shortcut a job,
   and why or why not. Say what the checker showed and what you guessed.

## What is new in how you play

- **Four at a table, and the last one standing scores most.** Until now you played one opponent at a time. Your brief has the scoring. The duels
  are still played, but don't score.
- **A shortcut can have a job.** It can move you, put a wall up or leave a trap, instead of being a shot. Your brief explains the jobs and when to
  ask for them. They are optional: a script without jobs plays as in round 3.
- **Your script shoots at the nearest rival.** The others still hit you, and your own blasts hit everyone.
- **Its hand shakes as in round 3**, usually by less than 3 degrees and 3 points of power. All four seat orders of a table get the same luck.

## What changed in the rules since round 3

**The rays of a Split share the spell (SIM 40).** Enhancements apply first. Then each of N rays has 1/N of the damage, reach, size, force,
duration and material, through every later stage and at every rebound. All rays of a stage together carry one spell. The price is still 1 point per
extra ray. In round 3 every ray had full power, so many of its books are weaker today than their results say.

**A Ball acts on the liquid it flies through (SIM 41)**, as its Element does on touch. Fire hisses in water and lights oil, Lava boils water, Ice and
Snow freeze a thin track, and Electricity charges the pool. The Ball itself flies on unchanged.

**Thrown Balls fly through embers in the air (SIM 42).** Embers resting on terrain still stop shots.

**Nobody stays buried at the top edge of the map (SIM 40).**

**Seven maps start duels elsewhere.** Crystal Conduit, Drowned Apothecary, Volcanic Forge, Belltower Foundry, Skyforge Aqueducts, Alchemist's Cistern and
Frozen Reliquary. At a table all four starting places are taken.
`maps` in `catalog.json` has every place. Duels start 228 to 444 px apart, while the nearest rival at a table stands 84 to 336 px away.

**One damage clock, twice a second (SIM 43).** Every 30 world ticks (half a second), the world takes a damage tick. After a cast or pass
in turns, the world runs for 300 world ticks (5 seconds, 10 damage ticks). If a shot is still in flight when that time runs out, the world
keeps running until 60 world ticks (1 second) after it lands. While the active player is aiming or walking before casting, the world stands
still: powders and liquids still fall, resting timer fuses wait, nothing reacts, burns, drifts or decays, proximity triggers still watch,
and only the active player can take contact damage by moving into a hazard. The one exception is the Lava Tide at its full height, which burns all the time.

**Five ticked damage types: `Blast`, `Burn`, `Corrode`, `Shock` and `Choke`.** Within one damage tick, each type counts only its strongest
hit on a player (if a stronger hit of the same type arrives later in the same tick, only the difference is added). Different types add up
in full. Direct projectile hits (`Impact`), a shot's own `Blast`, lightning bolts that hit, slams and falls land at once, outside the damage tick. Reaction
blasts (`Gunpowder` cells: 30, a flash of fuel vapor: 20, `Slime` touching `ArcaneFlux` or `Electricity`: 20) count as ticked `Blast`.

**No lingering-damage cap.** The old 100-damage cap on lingering damage and Fire's separate cap are gone.

**Damage rates per damage tick (twice a second; multiply by 10 for a full 300-tick turn if a target stays in it):**

- **Contact:** `Lava` 6 `Burn` (12/s, 60/turn), `Acid` 5 `Corrode` (10/s, 50/turn), `Electricity` 5 `Shock` (10/s, 50/turn), `Fire` 3 `Burn`
  (6/s, 30/turn), `Ember` 2 `Burn` (4/s, 20/turn), `ToxicGas` 2 `Choke` (4/s, 20/turn).
- **Clouds:** flame cloud 5 `Burn` (10/s, 50/turn), `Steam` 4 `Burn` (8/s, 40/turn), corrosive mist 4 `Corrode` (8/s, 40/turn), other
  heavy clouds (`Slime`, `HexOoze`) 4 `Choke` (8/s, 40/turn), charged mist 2 `Shock` (4/s, 20/turn), or 4
  on a `Wet` player. Lightning cast through any heavy cloud makes that tick 5 `Shock` instead, or 10 on a `Wet` player. For charged mist the checker
  shows the `Wet` figures.
- **Statuses:** `Burning` 1 `Burn`, `Corroding` 1 `Corrode`, `Choking` 1 `Choke` per tick while active during the victim's own turns.
  `Wet` gives −50% `Burn` and +100% `Shock`. `Oiled` gives +100% `Burn` and +15% move speed, and catches fire with a
  burst of 12 `Burn` (24 with that +100%). `Chilled` gives −25%
  move speed.
- **Rising Lava Tide:** 15 `Burn` per tick (30/s, 150/turn).

**Not changed:** players still have 120 health.

## What is new in the checker

- **`goes_on_hurting`** lists what a spell leaves behind by damage type (`Blast`, `Burn`, `Corrode`, `Shock`, `Choke`), with the source
  and its `per_tick`, `per_second` and `per_turn` values read from the rules (or `on_ignition: true` for a reaction blast, and
  `lightning_per_hit` for charged mist). Each range trial also includes `by_type` for the damage dealt.
- **`no_cast_because`** says why your script fired nothing.
- **Two more targets:** one at arm's length, 40 px away, and one behind a wall.
- **`on_the_range`** replaces the damage figures for a shortcut with a job. It shows what the job would do.

## The starter library

These five books are what every new player starts from. They show what the runes can do together. Use, change or ignore them.

### Ignis (100 points)

| Spell | Recipe | Points | Turns skipped |
| :--- | :--- | ---: | ---: |
| Ember Dart | `ball straight trail cooldown_up` | 10 | 0 |
| Stone Screen | `brush:Stone range_up` | 4 | 0 |
| Firebomb | `ball lob element:Oil explosive size_up size_up cooldown_up` | 16 | 3 |
| Fire Drill | `line dig element:Fire range_up range_up range_up` | 11 | 4 |
| Burning Veil | `ball on_impact gas element:Fire duration_up` | 16 | 6 |
| Crater Fan | `ball on_impact ball split split explosive size_up size_up power_up` | 22 | 7 |
| Caldera | `ball lob bounce bounce when_near line volcano` | 21 | 7 |

### Volta (100 points)

| Spell | Recipe | Points | Turns skipped |
| :--- | :--- | ---: | ---: |
| Ice Pen | `brush:Ice range_up` | 4 | 0 |
| Flood | `liquid:Water range_up size_up size_up` | 8 | 2 |
| Arc | `ball element:Electricity bounce power_up cooldown_up cooldown_up` | 15 | 0 |
| Wire Cutter | `line dig element:Electricity range_up range_up` | 10 | 3 |
| Shock Flask | `ball airburst gas element:Electricity` | 14 | 5 |
| Chain Fork | `ball bounce on_bounce line element:Electricity split range_up range_up range_up range_up range_up power_up power_up power_up` | 27 | 7 |
| Thunderhead | `ball weightless range_up pulse line element:Electricity` | 22 | 7 |

### Vial (100 points)

| Spell | Recipe | Points | Turns skipped |
| :--- | :--- | ---: | ---: |
| Springboard | `brush:BouncyShroom range_up size_up` | 6 | 1 |
| Acid Drop | `ball element:Acid` | 4 | 0 |
| Acid Trail | `ball element:Acid trail cooldown_up` | 10 | 0 |
| Solvent | `gas dig element:Acid range_up cooldown_up` | 13 | 2 |
| Geyser | `ball on_impact liquid:Acid explosive size_up size_up` | 19 | 6 |
| Cavern Mist | `ball dig on_impact gas element:ArcaneFlux size_up size_up` | 21 | 7 |
| Fuse Garden | `ball create_terrain:Acid size_up size_up size_up short_fuse liquid:Acid explosive range_up` | 27 | 7 |

### Geoclast (100 points)

| Spell | Recipe | Points | Turns skipped |
| :--- | :--- | ---: | ---: |
| Stone Brush | `brush:Stone range_up` | 4 | 0 |
| Ice Rampart | `line create_terrain:Ice~1818181818181818 size_up` | 11 | 4 |
| Drill Bit | `ball dig explosive cooldown_up` | 12 | 1 |
| Breach | `line dig range_up range_up size_up` | 10 | 3 |
| Sandfall | `ball create_terrain:Sand size_up size_up size_up` | 14 | 5 |
| Fault Seeds | `ball bounce pulse ball shatter when_near line shatter` | 34 | 8 |
| Bastion | `ball create_terrain:Stone~818181818142423c explosive size_up size_up` | 15 | 6 |

### Zephyr (100 points)

| Spell | Recipe | Points | Turns skipped |
| :--- | :--- | ---: | ---: |
| Shock Fog | `gas element:Electricity cooldown_up` | 9 | 0 |
| Updraft | `ball range_up carry element:ArcaneFlux` | 9 | 3 |
| High Tide | `ball create_terrain:Water size_up` | 10 | 3 |
| Scouring Mist | `gas dig element:Water range_up` | 9 | 3 |
| Windbreak | `ball repulsion explosive force_up duration_up` | 15 | 6 |
| Steam Engine | `ball on_impact gas element:Water size_up size_up cooldown_up` | 22 | 5 |
| Eye of the Storm | `ball black_hole duration_up duration_up size_up on_impact gas element:Water` | 26 | 7 |

## Book names already taken

| Entrant | Round 1 | Round 2 | Round 3 |
| :--- | :--- | :--- | :--- |
| sonnet-01 | Hailstorm Ledger | Seven Small Vesuvii | Knock Before Boom |
| sonnet-02 | Bellfall Volley | Magma Post Office | Powder Before Post |
| sonnet-03 | Fivefold Ruin | Six Turns of Lava | Seven Parting Gifts |
| sonnet-04 | Five-Finger Ruin | Seven Short Tempers | One Polite Spark |
| sonnet-05 | Gravedigger Hail | Molten Calligraphy | Matryoshka Mortar |
| sonnet-06 | Shardstorm Sexton | Seven Warm Welcomes | Unlicensed Fireworks |
| sonnet-07 | Brass Hound Barrage | The Tinder Almanac | Seven Late Arrivals |
| sonnet-08 | Splinterstorm Eight | Six Magma Letters | Forwarding Address |
| sonnet-09 | Powderwright | Sonnet Floorplay | Return Address |
| sonnet-10 | Fivefold Broadside | Seven Ways Molten | Nesting Dolls |

If two entrants send the same name, both are asked for another.
