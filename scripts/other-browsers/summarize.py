"""Summarize the memory job's JSON lines without logging app messages."""
import json
import sys
from collections import defaultdict
from pathlib import Path

for filename in sys.argv[1:]:
    by_scale = defaultdict(list)
    for line in Path(filename).read_text().splitlines():
        if line.startswith('{'):
            row = json.loads(line)
            by_scale[row['variant']].append(row)
    if not by_scale:
        raise SystemExit('No samples in ' + filename)
    for scale, rows in by_scale.items():
        print(Path(filename).parent.name, scale, len(rows), 'samples')
        peak = max(rows, key=lambda row: row['total'])
        print({key: peak[key] for key in ['viewport','canvas','rgba','wasm','total','peak','unknown']})
        print('Top groups', list(peak['groups'].items())[:9])
        print('Events', [(r['ms'],r['event']) for r in rows if r['event'] != 'sample'])
        print('MiB each sample', ' '.join(str(round(r['total']/1048576,1)) for r in rows))
