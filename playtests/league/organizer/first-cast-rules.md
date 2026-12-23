# When the first cast ends the duel: three rules to choose from

**For the operator. Organizer notes: keep away from league entrants until round 3 is collected.** Nothing here is built into
the game. The prototype is on the local branch `proto/first-cast`.

## The problem

**Many players lose before they ever cast.** Lava and Gunpowder spells can take all 120 health in one turn, and every
spell starts ready.

- In lava-heavy duels with good aim (3° error), the loser never casts in 185 of 270.
- With four players it's worse: about two thirds of the third and fourth players never cast.
- Poor aim (8°) helps but doesn't fix it: 120 of 270.

## The recommendation: A2, a limit on lava and blast damage

> "Until your next turn ends, lava can take at most 80 of your health and explosions at most 60. Direct hits, falls and burning
> still count on top."

It fixes most of the problem and barely touches ordinary books. **It does cost the biggest hits.** If those matter most, choose E:

> "You can't be knocked out until you've had a turn to cast in."

| | Today | A2 | E |
| :--- | ---: | ---: | ---: |
| **Lava-heavy duels** (270, 3° / 8° aim error) | | | |
| Loser never cast | 185 / 120 | 22 / 11 | 1 / 1 |
| First to act wins | 79% / 64% | 62% / 57% | 60% / 55% |
| Median turns | 1 / 1 | 3 / 3 | 2 / 2 |
| Knocked out from full in one turn | 82% / 61% | 13% / 8% | 30% / 28% |
| Biggest turn, typical at 3° | 148 | 104 | 119 |
| **Ordinary duels** (270, 3°) | | | |
| Median turns | 7 | 7 | 7 |
| Play out exactly as today | | 215 | 263 |
| Biggest turn, highest | 323 | 169 | 323 |
| **Four players, lava-heavy** (270 matches, 3°) | | | |
| Third / fourth player never casts | 65% / 69% | 1% / 7% | 0% / 9% |
| Wins by turn order, first to fourth | 33 / 33 / 16 / 14% | 24 / 30 / 22 / 21% | 22 / 26 / 21 / 27% |

"Lava-heavy" means the ten round 2 books, "ordinary" the ten round 1 books. An aim error is the typical size of a miss. The Easy bot's is
about 3.5°, the Tactical bot has none, and we don't know which is closest to real players.

## What a player would notice, and what we'd lose

- **Today:** whoever goes first often wins with one spell. Changing nothing loses nothing.
- **A2:** you survive the first big hit and get your turn. We'd lose the instant knockout and the largest numbers: across
  all 20 books the highest single turn falls from 339 to 197.
- **E:** every hit stays as big, but you often start your first turn on 1 health. In lava-heavy duels at 3°, 67% of second players do. 62% of
  those fall later in that turn, and 21% go on to win.

- **Live Trials wouldn't change.** Neither rule is made for them, because they have no turns. E can't apply. A2 made no visible
  difference in 540 trials: still about 12 knockouts a minute with four players and 5 with two, and a typical length of 45 seconds.

## Three matches, same seed under each rule

1. **Mossfall Vale, two lava books.** *Today* a homing Volcano takes the second player from full to nothing on turn 1.
   *A2:* it takes 104. The second player answers with 106, survives another turn and wins on turn 4. *E:* they're left on 1
   health, cast back for 74, then burn in the same turn and lose.
2. **Helix Laboratory, a lava book against an exploding Fan book.** *Today* the lava book wins on turn 1. *A2:* the Fan book gets one
   reply, worth 90, and loses on turn 3. *E:* the Fan book replies from 1 health for 137 and wins on turn 2.
3. **Crystal Conduit, two ordinary books.** *Today* the first shot misses and a Gunpowder ring takes 148 in reply, ending it on
   turn 2. *E:* the same. *A2:* the ring takes 68, and the first player wins an eight-turn duel.

# Details for A2

## What players may complain about

- **"My lava did nothing."** In 270 four-player matches, 1,324 of 1,939 casts reached a rival with lava or blast damage. The limit trimmed 1,052 of
  those (79%), and in 152 (11%) it removed all of it for every rival. That happened at least once in 127 of the 270 matches. Direct hits still count.
- **It needs a sign on screen.** The smallest honest one: a brief mark on the victim's health bar and a word where the damage number
  would be. "Capped" is only a proposal, and the wording is yours to approve. It should show to everyone, so the caster knows why.
