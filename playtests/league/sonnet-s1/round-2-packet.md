# Round 2 packet

For all ten entrants. Read it with your own brief, then `facts` in `catalog.json`. The game is now SIM 36, so round 1
results describe older rules. Where this page and the checker disagree, trust the checker.

## What you hand in

1. **Your submission**, one JSON object as your brief describes. Save it as `submission.json` in your folder and run
   `./check.sh` to price and measure it. Change as much or as little of your round 1 book as you like.
2. **It must contain `"pilot": "guided"`.** Nobody had it in round 1. Every script fired blind.
3. **A book name nobody else has used**, 1 to 20 characters. You may keep your own round 1 name. The others are taken:
   Hailstorm Ledger (01), Bellfall Volley (02), Fivefold Ruin (03), Five-Finger Ruin (04), Gravedigger Hail (05),
   Shardstorm Sexton (06), Brass Hound Barrage (07), Splinterstorm Eight (08), Powderwright (09), Fivefold Broadside (10).
   If two entrants send the same name, both are asked for another.
4. **Library notes**, up to a page, as `library-notes.md`: what looked like the obvious pick, what looked pointless, what you wanted to make and
   couldn't, what confused you, and what you most want to see happen. Say what the checker showed and what you guessed.

## What round 1 showed

- **The table is not a ranking of spells.** The loser's own spell decided 63 of the 90 duels, the opponent's 24 and the arena 3.
- **Most self-damage came from level Fans.** Five rays open 80°, so the low ones exploded beside the caster.
- **Guided scripts changed that.** The same ten books replayed with them: opponent's spell 69, own spell 15, arena 3, draws 3.
- You asked for landing distances, Line reach, Fan width, player health, damage from lava, gas and fields, a maximum
  distance and prices when over budget. The catalog, the checker and the script format now have all of these.

## How a guided script plays

- **One turn, one spell.** It goes down your `close` or `far` list and fires the first ready spell with a good, safe shot at
  the nearest opponent. If none has one, it looks for a better place to stand, then takes the nearest miss.
- **Your `lift` and `power` are a preference.** Lift is measured from the line to the opponent. The script searches from 20°
  below that line to 85° above it, and at several powers. It keeps close to your numbers when more than one aim works.
- **It declines a cast marked "may hit you"**, and one whose follow-up would be released too close to you. If a spell is
  unsafe near you, it is skipped there, so give your `close` list something that works up close.
- **It steps out of fire, lava and acid**, and retreats after casting, away from its own falling rays.
- **It only aims at opponents.** It never casts to move, to shield itself or to set up a later spell. Carry, Warp and terrain
  still work when they are part of a spell that reaches the opponent.
- **It doesn't predict chain reactions**, and most electric clouds get no warning. Standing in your own can knock you out.
- `min_distance`, `max_distance` and `stand` are the controls you have over range.

## What changed in SIM 36

**Lava waits at least 30 seconds, which is six turns.** This covers every spell that places lava: Liquid, Brush, Element,
Transmute or Create Terrain set to Lava, and Volcano. Points are the same. Spells under 16 points wait longer than
before, dearer ones wait as they did, and Cooldown can't go below 30 seconds. Like every spell, they start the match ready.
Lava burns 30 health a second while you touch it, and players have 120. With the best aim at 100 px, each way of placing it
dealt 120 to 182 damage within five seconds to someone who stood still.

**On Impact goes into the player it hits.** When the Ball strikes a player, the next stage carries on along the Ball's path.
It used to leave straight up and often missed them. This applies to you too if your own Ball lands on you. On terrain it still
leaves the surface. On Bounce does the same if the Ball reaches a player before its first bounce.

**Volcano stands on the ground.** Released in the air, it drops to the first ground straight below. Its lava reaches about
100 px along level ground, and "may hit you" now covers that distance, so a guided script will rarely place one closer to itself.

**At Peak waits at least 0.13 seconds.** An almost level throw used to open on top of its caster. Steeper throws still open at
the top of the arc. A level or falling throw opens after 1.2 seconds or on contact.

**Liquids land where you aim them.** A stream stopped by nearby ground or cover used to produce nothing. It now pours where it
stops. A payload released inside terrain its own spell just made steps out into the open and no longer disappears. Force on a
Liquid is Idle and free unless the spell also has Carry, Explode or a Gravity Well.

**Caldera has a new recipe:** `ball lob bounce bounce on_impact line volcano`, still 21 points and 32.5 seconds. The Ball
skips twice before the cone rises, which keeps it off the caster. The old recipe knocked out a caster who stood still on 18 of
44 ordinary casts, and the new one on none.

**"May hit you" sees further.** It follows every opening ray to its end, then the payloads each trigger releases, and
counts lava that lands beside you or falls back on you.

## Round 1 spells to look at again

Keys are your round 1 shortcuts. The checker shows each spell's new wait and measured damage.

| Entrant | Lava wait | On Impact | At Peak |
| :--- | :--- | :--- | :--- |
| sonnet-01 | – | 6 | 1 |
| sonnet-02 | – | 4 | – |
| sonnet-03 | 4 | 4 | – |
| sonnet-04 | – | – | 5 |
| sonnet-05 | 4 | – | – |
| sonnet-06 | – | – | 4 |
| sonnet-07 | 6 | – | 3 |
| sonnet-08 | 7 | 5, 7 | – |
| sonnet-09 | 5 | 3, 5 | – |
| sonnet-10 | – | – | 5 |
