#!/usr/bin/env python3
"""Summarize powder45 Simulations results. From the repository root, give paths to
all.txt, with a standalone + between builds. A build may have separate range and
league files. Verify complete panels and paired keys before reporting results."""
import json
import sys
from collections import Counter
from pathlib import Path
from statistics import mean, median

GUN = "ball element:Gunpowder explosive"
MIX = [GUN + " on_impact liquid:" + element for element in ["Lava", "Acid"]]
PLAIN = "ball explosive"
ROSTER = Path("playtests/league/sonnet-s1/round-4-entries.json")
BOOKS = {b["name"]: b for b in json.loads(ROSTER.read_text())}
MODES = [
    ("turns", "still", "first"),
    ("turns", "still", "hp"),
    ("turns", "walk", "hp"),
    ("live", "still", "hp"),
    ("live", "walk", "hp"),
    ("live", "immediate", "hp"),
]


def read(files, reference):
    counts = {"shots": 216, "barrels": 96, "duels": 90, "tables": 180}
    data = {k: {} for k in counts}
    for path in files:
        with Path(path).open() as stream:
            print(next(stream).strip())
            for line in stream:
                if line.startswith("== ") and "(exit 0," not in line:
                    raise ValueError(line)
                if not line.startswith("{"):
                    continue
                row = json.loads(line)
                if "shot" in row:
                    group = "shots"
                    key = row["shot"], row["gap"], row["seed"]
                elif "barrel" in row:
                    group = "barrels"
                    key = row["barrel"], row["mark"], row["offset"]
                else:
                    group = "tables" if "table" in row else "duels"
                    key = row["map"], row["seed"], tuple(row["seats"])
                    assert not row["denied"]
                assert key not in data[group], key
                data[group][key] = row
    for name, rows in data.items():
        assert len(rows) == counts[name], (name, len(rows))
        assert reference.setdefault(name, set(rows)) == set(rows), name
    keys = {key for key, row in data["barrels"].items() if row["hit"]}
    assert reference.setdefault("contacts", keys) == keys
    return data


def tag(book, index):
    source = BOOKS[book]
    if source.get("jobs", {}).get(str(index + 1), {}).get("job", "shot") != "shot":
        return "job"
    text = source["spells"][index]
    if "Gunpowder" in text:
        for extra in ["Lava", "Acid"]:
            if extra in text:
                return "powder+" + extra
        return "powder"
    return "Lava" if "Lava" in text or "volcano" in text else "other"


def league(data):
    duels = list(data["duels"].values())
    print("finished on turn one", sum(g["turns"] == 1 for g in duels), "of", len(duels))
    casts, hp, kos = Counter(), Counter(), Counter()
    for game in data["tables"].values():
        for seat, name in enumerate(game["seats"]):
            for slot, n in enumerate(game["casts"][seat]):
                group = tag(name, slot)
                casts[group] += n
                hp[group] += game["damage"][seat][slot]
        for fall in game["falls"]:
            seat = fall["by"]
            if seat is not None and seat != fall["seat"]:
                slot = fall["shortcut"]
                group = tag(game["seats"][seat], slot - 1) if slot else "unknown"
                kos[group] += 1
    powder = sum(v for k, v in kos.items() if k.startswith("powder"))
    print("powder KOs", powder, "of", kos.total(), f"({100*powder/kos.total():.2f}%)")
    for name in ["powder", "powder+Lava", "powder+Acid", "Lava"]:
        rate = hp[name] / casts[name]
        print(name, casts[name], "shots", f"{rate:.2f} HP, {rate*casts['powder']/hp['powder']:.3f}x")


def throws(name, distances):
    band = sum(60 <= x <= 150 for x in distances)
    print(name, f"{band}/{len(distances)} in band, median {median(distances)},",
          "under 10 px", sum(x < 10 for x in distances), "all", sorted(distances))


def report(data):
    for kind in ["keg", "trail"]:
        contacts = [r for r in data["barrels"].values() if r["barrel"] == kind and r["hit"]]
        throws(kind, [r["peak"] for r in contacts])
    shots = data["shots"]
    recipes = sorted({key[0] for key in shots})
    primary = [shots[k] for k in sorted(shots) if k[0] == GUN]
    for mode in ["turns", "live"]:
        throws(mode, [r[mode]["still"]["peak"] for r in primary])
        print("original marks", [r[mode]["still"]["peak"] for r in primary if r["seed"] == 2])
    for mode, motion, stat in MODES:
        values = {}
        dpp = {}
        for recipe in recipes:
            cases = [shots[k] for k in sorted(shots) if k[0] == recipe]
            values[recipe] = [r[mode][motion][stat] for r in cases]
            dpp[recipe] = mean(values[recipe]) / cases[0]["points"]
        peer = max((k for k in dpp if k not in [GUN, *MIX]), key=dpp.get)
        print(mode, motion, stat, "powder HP per point", round(dpp[GUN], 3),
              "versus best", peer, round(dpp[GUN]/dpp[peer], 3),
              "versus plain", round(dpp[GUN]/dpp[PLAIN], 3))
        for recipe in [GUN, *MIX]:
            v = values[recipe]
            print(recipe, "mean HP", round(mean(v), 2), "ratio", round(sum(v)/sum(values[GUN]), 3),
                  "40/100/220", [round(mean(v[i:i+8]), 2) for i in [0, 8, 16]], "seed 2", v[::8])
    league(data)


if __name__ == "__main__":
    builds = [[]]
    for arg in sys.argv[1:]:
        if arg == "+":
            builds.append([])
        else:
            builds[-1].append(arg)
    paired = {}
    for files in builds:
        report(read(files, paired))
