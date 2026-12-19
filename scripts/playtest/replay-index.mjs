#!/usr/bin/env node
// Builds a self-contained replay index + summary for a playtest recordings directory.
//
// Each recording subdirectory (from `seat-ctl.mjs record-pull`) should contain a real
// `<name>.artreplay` download plus summary.json/meta.json/encode-report.json and the MP4.
// Legacy Round 2 directories only have a truncated `replay-code.txt` preview; they are flagged
// clearly instead of being presented as playable replays.
//
// Usage: node scripts/playtest/replay-index.mjs <recordings-dir> [--title "..."] [--out DIR]

import { createHash } from 'node:crypto';
import { mkdir, readFile, readdir, stat, writeFile } from 'node:fs/promises';
import { basename, join, relative, resolve } from 'node:path';

function parseArgs(argv) {
  const opts = { dir: null, title: 'Artificers Playtest Replays', out: null };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === '--title') opts.title = argv[++i] ?? opts.title;
    else if (a === '--out') opts.out = argv[++i];
    else if (!opts.dir) opts.dir = a;
    else throw new Error(`unknown argument: ${a}`);
  }
  if (!opts.dir) throw new Error('usage: replay-index.mjs <recordings-dir> [--title "..."] [--out DIR]');
  return opts;
}

async function readJson(path) {
  try {
    return JSON.parse(await readFile(path, 'utf8'));
  } catch {
    return null;
  }
}

function validateArrp(bytes) {
  if (bytes.length < 20) return { ok: false, error: `too short (${bytes.length} bytes)` };
  if (bytes.length > 4 * 1024 * 1024) return { ok: false, error: `over 4 MiB (${bytes.length} bytes)` };
  if (bytes.subarray(0, 4).toString('ascii') !== 'ARRP') {
    return { ok: false, error: 'missing ARRP magic' };
  }
  const format = bytes.readUInt16LE(4);
  const flags = bytes.readUInt16LE(6);
  const body_len = bytes.readUInt32LE(8);
  if (format !== 1) return { ok: false, error: `unsupported format ${format}` };
  if (flags !== 0) return { ok: false, error: `unexpected flags ${flags}` };
  if (bytes.length !== 12 + body_len + 8) {
    return { ok: false, error: `length mismatch (${bytes.length} vs ${12 + body_len + 8})` };
  }
  return { ok: true, format, flags, body_len };
}

async function scanRecording(root, dirName) {
  const dir = join(root, dirName);
  const [meta, summary, encode, replayInfo] = await Promise.all([
    readJson(join(dir, 'meta.json')),
    readJson(join(dir, 'summary.json')),
    readJson(join(dir, 'encode-report.json')),
    readJson(join(dir, 'replay-info.json')),
  ]);
  const files = await readdir(dir).catch(() => []);
  const replays = [];
  for (const f of files.filter((n) => n.endsWith('.artreplay')).sort()) {
    const path = join(dir, f);
    const bytes = await readFile(path).catch(() => null);
    const st = await stat(path).catch(() => null);
    if (!bytes || !st) {
      replays.push({ file: relative(root, path), bytes: st?.size ?? 0, status: 'unreadable' });
      continue;
    }
    const check = validateArrp(bytes);
    replays.push({
      file: relative(root, path),
      bytes: st.size,
      sha256: createHash('sha256').update(bytes).digest('hex'),
      status: check.ok ? 'ok' : 'invalid',
      ...(check.ok ? { format: check.format, flags: check.flags, body_len: check.body_len } : { error: check.error }),
    });
  }
  const videos = [];
  for (const f of files.filter((n) => n.endsWith('.mp4')).sort()) {
    const st = await stat(join(dir, f)).catch(() => null);
    videos.push({ file: relative(root, join(dir, f)), bytes: st?.size ?? 0 });
  }
  const legacyPreview = files.includes('replay-code.txt');
  let legacyNote = null;
  if (replays.length === 0 && legacyPreview) {
    const text = await readFile(join(dir, 'replay-code.txt'), 'utf8').catch(() => '');
    legacyNote = text.includes('…')
      ? 'Legacy truncated arrp1 preview (not a playable replay); re-capture with save-replay.'
      : 'Legacy preview only (no .artreplay file); re-capture with save-replay.';
  }
  return {
    name: dirName,
    dir: relative(root, dir),
    seat: meta?.seat ?? summary?.seat ?? null,
    viewport: meta?.viewport ?? null,
    touch: meta?.touch ?? null,
    note: meta?.note ?? null,
    started_at: meta?.started_at ?? summary?.started_at ?? null,
    ended_at: summary?.ended_at ?? null,
    duration_s: summary?.duration_s ?? null,
    frame_count: summary?.frame_count ?? null,
    avg_fps: summary?.avg_fps ?? null,
    video: videos[0] ?? null,
    video_codec: encode?.codec ?? null,
    video_width: encode?.width ?? null,
    video_height: encode?.height ?? null,
    replays,
    replay_info: replayInfo,
    legacy_preview: legacyPreview,
    legacy_note: legacyNote,
    status: replays.some((r) => r.status === 'ok')
      ? 'replay-ready'
      : replays.length > 0
        ? 'invalid-replay'
        : legacyNote
          ? 'legacy-preview-only'
          : 'missing-replay',
  };
}

