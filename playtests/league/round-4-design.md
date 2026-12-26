# League round 4: scripts that can move, build and set traps

**Built, and not yet played.** The [dry runs](organizer/round-4-dry-run.md) are done, and the lead decides when entrants start. The pilot, runner, checker and brief are written and work. For the organizer and the lead. Don't show it to entrants: they get a packet and a brief.

## Why

In round 3, 18 of 41 runes were in no book. The entrants gave two reasons. A script only casts at opponents, so a wall, a trap or a
way to move is a wasted shortcut. And a duel can end on the first cast, so nothing slow pays off.

Round 4 changes both. A script may spend its cast on something other than a shot, and four players sit at each table. The game's rules
stay as they are.

## What an entrant can ask for

A turn still has one cast. The pilot already walks to a better place before casting, for free, and minds its feet afterwards. What's new is
that a shortcut can have a **job**:

| Job | In the entrant's words | It worked if |
| :--- | :--- | :--- |
| `"shot"` | "Hit someone with it." What every shortcut does today, and the default | It hurts a rival |
| `"move"` | "Use it to get me somewhere better." | I end the turn somewhere else that is safer, or as far from my rivals as I asked |
| `"wall"` | "Put something between me and them." | Fewer rivals have a clear line to me than before |
| `"trap"` | "Leave something nasty for whoever comes near." | It is still waiting when my turn ends, near a rival and not near me |

The entrant also says **when** to do a job:

| When | Meaning |
| :--- | :--- |
| `"no_shot"` | I have no good shot this turn. The default |
| `"hurt"` | My health is below a number I choose |
| `"opening"` | It is my first turn |

In a submission:

```json
"jobs": {
  "5": {"job": "wall", "when": "hurt", "below": 60},
  "6": {"job": "trap"},
  "7": {"job": "move", "when": "no_shot"}
}
```

A shortcut with a job is never fired as a shot. Everything else stays: the priority lists order the jobs too, and `stand`, `aim` and `risk` keep
their meaning. A script without `jobs` plays exactly like `guided-2`.

**The brief explains the four jobs and shows this format with made-up shortcut numbers and no recipes.** It doesn't say which runes suit a job.
If we name them, we can't learn whether entrants find them.

## How the pilot decides

A new pilot, `guided-3`, so rounds 1 to 3 replay as recorded. Each turn, in this order:

1. **Standing in something harmful?** Step out of it, as today. If walking can't, try a `move` job.
2. **Does a job's `when` apply** (`hurt` or `opening`)? Try those shortcuts in priority order.
3. **Is there a good shot?** Fire it, as today.
4. **No good shot:** try the `no_shot` jobs in priority order.
5. **None worked:** fire the nearest miss, or walk, as today.

"Try" means what it means for shots now. The pilot plays the cast forward for five seconds and keeps it only if the test in the table above
comes true and the cost fits the entrant's `risk`. So a wall in the wrong place is never built, and a trap that would go off under
its owner is not laid.

Some details:

- **What counts as a clear line:** nothing stands on the straight line between that rival and me. A lob can still come over a wall. The pilot doesn't
  peek into rivals' books.
- **A wall has to be mine:** the ground as it was before must not have cut the line, so stepping behind an old rock doesn't count.
- **A trap has to bite:** the pilot lets the next rival walk about in its head. If that costs them clearly more than standing still, the trap is good.
- **Which rival:** a wall goes between the script and the rival with the clearest line. Shots still go to the nearest.
- **It doesn't plan ahead.** It won't build a wall now to use a slow spell next turn. That's a later step, if ever.

## Four at a table

- **Seats:** ten entrants fit 15 tables of four, one table per arena. Every entrant sits at six of them and meets every other entrant exactly twice.
- **Turn order:** each table is played four times with the same seed, so everyone acts first, second, third and fourth once. That's 60 matches.
- **Everyone for themselves.** No teams, one life, and the rising tide as in any match. The aim error stays at 3 degrees.

