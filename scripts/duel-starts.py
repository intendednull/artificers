#!/usr/bin/env python3
"""Read opening_advantage Simulations artifacts (one or more all.txt files)."""
from collections import Counter, defaultdict
from math import sqrt
from pathlib import Path
from statistics import mean, stdev
import sys


def report(paths):
    games = defaultdict(dict)
    sides = defaultdict(Counter)
    for path in paths:
        for line in Path(path).read_text().splitlines():
            if line.startswith("== ") and "(exit 0," not in line:
                raise ValueError(line)
            fields = line.split("\t")
            if fields[0] == "game":
                _, arena, x, y, error, seed, a, b, winner, turns, ko = fields
                group = games[arena, int(x), int(y), error]
                if (seed, a, b) in group:
                    raise ValueError("duplicate duel")
                group[seed, a, b] = (winner, int(turns), ko == "true")
            elif fields[0] == "side":
                _, arena, mode, seed, swap, side = fields
                sides[arena, mode][side] += 1

    for key, rows in sorted(games.items()):
        for seed, a, b in rows:
            if (seed, b, a) not in rows:
                raise ValueError(f"{key} missing swap, seed {seed}")
        outcomes, lengths, kos = zip(*rows.values())
        counts = Counter(outcomes)
        print(*key, len(rows), counts["first"], counts["second"], counts["draw"],
              round(mean(lengths), 1), sum(kos), round(counts["first"] * 100 / len(rows), 2),
              sep="\t")
    for key, counts in sorted(sides.items()):
        print(*key, counts["left"], counts["right"], counts["draw"], sep="\t")

    # Aggregate both seat orders by seed when estimating uncertainty.
    for arena, x, y, error in sorted(games):
        for m, u, v, e in sorted(games):
            if arena != m or error != e or (x, y) >= (u, v):
                continue
            left, right = games[arena, x, y, error], games[m, u, v, e]
            if left.keys() != right.keys():
                continue
            diffs = defaultdict(list)
            for k in left:
                diffs[k[0]].append(int(right[k][0] == "first") - int(left[k][0] == "first"))
            changes = [100 * mean(d) for d in diffs.values()]
            print("change", arena, (x, y), "to", (u, v), error, len(changes),
                  round(mean(changes), 2), "pp, paired SE", round(stdev(changes)/sqrt(len(changes)), 2))


if __name__ == "__main__":
    report(sys.argv[1:])
