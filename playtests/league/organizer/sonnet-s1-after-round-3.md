# Organizer notes: Sonnet 5.6, season 1, after round 3

**Don't show this to entrants while the season runs.** Organizer measurements, not part of the standings.

SIM 39, `guided-2` scripts, typical aim error 3 degrees and 3 points of power unless a table says otherwise. The ten round 3 books played the
scored schedule 3 and schedules 51 and 52, 270 duels with 608 casts.

## In short

- **A new one-cast knockout replaced lava.** `ball on_impact ball explosive split split split` costs 17 to 20 points, lands at the rival and
  opens there. The checker shows 125 to 260 damage to a standing target at 100 and 220 px, with no harm to the caster. Players have 120 health.
- **The first turn decides more than it did with round 2's books,** because of blasts and not lava.
- **The entrants read the checker, not the matches.** Most books are five or six ways of delivering one burst. Several say
  they looked at traps, clouds or movement and dropped them, because a script only casts at opponents and may not get a second turn.

## The first turn

| Books, 3 degree aim error unless noted | Duels | First to act wins | Loser never cast | Over on turn 1 |
| :--- | ---: | ---: | ---: | ---: |
| Round 2 books, same rules and pilot | 270 | 63% | 10% | not measured |
| **Round 3 books** | 270 | **72%** | **55%** | **147** |
| Round 3, the scored 90 | 90 | 70% | 46% | 41 |
| Round 3, perfect aim | 90 | 100% | 99% | 89 |
| Round 3, 8 degree aim error | 90 | 69% | 24% | 21 |

The limit on lingering damage from SIM 37 stopped the lava openers. Blasts and direct hits have no limit, and from SIM 39 a Split can go on past five rays. The operator
decided on 2026-12-22 that the first-turn rules stay. The [options measured then](first-cast-rules.md) included a limit on blast damage. They were
measured before these books existed, so measure them again before choosing one.

## What each kind of spell did

"Per cast" is the health the rival lost during the turn of the cast, less what they would have lost had the caster passed. It stops at the health they had left.

| Kind of spell | Casts | Per cast | Own | Knocked out the rival | Did nothing |
| :--- | ---: | ---: | ---: | ---: | ---: |
| Ball, then an exploding fan where it lands or peaks | 345 | 61 | 3 | 44% | 25% |
| Gunpowder, then something to light it | 162 | 59 | 2 | 49% | 33% |
| Free or plain Ball | 42 | 2 | 0 | 7% | 79% |
| Black Hole on the Ball, then an exploding fan | 38 | 98 | 3 | 68% | 0% |
| Exploding fan from the hand | 17 | 25 | 11 | 24% | 29% |
| Warp on the Ball, then an exploding fan | 3 | 8 | 14 | 0% | 1 cast |
| Line, then an exploding fan | 1 | 60 | 0 | 1 cast | |

**A spell further down a list got the hard shots.** Most casts are a book's first choice, taken when the way was clear, so don't compare a first choice with a fourth.
One book holds the Black Hole, and it was that book's opener.

## Big Splits

They were worth their points here. A wide burst forgives a miss, and each ray costs 1 point.

| Rays where it lands | Casts | Per cast | Knocked out the rival | Did nothing |
| :--- | ---: | ---: | ---: | ---: |
| 4 | 113 | 50 | 38% | 36% |
| 5 | 124 | 58 | 41% | 27% |
| 6 (38 of 67 with the Black Hole) | 67 | 74 | 57% | 10% |
| 7 | 37 | 87 | 54% | 5% |
| 8 | 40 | 96 | 63% | 3% |

The entrants guessed the opposite. Five of them wrote that three to five rays are enough, because the checker aims perfectly. The seven and eight ray rows are one book each.

## Warp

**Not worth its 3 points to a script.** One book bought it, "because a doll that visits is funny, not because it is worth it", and cast it 3 times in 270 duels without a
knockout. Five others measured one and left it out: sonnet-05 saw the same damage as without it. That says little about players, who can use Warp to move. Scripts never cast to move.

## What nobody bought

18 of the 41 runes are in no book. On Bounce, Phase Step, Boomerang, Liquid, Create Terrain, Trail, Volcano, Range, Size, Duration, Shatter, Weightless,
Repel, Force, Split Ring, When Near, On Expire and Carry. What the entrants say about them:

- **Lingering things** (Volcano, Liquid, clouds, Trail, Duration): "Nothing that kills in one turn needs it" (sonnet-07). Lava measured 87 to 155 with a six-turn wait.
- **Split Ring:** fewer rays reach the target than with a Fan. Four entrants measured it: 66 against 144, 101 against 161, 50 to 187 against 118 to 202.
- **Traps** (When Near, On Expire): "A first-turn kill leaves no time for them" (sonnet-09).
- **Movement, walls and defence** (Carry, Create Terrain, Repel): "the script only casts at opponents, so there is no answer to moving second" (sonnet-02).
- **Range, Size, Power, Cooldown:** one more Split does more for the points. Cooldown is in one book: "with seven ready slots and matches ending early, I saw no reason to buy it" (sonnet-01).
- **Shatter, Repel, Force and When Near** don't appear in any command the entrants ran.

Two of these reasons are about our script and not the rune, so this is no case for cutting runes.

## What confused them

| What they reported | What we found |
| :--- | :--- |
| A book over 100 points passes with its Splits cut to four (sonnet-01, 05, 08, 10) | A real bug in the league runner. Fixed, with a test. No frozen book was cut |
| A shot that isn't found gives no reason (sonnet-01, 03) | True. In the backlog |
| `damage_if_every_ray_lands` is below the measured damage (sonnet-04, 08, 09) | True: it leaves out slams, falls and Gunpowder. In the backlog |
| One Phase Step on a straight exploding Fan does 1 damage at 100 px, two do 280 (sonnet-03) | Seen again: 3 against 195, and 185 with none. The first ray's blast throws up embers that set off the other rays, and each step moves that burst 48 px on. In the backlog |
| One over-budget file fails the whole run, or gives no measurements (sonnet-02, 07) | True. In the backlog |
| The level range can't show what Dig or Lob are for (sonnet-02, 04, 05, 09) | True. In the backlog: a row with a wall, and one at 30 to 50 px |
| `ball airburst volcano` is priced at 2 with no warning (sonnet-06) | It does warn, but "Place this rune after an emitter" misled them. The stage has no emitter |

## Self-damage and big moments

10 of the 275 knockouts came from the player's own spell, and 5 duels ended with both players down. Players did 5.5% of the lost health to themselves.
Nobody chose bold. The biggest turn took 220 health. These can be watched as replays, see [the README](../README.md#running-a-round):

| Duel | Schedule, line | What happens |
| :--- | :--- | :--- |
| Powder Before Post v Matryoshka Mortar, Obsidian Spire | 3, 15 | Turn 2: a Gunpowder shot at arm's length throws both off the platform and knocks both out, 220 health |
| Seven Late Arrivals v Nesting Dolls, Powder Mill | 51, 85 | Turn 5: a last fan from the hand sends both falling to their knockouts |
| Matryoshka Mortar v Return Address, Skyforge Aqueducts | 52, 65 | Turn 23: a free Ball takes the last 1 health |

**What this can't say.** Scripts never cast to move or defend, and all of this is two players on frozen books.