**Score:** 3 points for the last one standing, then 2, 1 and 0 in the order the others fall. Those who fall on the same turn share the points of
their places. Knockouts are listed beside the score and earn nothing. If they did, a book built on walls would be punished for doing
its job. The tide keeps hiding from winning by itself.

A table of ten books after 24 matches each is still a rough guide, not a ranking. The report leads with the runes again.

## What changes in the checker

For a shortcut with a job, `measured` answers the entrant's question instead of showing damage:

| Job | The checker shows |
| :--- | :--- |
| `move` | How far it takes you on open ground and with a wall between you, whether they still see you, and what it costs you |
| `wall` | How wide and high it is, whether it stops a plain Ball and an exploding one, and how many turns it stands |
| `trap` | How near someone has to come, what it does to them, how long it waits, and whether it can catch you |

A warning says when a shortcut can't do its job at all. Four things round 3's entrants asked for come along: why no shot was found, a target
behind a wall, a target at 40 px, and results for the other files when one is over budget.

## What changes in the log

Each match gets `order`, `places` and a list of turns: `[turn, seat, what, shortcut, why]`. `what` is `shot`, `move`, `wall`, `trap`, `walk` or `pass`, and
`why` is the rule above that led to it: `shot`, `hurt`, `opening`, `no_shot`, `burning`, `nearest` or `nothing`. Two things are followed after the turn, because walls and traps work later:

- **A trap that goes off:** when, on whom, and what it did. It is credited to its owner's shortcut and not to their last cast.
- **A wall that is hit:** which rival shots ended on ground that it put up. That ground was open before, so the shot would have gone on.

## Did the runes get a use?

Four questions, each harder than the one before:

| Question | How we see it | I'd call it a yes at |
| :--- | :--- | :--- |
| Are they bought? | How many of the 18 are in a book | 9 |
| Are they used? | How many of those are cast in at least 10 matches | 6 |
| Do they do something? | Replay each of those turns with a pass instead. Has anyone's health changed by the time that player would act again? | A quarter of the turns |
| Do they help? | Replay the round with every job turned off, same books and seeds. A shortcut with a job then stays idle. Does the book place worse? | Any book that clearly does |

The last one is a fair test of the jobs and not of the entrant's shots, because only the jobs differ. The goals are guesses, and we fix them before anyone plays.

**These may still find no use,** because no job asks for them: On Bounce, Boomerang, Split Ring, Trail and Shatter. If they stay unbought, that says
something about the rune and not about the script.

**A "no" is a result too.** If walls and traps are built, work as meant and still don't help, then they are too weak or too dear for a turn, and that is a
question for the Workshop.

## The order of work

1. **Pilot and tests:** `guided-3` with the three jobs, one test per job that fails without it.
2. **A dry run without entrants:** round 3's books with a few of my own that have jobs, in duels and at four. If a sensible wall or trap never helps
   there, stop and report. The entrants would only confirm it.
3. **Checker, log and brief.**
4. **The round,** when the lead says go. Ten entrants cost about $4.50 in round 3. The longer brief may add a little.

The four-player runner exists on an experimental branch and needs tidying. Matches run headless on this machine.

## Decided with the lead (2026-12-23)

1. **A wall or trap uses the turn's cast.**
2. **Both kinds of match:** the 60 table matches are scored, the usual 90 duels are played beside them, unscored.
3. **No point for a knockout.** They are listed, the double ones too, because they make a round fun to read.
4. **One neutral sentence** tells entrants that 18 runes went unused.
5. **No free Swift action yet.** It would blur what the jobs do.
6. **A trap counts for its owner for the whole match.**
7. **The same ten entrants,** Sonnet 5.6 at medium effort.
8. **Watch for hiding.** Scoring by who lasts longest can reward it. Report how often the winner dealt almost no damage: less than 30 health in the
   whole match, a quarter of one player. If that is common in the dry run, tell the lead before any entrant starts.
9. **The rules are whatever is on `main` when it starts,** and not before the new Split rule is in: the rays of a Split share the spell's strength.
   Nothing in the runner names a version. The log's header records it.

No entrant starts before the lead has seen the dry run.
