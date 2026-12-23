"""Prepares the element sound clips for the browser build and the native build.

Usage: python scripts/prepare_element_clips.py <clip table> [<browser folder> <native folder>]

The clip table is a JSON file. Source paths are relative to it:
  {"clips": {"splash_1": {"source": "w.wav", "start_s": 0, "length_s": null, "gain_db": 0},
             "lava_loop": {"source": "l.wav", "start_s": 0.3, "length_s": 8.2, "loop": true}}}
Add "seamless": true to a loop that already repeats without a click. Add "channels": 1 to a loop
with a mono source.

Each clip of content/element-sounds.ron must be in the table. One-shots become mono files and
loops become stereo files. A loop gets a crossfade of its end into its start. The program writes
Ogg Opus files at 48 kHz with a content hash in the name, and manifest.json, to the browser folder
(web/sfx). It writes mono Ogg Vorbis files to the native folder (crates/client/assets/sfx).
It needs ffmpeg and numpy.
"""
import hashlib
import json
import re
import subprocess
import sys
from pathlib import Path

import numpy as np

RATE = 48_000
CROSSFADE_S = 0.25
EDGE_FADE_S = 0.002
END_FADE_S = 0.05
MAX_DOWNLOAD_BYTES = 900 * 1024
MAX_DECODED_BYTES = 20 * 1024 * 1024
ROOT = Path(__file__).resolve().parent.parent
SOUNDS = ROOT / "content" / "element-sounds.ron"


def run(args, data=None):
    return subprocess.run(args, input=data, check=True, capture_output=True).stdout


def read(source, channels, start_s, length_s):
    raw = run(["ffmpeg", "-v", "error", "-i", str(source), "-ac", str(channels),
               "-ar", str(RATE), "-f", "f32le", "-"])
    samples = np.frombuffer(raw, "<f4").astype(float).reshape(-1, channels)
    first = round(start_s * RATE)
    last = len(samples) if length_s is None else first + round(length_s * RATE)
    if last > len(samples) or last - first < RATE // 10:
        raise SystemExit(f"{source}: the start and the length do not agree with the file")
    return samples[first:last].copy()


def seamless(x):
    """Mixes the end of the loop into its start, with constant power."""
    n = round(CROSSFADE_S * RATE)
    up = np.sin(np.linspace(0, np.pi / 2, n))[:, None]
    body = x[:-n].copy()
    body[:n] = body[:n] * up + x[-n:] * up[::-1]
    return body


def faded(x):
    up, down = round(EDGE_FADE_S * RATE), min(len(x) // 2, round(END_FADE_S * RATE))
    x[:up] *= np.linspace(0, 1, up)[:, None]
    x[-down:] *= np.linspace(1, 0, down)[:, None]
    return x


def encode(x, codec):
    return run(["ffmpeg", "-v", "error", "-f", "f32le", "-ar", str(RATE), "-ac", str(x.shape[1]),
                "-i", "-", *codec, "-map_metadata", "-1", "-fflags", "+bitexact",
                "-flags:a", "+bitexact", "-f", "ogg", "-"], x.astype("<f4").tobytes())


def main(table_path, browser, native):
    table = json.loads(table_path.read_text("utf-8"))["clips"]
    names = re.findall(r'\(name: "(\w+)", role:', SOUNDS.read_text("utf-8"))
    if set(names) != set(table):
        raise SystemExit(f"the table and {SOUNDS.name} differ: {sorted(set(names) ^ set(table))}")
    files, native_files, manifest, decoded = {}, {}, {}, 0
    for name in names:
        clip = table[name]
        loop = clip.get("loop", False)
        channels = clip.get("channels", 2) if loop else 1
        x = read(table_path.parent / clip["source"], channels, clip.get("start_s", 0),
                 clip.get("length_s"))
        if not loop:
            x = faded(x)
        elif not clip.get("seamless", False):
            x = seamless(x)
        x = x * 10 ** (clip.get("gain_db", 0) / 20)
        peak = np.abs(x).max()
        if not 0.01 < peak <= 1:
            raise SystemExit(f"{name}: the peak level is {20 * np.log10(peak + 1e-9):.1f} dB")
        opus = encode(x, ["-c:a", "libopus", "-b:a", "96k" if channels == 2 else "64k"])
        native_files[f"{name}.ogg"] = encode(x.mean(axis=1, keepdims=True),
                                             ["-c:a", "libvorbis", "-q:a", "5"])
        file = f"{name}-{hashlib.sha256(opus).hexdigest()[:10]}.opus"
        files[file] = opus
        manifest[name] = {"file": file, "duration_s": round(len(x) / RATE, 6)}
        if loop:
            manifest[name] |= {"loop_start_s": 0, "loop_end_s": round(len(x) / RATE, 6)}
        decoded += len(x) * channels * 4
        print(f"{name:16} {len(x) / RATE:6.2f} s {len(opus) / 1024:6.1f} KB "
              f"peak {20 * np.log10(peak):6.1f} dB")
    size = sum(map(len, files.values()))
    print(f"total {size / 1024:.0f} KB, decoded {decoded / 1024 / 1024:.1f} MB, "
          f"native {sum(map(len, native_files.values())) / 1024:.0f} KB")
    if size > MAX_DOWNLOAD_BYTES or decoded > MAX_DECODED_BYTES:
        raise SystemExit("the clips are larger than the limits")
    for folder, group in ((browser, files), (native, native_files)):
        folder.mkdir(parents=True, exist_ok=True)
        for old in [*folder.glob("*.opus"), *folder.glob("*.ogg")]:
            old.unlink()
        for file, data in group.items():
            (folder / file).write_bytes(data)
    text = json.dumps({"clips": manifest}, indent=2) + "\n"
    (browser / "manifest.json").write_text(text, "utf-8", newline="\n")


if __name__ == "__main__":
    if len(sys.argv) not in (2, 4):
        raise SystemExit(__doc__)
    folders = sys.argv[2:] or [ROOT / "web/sfx", ROOT / "crates/client/assets/sfx"]
    main(Path(sys.argv[1]), *map(Path, folders))
