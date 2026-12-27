#!/usr/bin/env python3
"""Read one or more live_trials Simulations downloads. Compare identical seed ranges."""
from collections import Counter, defaultdict
from json import loads
from math import sqrt
from pathlib import Path
from statistics import mean, stdev
import sys


def minutes(trial, seat):
    # The per-second record ends on elimination. Ignore incomplete minutes
    # instead of scaling a short burst of casts up to a full minute.
    secs = trial["secs"][seat]
    clock = [set() for _ in range(len(secs)//60)]
    active = [0]
    for state, *_ in secs:
        active.append(active[-1] + int(state == "A"))
    standing = [set() for _ in range(active[-1]//60)]
    slots = []
    for tick, who, slot, *_ in trial["casts"]:
        if who != seat:
            continue
        slots.append(slot)
        second = (tick - 1)//60
        if second//60 < len(clock):
            clock[second//60].add(slot)
        if second < len(secs) and active[second]//60 < len(standing):
            standing[active[second]//60].add(slot)
    return slots, clock, standing


def trials(path):
    print(path)
    results = defaultdict(dict)
    quiet = Counter()
    stats = defaultdict(Counter)
    for file in sorted(path.rglob("*.jsonl")):
        with file.open() as rows:
            for line in rows:
                trial = loads(line)
                name, seed = trial["kinds"], trial["seed"]
                if trial["win"] == -2 or seed in results[name]:
                    raise ValueError(f"incomplete or duplicate {name} {seed}")
                results[name][seed] = trial["win"]
                at = [0, *(cast[0] for cast in trial["casts"]), trial["ticks"]]
                quiet[name] += int(any(b-a >= 480 for a,b in zip(at, at[1:])))
                for seat, kind in enumerate(name):
                    if kind not in "ET":
                        continue
                    slots, clock, standing = minutes(trial, seat)
                    c = stats[name, kind]
                    c["seats"] += 1
                    lives = [[]]
                    drops = {d[0] for d in trial["drops"] if d[1] == seat}
                    for tick, who, slot, *_ in trial["casts"]:
                        if who == seat:
                            index = sum(tick >= d for d in drops)
                            while len(lives) <= index:
                                lives.append([])
                            lives[index].append(slot)
                    for life in lives:
                        if len(life) >= 5:
                            c["five"] += len(set(life[:5]))
                            c["complete"] += 1
                    c["lives"] += 1 + len(drops)
                    for _, victim, caster, _, damage in trial["hits"]:
                        if caster == seat:
                            c["self" if victim == seat else "dealt"] += damage
                    c["brush"] += sum(trial["paint"][seat][slot] for slot in slots)
                    c["distinct"] += len(set(slots))
                    c["casts"] += len(slots)
                    c["repeats"] += sum(a == b for a, b in zip(slots, slots[1:]))
                    c["pairs"] += max(len(slots)-1, 0)
                    c["top"] += max(Counter(slots).values(), default=0)
                    for key, bins in [("clock", clock), ("standing", standing)]:
                        c[key] += len(bins)
                        c[key+"Distinct"] += sum(map(len, bins))
    if not results:
        raise ValueError("expected live_trials JSON files")
    for name, winners in sorted(results.items()):
        print(name, len(winners), dict(sorted(Counter(winners.values()).items())), "quiet",quiet[name])
    for key, c in sorted(stats.items()):
        print(*key, "brush",c["brush"], "distinct/match", round(c["distinct"]/c["seats"], 3),
              "casts", c["casts"], "top %", round(100*c["top"]/max(1, c["casts"]), 2),
              "repeat %", round(100*c["repeats"]/max(1, c["pairs"]), 2))
        print("distinct in first five", round(c["five"]/max(c["complete"],1),3),
              "dealt per life",round(c["dealt"]/c["lives"],2),
              "own per life",round(c["self"]/c["lives"],2))
        for unit in ("clock", "standing"):
            print(unit, c[unit], round(c[unit+"Distinct"]/max(1, c[unit]), 3))
    names = ("BEE","EBE","EEB")
    if all(n in results for n in names):
        seeds = results["BEE"].keys()
        if not all(results[n].keys() == seeds for n in names):
            raise ValueError("different seeds in the three orders")
        wins = [sum(results[n][s] == i for i, n in enumerate(names)) for s in seeds]
        print("beginner, rotated", sum(wins), "/", 3*len(wins), round(mean(wins)*100/3, 2))


def mirror(path):
    # On the comparison branch, each seed has the same pair of books twice.
    scores = defaultdict(lambda: defaultdict(dict))
    counts = defaultdict(Counter)
    arcs = defaultdict(Counter)
    for line in (path/"all.txt").read_text().splitlines():
        if line.startswith("timing\t"):
            print(line)
        if line.startswith("arc\t"):
            _, group, bot, data = line.split("\t")
            for i, row in enumerate(loads(data)):
                arcs[group+" "+bot,i].update(dict(enumerate(row)))
        if not line.startswith(("duel\t", "equal\t")):
            continue
        group, bot, seed, seat, won, *data = line.split("\t")
        bot = group + " " + bot
        scores[bot][seed][seat] = {"new":1, "old":0, "draw":0.5}[won]
        values = list(map(int, data))
        for i in (0,1):
            c = counts[bot,i]
            c["games"] += 1
            c["casts"] += values[2+i]
            c["distinct"] += values[4+i]
            c["minutes"] += values[1]
            c["variety"] += values[6+i]
            c["repeat"] += values[8+i]
    for bot, pairs in scores.items():
        assert all(len(row)==2 for row in pairs.values())
        share=[mean(row.values())*100 for row in pairs.values()]
        print(bot, len(pairs), "paired share",round(mean(share),2),"95% half-width",
              round(1.96*stdev(share)/sqrt(len(share)),2))
        for i in (0,1):
            c=counts[bot,i]
            print("new" if i else "old",dict(c),c["distinct"]/c["games"],c["variety"]/max(1,c["minutes"]),
                  round(c["repeat"]*100/max(1,c["casts"]-c["games"]),2),dict(arcs[bot,i]))


if __name__ == "__main__":
    for arg in sys.argv[1:]:
        folder = Path(arg)
        if next(folder.rglob("*.jsonl"),None):
            trials(folder)
        else:
            mirror(folder)