- **Using up the limit on purpose isn't worth it.** Filling the lava limit costs 80 of your 120 health, the most the rivals' lava
  could have taken anyway. Doing it alone on your own turn doesn't even help, because the limit resets when that turn ends. A teammate could fill it
  between your turns, but at best you break even.
- **The real loophole comes after a rival has filled it.** Until your turn ends you can stand in lava, or set off your own blasts at your feet, for
  no further lava or blast damage. It lasts one turn and you're badly hurt by then, so I'd accept it.

## What a real version needs

- **Rules:** a lava limit and a blast limit that last until the victim's own turn ends. `crates/sim/src/sim/actors.rs`
  (`contact_artificers`), `status.rs` (`deal`) and `turn.rs` (`end_turn`). The rising tide must stay exempt. Fire and Ember
  keep their own limit of 20 a turn. The counters must go into the saved state, with bounds checks in `restore.rs`. The prototype skips that.
- **Numbers:** lava can use the existing `turn_cap` idea in `content/materials.ron`, but with its own counter.
- **Version:** bump `SIM_VERSION`. Re-record `tests/replays/*.json`, update the pinned version and trail in
  `crates/content/tests/live1_lab1.rs`, and tag the release because `sim_id` changes. Check whether the snapshot change needs a new `PROTO_VERSION`.
- **Live Trials:** decide whether the blast limit applies. The simplest answer is that both limits are for turns only.
- **The sign:** the sim must report what it removed, as a new event or a field on `SimEvent::Damage`. The damage number is drawn from
  that event in `crates/client/src/juice.rs`, and the health bar in `crates/client/src/ui_view/view.rs`.
- **"May hit you"** stays true, because the shot still hits. The Workshop's peak damage and the league checker's figures
  (`crates/harness/examples/league/measure.rs`) can exceed what one turn allows, so they need a note.
- **Lava's description** in `crates/ui/src/keywords.rs`, plus `docs/spell-cooldowns.md` and `docs/tech-architecture.md` (`turn_cap`).
- **Bots:** the Tactical bot plays its plan forward in the real sim, so its damage figures follow the rule by themselves. It would still run from
  lava that can no longer hurt it (`crates/agent/src/world.rs`).
- **Tests:** the limit holds across several attackers, resets at the right moment, leaves the tide alone and survives a save and restore.

## Tried, and why not

| Rule | Why not |
| :--- | :--- |
| Same limits, but resetting every turn | The pool finished the victim as their own turn began. Loser never cast in 178 of 270 |
| Looser limits, lava 90 and blast 60 | Typical biggest turn up by 10, highest unchanged, 12 more losers who never cast |
| 200 health | Ordinary duels go from 7 turns to 10, and 39% reach the rising tide, up from 17% (one schedule) |
| 240 health | One-turn knockouts from full drop from 82% to 3%, though the numbers stay huge. Ordinary duels take 13 turns |
| Lava and Gunpowder start on their wait | More variety, but the loser never cast in 99 to 135 of 270 |
| 240 health with that wait | Ordinary duels take 19 turns |
| One wait shared by all lava spells | No effect on the first cast. Tried on top of the limits |
| No knockout until your first turn has ended | Lava duels swing to the second player, who wins 60% |

## Not covered

- **Teams weren't tested.** The limit is per victim across every attacker, so teammates and your own spills share it.
- **The Live Trial sample used the Tactical bot, not the entrants' scripts,** and that bot can't cast Brush spells.
- The books are frozen. Only a fresh round would show whether people would pick something other than lava. That share didn't
  rise here under either rule.
- Scripts don't dodge, and aim error is simulated.

## Later checks

None of these changes the recommendation. Figures run today / A2 / E.

- **8° aim, all 20 books, 1,140 duels:** the loser never cast in 265 / 29 / 5 duels, and first acts wins 55 / 51 / 52%. The round 1 books play almost the same under all three, with a median of 8 turns.
- **Plain spells, 90 duels for each of six books:** neither rule changes the median length by more than one turn. Under every rule, all 90 duels with plain Ball and all 90 with plain Line last until the tide.
- **Perfect aim, round 2 books, 270 duels:** the loser never cast in 249 / 48 / 3 duels, and first acts wins 97 / 76 / 60%. A2 still helps a lot, but it is weaker against perfect aim than at 3°, and E is stronger there.
- **200 health in Live Trials, compared with today's 120:** knockouts are slower. The median four-player match takes 57 s instead of 46 s, and 73 of 270 reach the tide instead of 51.
