#!/usr/bin/env python3
"""Owner-only reader for playtest feedback. The public relay has no read API.

Pass a path to a restricted, read-only Tigris credentials file, never a key
on the command line. By default only counts reach the terminal. An optional
offline HTML inbox can be saved outside the project in a private directory.
"""
from __future__ import annotations

import argparse
from datetime import datetime, timezone
from hashlib import sha256
import hmac
from html import escape
import http.client
import json
import os
from pathlib import Path
import re
import stat
import sys
import tempfile
from urllib.parse import urlencode, quote
import xml.etree.ElementTree as ET

HOST = 'fly.storage.tigris.dev'
PREFIX = 'feedback/v1/'
KEY = re.compile(r'feedback/v1/[0-9]{10}-[0-9a-f]{32}\.json')
REPO = Path(__file__).resolve().parent.parent
KINDS = {'bug': 'Bug', 'idea': 'Idea', 'other': 'Other'}
AREAS = {'lab': 'Lab', 'spellcraft': 'Spellcraft', 'canvas': 'World Canvas',
         'wardrobe': 'Wardrobe', 'practice': 'Practice', 'match': 'Match',
         'results': 'Results', 'lobby': 'Lobby', 'replay': 'Replay', 'other': 'Other'}


class InboxError(Exception):
    """Fixed operator diagnostics only. Never propagate server data."""


def require(ok, notice='Unexpected inbox data.'):
    if not ok:
        raise InboxError(notice)


def private_path(path: Path, *, present: bool):
    path = path.expanduser().absolute()
    require(not path.resolve().is_relative_to(REPO) and not path.is_symlink(),
            'Use a file outside the checkout and do not use a symbolic link.')
    if present or path.exists():
        info = path.lstat()
        require(stat.S_ISREG(info.st_mode) and info.st_uid == os.getuid()
                and not (info.st_mode & 0o077), 'File must be private to the current user.')
    return path


def read_credentials(path: Path):
    path = private_path(path, present=True)
    require(path.stat().st_size < 4096)
    fields = dict(row.split('=', 1) for row in path.read_text(encoding='utf-8').splitlines() if row)
    require(fields.get('AWS_ENDPOINT_URL_S3', '').rstrip('/') == 'https://' + HOST)
    require(re.fullmatch('artificers-feedback-[a-f0-9]{12}', fields.get('BUCKET_NAME', '')))
    require(re.fullmatch('[a-zA-Z0-9_-]{8,128}', fields.get('AWS_ACCESS_KEY_ID','')))
    require(16 <= len(fields.get('AWS_SECRET_ACCESS_KEY','')) <= 256)
    return fields


class Reader:
    def __init__(self, path: Path):
        self.credentials = read_credentials(path)

    def fetch(self, key='', query=None, maximum=8192):
        require(not key or KEY.fullmatch(key))
        c = self.credentials
        path = '/' + c['BUCKET_NAME'] + ('/' + key if key else '')
        args = urlencode(sorted((query or {}).items()), quote_via=quote, safe='-_.~')
        stamp = datetime.now(timezone.utc).strftime('%Y%m%dT%H%M%SZ')
        scope = stamp[:8] + '/auto/s3/aws4_request'
        hashed = sha256(b'').hexdigest()
        headers = {'host': HOST, 'x-amz-content-sha256': hashed, 'x-amz-date': stamp}
        signed = ';'.join(sorted(headers))
        lines = ''.join(f'{k}:{headers[k]}\n' for k in sorted(headers))
        request = '\n'.join(['GET', path, args, lines, signed, hashed])
        to_sign = '\n'.join(['AWS4-HMAC-SHA256', stamp, scope, sha256(request.encode()).hexdigest()])
        signing = ('AWS4' + c['AWS_SECRET_ACCESS_KEY']).encode()
        for segment in scope.split('/') + [to_sign]:
            signing = hmac.digest(signing, segment.encode(), 'sha256')
        headers['authorization'] = ('AWS4-HMAC-SHA256 Credential=' + c['AWS_ACCESS_KEY_ID'] +
                                    '/' + scope + ', SignedHeaders=' + signed + ', Signature=' + signing.hex())
        conn = http.client.HTTPSConnection(HOST, timeout=10)
        try:
            conn.request('GET', path + ('?' + args if args else ''), headers=headers)
            response = conn.getresponse()
            require(response.status == 200, 'The private store did not return the requested data.')
            data = response.read(maximum + 1)
            require(len(data) <= maximum)
            return data
        finally:
            conn.close()

    def keys(self):
        params = {'list-type':'2','prefix':PREFIX,'max-keys':'1000'}
        result = set()
        for _ in range(32):
            data = self.fetch(query=params, maximum=1024 * 1024)
            require(b'<!' not in data)
            root = ET.fromstring(data)
            require(root.tag.split('}')[-1] == 'ListBucketResult')
            for entry in root.findall('.//{*}Contents'):
                name = entry.findtext('{*}Key', '')
                if KEY.fullmatch(name):
                    result.add(name)
            if root.findtext('{*}IsTruncated') != 'true':
                return sorted(result, reverse=True)
            token = root.findtext('{*}NextContinuationToken', '')
            require(0 < len(token) < 4096 and token != params.get('continuation-token'))
            params['continuation-token'] = token
        raise InboxError('The inbox exceeds 32 pages. Archive older reports in the private store before refreshing.')