const esc = (s) =>
  String(s ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');

function fmtBytes(n) {
  if (!Number.isFinite(n)) return '—';
  if (n >= 1024 * 1024) return `${(n / (1024 * 1024)).toFixed(2)} MiB`;
  if (n >= 1024) return `${(n / 1024).toFixed(1)} KiB`;
  return `${n} B`;
}

function renderHtml(index) {
  const rows = index.recordings
    .map((r) => {
      const replayLinks = r.replays.length
        ? r.replays
            .map(
              (p) =>
                `<a href="${esc(p.file)}" download>${esc(basename(p.file))}</a> ` +
                `<span class="muted">(${fmtBytes(p.bytes)}, ${p.status}${p.sha256 ? `, sha256 ${p.sha256.slice(0, 12)}…` : ''})</span>`,
            )
            .join('<br>')
        : `<span class="warn">${esc(r.legacy_note ?? 'No .artreplay captured')}</span>`;
      const video = r.video
        ? `<a href="${esc(r.video.file)}">${esc(basename(r.video.file))}</a> <span class="muted">(${fmtBytes(r.video.bytes)})</span>`
        : '<span class="muted">—</span>';
      const pill =
        r.status === 'replay-ready'
          ? '<span class="pill ok">replay-ready</span>'
          : r.status === 'invalid-replay'
            ? '<span class="pill fail">invalid replay</span>'
            : r.status === 'legacy-preview-only'
              ? '<span class="pill warn">legacy preview only</span>'
              : '<span class="pill fail">missing replay</span>';
      return `<tr>
<td><strong>${esc(r.name)}</strong><br><span class="muted">${esc(r.seat ?? '')}${r.viewport ? ` · ${esc(r.viewport)}${r.touch ? ' touch' : ''}` : ''}</span></td>
<td>${pill}</td>
<td>${r.duration_s != null ? `${Number(r.duration_s).toFixed(1)}s` : '—'}<br><span class="muted">${r.frame_count ?? '—'} frames · ${r.avg_fps ?? '—'} fps</span></td>
<td>${replayLinks}</td>
<td>${video}</td>
</tr>`;
    })
    .join('\n');
  return `<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${esc(index.title)}</title>
<style>
:root{--bg:#111317;--panel:#191d24;--panel-alt:#20252f;--border:#2d3442;--text:#e6e9ef;--muted:#9aa4b2;--amber:#e59f3e;--green:#5cc87a;--red:#e05a47;--mono:ui-monospace,SFMono-Regular,Menlo,monospace}
*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--text);font:15px/1.55 system-ui,sans-serif}
.wrap{max-width:1200px;margin:0 auto;padding:32px 20px 56px}
.eyebrow{font:12px var(--mono);letter-spacing:.12em;text-transform:uppercase;color:var(--amber)}
h1{margin:6px 0 8px;font-size:29px}.sub{color:var(--muted);max-width:900px}
.kpis{display:flex;gap:12px;flex-wrap:wrap;margin:18px 0}.kpi{background:var(--panel);border:1px solid var(--border);border-radius:10px;padding:12px 16px;min-width:150px}.kpi b{font-size:23px;color:var(--amber);display:block}.kpi span{color:var(--muted);font-size:12.5px}
table{width:100%;border-collapse:collapse;font-size:13.5px;background:var(--panel);border:1px solid var(--border);border-radius:10px;overflow:hidden}th,td{padding:10px 12px;text-align:left;border-bottom:1px solid var(--border);vertical-align:top}th{background:var(--panel-alt);color:var(--muted);font:12px var(--mono);text-transform:uppercase;letter-spacing:.04em}
a{color:#7dc4ff}a:hover{color:var(--amber)}.muted{color:var(--muted);font-size:12px}.warn{color:var(--amber)}
.pill{font:11.5px var(--mono);padding:2px 8px;border-radius:999px;border:1px solid}.pill.ok{color:var(--green);border-color:rgba(92,200,122,.45);background:rgba(92,200,122,.12)}.pill.warn{color:var(--amber);border-color:rgba(229,159,62,.45);background:rgba(229,159,62,.12)}.pill.fail{color:var(--red);border-color:rgba(224,90,71,.45);background:rgba(224,90,71,.12)}
.note{margin-top:18px;padding:12px 16px;border:1px solid var(--border);border-radius:10px;background:var(--panel);color:var(--muted);font-size:13px}
</style>
</head>
<body><main class="wrap">
<div class="eyebrow">Artificers · Playtest Replays</div>
<h1>${esc(index.title)}</h1>
<p class="sub">Downloadable <code>.artreplay</code> recordings from playtests. Load one in the game via <strong>Runic Simulator → Replays → Open .artreplay</strong> (or the title screen Replay import). Legacy Round 2 <code>replay-code.txt</code> previews are truncated and not playable.</p>
<div class="kpis">
<div class="kpi"><b>${index.totals.recordings}</b><span>recordings</span></div>
<div class="kpi"><b>${index.totals.replay_ready}</b><span>with playable .artreplay</span></div>
<div class="kpi"><b>${index.totals.replay_files}</b><span>.artreplay files</span></div>
<div class="kpi"><b>${fmtBytes(index.totals.replay_bytes)}</b><span>total replay bytes</span></div>
</div>
<table><thead><tr><th>Recording</th><th>Replay status</th><th>Session</th><th>.artreplay</th><th>Video</th></tr></thead>
<tbody>${rows || '<tr><td colspan="5" class="muted">No recording subdirectories found.</td></tr>'}</tbody></table>
<div class="note">Generated ${esc(index.generated_at)} · machine-readable index: <a href="replay-index.json">replay-index.json</a>. Replay files include player names, builds, artwork and the arena, and no seat tokens or connection metadata.</div>
</main></body></html>
`;
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  const root = resolve(opts.dir);
  const entries = (await readdir(root, { withFileTypes: true })).filter((e) => e.isDirectory()).map((e) => e.name).sort();
  const recordings = [];
  for (const name of entries) recordings.push(await scanRecording(root, name));
  const replayFiles = recordings.flatMap((r) => r.replays);
  const index = {
    title: opts.title,
    generated_at: new Date().toISOString(),
    directory: basename(root),
    totals: {
      recordings: recordings.length,
      replay_ready: recordings.filter((r) => r.status === 'replay-ready').length,
      invalid_replay: recordings.filter((r) => r.status === 'invalid-replay').length,
      legacy_preview_only: recordings.filter((r) => r.status === 'legacy-preview-only').length,
      missing_replay: recordings.filter((r) => r.status === 'missing-replay').length,
      replay_files: replayFiles.length,
      replay_bytes: replayFiles.reduce((n, p) => n + (p.bytes ?? 0), 0),
    },
    recordings,
  };
  const outDir = opts.out ? resolve(opts.out) : root;
  await mkdir(outDir, { recursive: true });
  await writeFile(join(outDir, 'replay-index.json'), JSON.stringify(index, null, 2) + '\n', 'utf8');
  await writeFile(join(outDir, 'replay-index.html'), renderHtml(index), 'utf8');
  console.log(
    `replay-index: ${recordings.length} recordings (${index.totals.replay_ready} replay-ready, ` +
      `${index.totals.invalid_replay} invalid, ${index.totals.legacy_preview_only} legacy-preview-only, ` +
      `${index.totals.missing_replay} missing) -> ${join(outDir, 'replay-index.html')}`,
  );
}

main().catch((err) => {
  console.error(`replay-index error: ${err.message}`);
  process.exit(1);
});
