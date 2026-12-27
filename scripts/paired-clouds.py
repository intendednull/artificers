#!/usr/bin/env python3
"""Compare Simulations all.txt downloads, reference first. Each input is a complete run."""
from collections import Counter, defaultdict
from json import loads
from pathlib import Path
from statistics import mean, stdev
from math import sqrt
import sys


def read(path):
    result = defaultdict(dict)
    with Path(path).open() as stream:
        print(next(stream).strip(), file=sys.stderr)
        for line in stream:
            if line.startswith("== ") and "(exit 0," not in line:
                raise ValueError(line)
            f = line.strip().split("\t")
            if f[0] == "cloud":
                _, seed, mode, price, element, family, damage, kinds, recipe = f
                key = mode, element, family, int(price)
                sample = (seed, recipe)
                value = int(damage), loads(kinds)
            elif f[0] == "bout":
                _, tag, mode, seed, arena, side, opponent, outcome, ko, *extra = f
                key = mode, tag
                sample = seed, arena, side, opponent
                value = outcome, int(ko == "true"), int(extra[0]), loads(extra[3])
            else:
                continue
            if sample in result[key]:
                raise ValueError(f"duplicate {key}, {sample}")
            result[key][sample] = value
    if not result:
        raise ValueError("no samples")
    for key, group in result.items():
        if len(key) == 4:
            assert len(group) == 8, key
        else:
            assert len(group) == (360 if key[0] == "turns" else 180)
            for seed, arena, side, opponent in group:
                assert (seed, arena, str(1-int(side)), opponent) in group
    return result


def share(group):
    c = Counter(g[0] for g in group.values())
    return c["win"] / (c["win"]+c["loss"])


def compare(ref, new):
    for key, rows in sorted(new.items()):
        if key not in ref:
            print("control", *key, Counter(r[0] for r in rows.values()),
                  round(share(rows)*100, 2), sum(r[1] for r in rows.values()))
            continue
        old = ref[key]
        if old.keys() != rows.keys():
            raise ValueError(f"unpaired {key}")
        if len(key) == 4:
            price = key[3]
            before, after = (mean(v[0] for v in g.values()) for g in (old, rows))
            pct = 100*(after/before-1) if before else None
            drift = [rows[s][0] - old[s][0] for s in rows]
            world = [round(mean(rows[s][1][j]-old[s][1][j] for s in rows), 2) for j in range(5)]
            print(*key, round(before/price, 3), round(after/price, 3),
                  round(pct, 2) if pct is not None else "n/a", min(drift), max(drift), world)
        else:
            # Paired ratio influence by map. Include both seat orders in every cluster.
            def influence(g):
                p = share(g)
                n = sum(v[0] != "draw" for v in g.values())
                v = defaultdict(float)
                for (_, arena, _, _), (win, *_) in g.items():
                    if win != "draw":
                        v[arena] += ((win == "win")-p)/n
                return v
            u, v = influence(old), influence(rows)
            delta = [1500*(v[m]-u[m]) for m in sorted(v.keys() | u.keys())]
            stats = []
            for g in (old, rows):
                c = Counter(v[0] for v in g.values())
                stats.append((c["win"], c["loss"], c["draw"], round(100*share(g), 2),
                              sum(x[1] for x in g.values())))
            print(*key,*stats,round(100*(share(rows)-share(old)), 2),
                  round(2.145*stdev(delta)/sqrt(15), 2))


def shots(ref, new):
    print("| Mode | Cloud | Delivery | 42 pts | 64 pts | 100 pts |")
    print("| --- | --- | --- | ---: | ---: | ---: |")
    for mode in ("turns", "live"):
        for element in ("Acid", "Electricity", "Slime", "Fire"):
            for family in ("alone", "bolt", "pool", "steam", "flame"):
                row = [mode, element, family]
                for price in (42, 64, 100):
                    key = mode, element, family, price
                    if ref[key].keys() != new[key].keys():
                        raise ValueError(f"unpaired {key}")
                    a, b = [mean(v[0] for v in group[key].values())/price for group in (ref, new)]
                    row.append(f"{a:.3f}" if a == b else f"{a:.3f} → {b:.3f}")
                print("| " + " | ".join(row) + " |")


if __name__ == "__main__":
    args = sys.argv[1:]
    table = args[0] == "--table"
    if table:
        args = args[1:]
    base = read(args[0])
    for name in args[1:]:
        (shots if table else compare)(base, read(name))