def render_report(name, body):
    require(KEY.fullmatch(name))
    row = json.loads(body)
    require(row['version'] == 1 and type(row['submitted_at']) is int)
    when = datetime.fromtimestamp(row['submitted_at'], timezone.utc)
    note = row['note']
    kind = note['kind']
    text = note['message']
    require(kind in KINDS and isinstance(text,str) and 0 < len(text) <= 1200)
    location = []
    if 'details' in note:
        info = note['details']
        location.append(AREAS[info['area']])
        location.append({'touch':'Touch','desktop':'Desktop'}[info['layout']])
        if 'build' in info:
            require(re.fullmatch('[a-fA-F0-9]{6,16}',info['build']))
            location.append('Build ' + info['build'])
    meta = ' · '.join([when.strftime('%d %b %Y, %H:%M UTC')] + location)
    return (f'<article class="{kind}"><header><strong>{KINDS[kind]}</strong>'
            f'<time>{escape(meta)}</time><small>#{name[-13:-5]}</small></header>'
            f'<p dir="auto">{escape(text)}</p></article>')


def inbox(reader, names):
    rows = []
    skipped = 0
    for name in names:
        data = reader.fetch(key=name)
        try:
            rows.append(render_report(name, data))
        except (InboxError, ValueError, KeyError, TypeError, OverflowError, OSError, RecursionError):
            skipped += 1
    when = datetime.now(timezone.utc).strftime('%d %b %Y · %H:%M UTC')
    cards = ''.join(rows) or '<p class="empty">No feedback yet.</p>'
    note = f' · {skipped} unreadable' if skipped else ''
    return f'''<!doctype html>
<html lang="en"><meta charset="UTF-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="referrer" content="no-referrer">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
<title>Artificers · Private playtest inbox</title>
<style>
*{{box-sizing:border-box}}body{{margin:0;background:#0c141e;color:#f6ebd7;font:16px/1.55 system-ui,sans-serif}}
main{{width:min(90%,51rem);margin:4rem auto}}h1{{color:#f4ca82;line-height:1.1;font:normal clamp(34px,6vw,54px) Georgia,serif;margin:.25rem 0}}
b{{letter-spacing:.16em;color:#65d4c6;font-size:14px}}aside,small,time{{color:#b1bdc8;font-size:14px}}
aside{{margin:0 0 1.8rem}}article{{border:1px solid #3a4760;border-top-color:#937343;background:#162335;padding:1.2rem;margin:1rem 0;border-radius:5px}}
header{{display:flex;align-items:baseline;flex-wrap:wrap;gap:.6rem}}small{{margin-left:auto;font:14px monospace}}
p{{margin:.8rem 0 .25rem;white-space:pre-wrap;overflow-wrap:anywhere;unicode-bidi:plaintext}}
strong{{color:#ecc385}}.idea strong{{color:#62decf}}.bug strong{{color:#ff9b77}}
input{{position:absolute;clip-path:inset(50%);height:1px;width:1px}}
label{{display:inline-block;min-height:44px;padding:.55rem .9rem;cursor:pointer;border-radius:4px}}
:checked+label{{color:#13202a;background:#f4ca82}}:focus-visible+label{{outline:2px solid #65d4c6}}
#bug:checked~article:not(.bug),#idea:checked~article:not(.idea),#other:checked~article:not(.other){{display:none}}
</style>
<main><b>ARTIFICERS · PRIVATE</b><h1>Playtest inbox</h1>
<aside>{len(rows)} reports shown{note} · {when}</aside>
<input type="radio" name="kind" id="all" checked><label for="all">All</label>
<input type="radio" name="kind" id="bug"><label for="bug">Bugs</label>
<input type="radio" name="kind" id="idea"><label for="idea">Ideas</label>
<input type="radio" name="kind" id="other"><label for="other">Other</label>
{cards}</main></html>'''


def save_page(path: Path, document: str, credentials: Path):
    path = private_path(path, present=False)
    require(path.suffix == '.html' and path.resolve() != credentials.expanduser().resolve(),
            'Choose a separate .html output file.')
    path.parent.mkdir(mode=0o700,parents=True,exist_ok=True)
    folder = path.parent.stat()
    require(folder.st_uid == os.getuid() and not folder.st_mode & 0o077,
            'The report directory must be private to the current user.')
    # Only replace an existing generated page. The credential is never a destination.
    if path.exists():
        with path.open('rb') as f:
            require(b'<title>Artificers \xc2\xb7 Private playtest inbox</title>' in f.read(1024),
                    'Refusing to overwrite a different file.')
    with tempfile.NamedTemporaryFile('w',dir=path.parent,delete=False,encoding='utf-8') as temp:
        temp.write(document)
    os.replace(temp.name,path)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--credentials',required=True,type=Path)
    parser.add_argument('--limit',default=100,type=int)
    parser.add_argument('--html',type=Path,help='Write a private snapshot of the latest reports.')
    args = parser.parse_args()
    require(1 <= args.limit <= 500, 'Choose a limit from 1 to 500.')
    reader = Reader(args.credentials)
    names = reader.keys()
    print(f'Private Artificers inbox: {len(names)} notes.')
    if args.html:
        save_page(args.html,inbox(reader,names[:args.limit]),args.credentials)
        print('Private inbox saved.')


if __name__ == '__main__':
    try:
        main()
    except InboxError as e:
        sys.exit(str(e))
    except Exception:
        sys.exit('Could not read the private inbox. Verify the reader file and connection.')
