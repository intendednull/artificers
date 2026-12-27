#!/usr/bin/env python3
"""Read one Simulations results/all.txt per argument. No third-party packages."""
from collections import Counter, defaultdict
from fractions import Fraction
from json import loads
from math import sqrt
from pathlib import Path
from statistics import mean, stdev
import sys


def interval(k, n):
    """Wilson interval, in percentage points. Descriptive for the fixed deck rotation."""
    z = 1.96
    center = k + z*z/2
    half = z * sqrt(k*(n-k)/n + z*z/4)
    return tuple(round(100*x/(n+z*z), 1) for x in (center-half, center+half))


def report(path):
    duels = {}
    games = defaultdict(dict)
    shots = defaultdict(list)
    short = {}
    opening = defaultdict(Counter)
    mixes = defaultdict(dict)
    matches = defaultdict(Counter)
    pools = defaultdict(dict)
    windows = defaultdict(Counter)
    choices = defaultdict(Counter)
    scores = defaultdict(lambda: defaultdict(list))
    peaks = Counter()
    with path.open() as rows:
        print(next(rows).strip())
        suite = ""
        for line in rows:
            if line.startswith("== ") and "(exit 0," not in line:
                raise ValueError(line)
            if line.startswith("== "):
                suite = line.split()[2]
            fields = line.rstrip().split("\t")
            if fields[0] == "open":
                _, book, error, seed, arena, a, b, swap, first, won, turns, ko = fields
                key = seed, arena, a, b, swap, first
                paired = games[book, error]
                if key in paired:
                    raise ValueError("duplicate game")
                paired[key] = won, int(ko == "true")
            elif fields[0] == "duel":
                _, index, _, _, powder, ko, _ = fields
                duels[int(index)] = (powder == "true", ko == "true")
            elif fields[0] == "shock":
                print(line.rstrip())
            elif fields[0] == "window":
                _, tag, mode, points, seed, seat, mixed, casts, either, histogram, first = fields
                if tag == "choice":
                    name = ("mixed" if (first == "0") == (mixed == "true") else "single")
                    if first not in ("0", "1"):
                        name = "none" if first == "255" else "fallback"
                    choices[mode, mixed][name] += 1
                    continue
                c = windows[tag, mode, mixed]
                c["casts"] += sum(loads(casts))
                c["either"] += int(either)
                hist = loads(histogram)
                c["equipped"] += sum(hist)
                c["both"] += sum(hist[1:])
                c["short"] += sum(hist[1:3])
                c["ticks"] += sum(i*n for i, n in enumerate(hist))
            elif fields[0] in ("match", "full", "burst"):
                _, seed, arena, mode, points, mixed, result, *_ = fields
                matches[fields[0], mode, int(points)][result] += 1
                if fields[0] in ("full", "burst"):
                    scores[fields[0], mode][arena].append(int(result == "mixed"))
                    if len(fields) > 12 and mode == "turns":
                        opens = mixed == fields[12]
                        opening[fields[0], opens][result] += 1
            elif fields[0] == "shot":
                _, label, seed, mode, gap, points, total, *rest = fields
                if suite == "mixes":
                    # Require two nontrivial damage kinds on both clocks.
                    if sum(x >= 8 for x in loads(rest[3])) >= 2:
                        mixes[int(points)][label, mode] = (int(total), rest[6])
                if label in {"alone", "simple", "powder"}:
                    label = rest[6]
                if label.startswith("pool-"):
                    pools[mode, int(gap), int(points)][seed, label] = int(total)
                shots[mode, int(gap), int(points), label].append(int(total))
            elif fields[0] == "short":
                _, points, types, any_hit, damage, recipe, *extra = fields
                if " " in recipe:
                    short[recipe] = (int(points), int(types), int(any_hit), int(damage))
                if extra:
                    peaks[int(extra[0])] += 1
    for group, games_by_key in sorted(games.items()):
        if len(games_by_key) != 360:
            raise ValueError("incomplete opening comparison")
        outcomes, kos = zip(*games_by_key.values())
        counts = Counter(outcomes)
        print(*group, counts, "opener wins, all and decided",
              round(counts["first"]/360*100, 1),
              round(counts["first"]/(360-counts["draw"])*100, 1), "opening KOs", sum(kos))
    if duels:
        if sorted(duels) != list(range(270)):
            raise ValueError("missing duel")
        for start, end in [(0, 90), (90, 270)]:
            powder, ko = zip(*(duels[i] for i in range(start, end)))
            print(start, end, "powder casts", sum(powder), "knockouts", sum(ko),
                  "95% Wilson", interval(sum(ko), len(ko)))
    for key, values in sorted(shots.items()):
        print(*key, len(values), round(mean(values), 2), min(values), max(values), sep="\t")
    for points, group in sorted(mixes.items()):
        ranked = []
        for label in {name for name, _ in group}:
            if (label, "turns") in group and (label, "live") in group:
                live, recipe = group[label, "live"]
                turns, _ = group[label, "turns"]
                ranked.append((-min(live, turns), -(live + turns), label, live, turns, recipe))
        for _, _, label, live, turns, recipe in sorted(ranked):
            print("mix", points, label, live, turns, recipe, sep="\t")
    for key, counts in sorted(matches.items()):
        print(*key, dict(counts))
    for mode, maps in sorted(scores.items()):
        rates = [mean(values) for values in maps.values()]
        # t(14) for 15 map averages, clustering the swapped games and repeated seeds.
        print(*mode, "map average and approximate 95% half-width", mean(rates),
              2.145 * stdev(rates) / sqrt(len(rates)))
    for group in windows, choices, opening:
        for key, counts in sorted(group.items()):
            print(*key, dict(counts))
    for key, pool in sorted(pools.items()):
        seeds = sorted({seed for seed, _ in pool})
        mixed = [pool[s, "pool-Acid-Lava"] for s in seeds]
        single = [max(pool[s, "pool-Lava-Lava"], pool[s, "pool-Acid-Acid"]) for s in seeds]
        good = sum(m*4 >= b*5 for m, b in zip(mixed, single))
        print("pools", *key, mean(mixed), mean(single), good, "of", len(seeds))
    if short:
        print(len(short), "recipes, most kinds at any damage", max(r[2] for r in short.values()))
        print("same-tick world kinds", sorted(peaks.items()))
        for i in (1, 3):
            def rank(recipe):
                row = short[recipe]
                return -Fraction(row[i], row[0]), -row[3], recipe
            print("types per point" if i == 1 else "damage per point")
            for recipe in sorted(short, key=rank)[:10]:
                row = short[recipe]
                print(recipe, f"{row[i]}/{row[0]}", sep="\t")

    return games


def paired_change(before, after):
    """Percentage-point change in opener wins, paired and clustered by map."""
    if before.keys() != after.keys():
        raise ValueError("different treatments")
    for group, old in sorted(before.items()):
        new = after[group]
        if old.keys() != new.keys():
            raise ValueError("different games")
        maps = defaultdict(list)
        for key, (won, _) in old.items():
            maps[key[1]].append(int(new[key][0] == "first") - int(won == "first"))
        if len(maps) != 15 or any(len(d) != 24 for d in maps.values()):
            raise ValueError("expected 24 games per map")
        rates = [mean(values)*100 for values in maps.values()]
        change = mean(rates)
        error = 2.145 * stdev(rates) / sqrt(15)
        print(*group, "change, 95% interval", *(round(v, 1) for v in
              (change, change-error, change+error)))
        for arena, values in sorted(maps.items()):
            print(arena, sum(values), "of 24")


if __name__ == "__main__":
    batches = [report(Path(arg)) for arg in sys.argv[1:]]
    opening_runs = [games for games in batches if games]
    if len(opening_runs) == 2:
        paired_change(*opening_runs)
