#!/usr/bin/env node
// Encodes a playtest-seat CDP screencast recording directory into a browser-ready H.264 MP4,
// verifies it with ffprobe, and extracts 3 sanity-check keyframes (start/mid/end).

import { execFile } from 'node:child_process';
import { readFile, stat, writeFile } from 'node:fs/promises';
import { basename, join, resolve } from 'node:path';
import { promisify } from 'node:util';

const execFileAsync = promisify(execFile);

async function runBin(bin, args, timeoutMs = 300_000) {
  const { stdout, stderr } = await execFileAsync(bin, args, {
    maxBuffer: 16 * 1024 * 1024,
    timeout: timeoutMs,
  });
  return { stdout, stderr };
}

async function main() {
  const recDirArg = process.argv[2];
  if (!recDirArg) {
    throw new Error('usage: encode-recording.mjs <recording-dir> [--crf 23] [--fps 24]');
  }
  let crf = 23;
  let fps = 24;
  for (let i = 3; i < process.argv.length; i++) {
    if (process.argv[i] === '--crf') crf = Number(process.argv[++i]);
    else if (process.argv[i] === '--fps') fps = Number(process.argv[++i]);
  }

  const recDir = resolve(recDirArg);
  const name = basename(recDir);
  const ffmpeg = process.env.FFMPEG_BIN || 'ffmpeg';
  const ffprobe = process.env.FFPROBE_BIN || 'ffprobe';

  const rawFrames = await readFile(join(recDir, 'frames.jsonl'), 'utf8');
  const frames = rawFrames
    .split('\n')
    .filter((l) => l.trim().length > 0)
    .map((l) => JSON.parse(l))
    .sort((a, b) => a.idx - b.idx);

  if (frames.length < 2) {
    throw new Error(`not enough frames to encode (${frames.length}) in ${recDir}`);
  }

  const lines = ['ffconcat version 1.0'];
  let totalDur = 0;
  for (let i = 0; i < frames.length; i++) {
    const cur = frames[i];
    const next = frames[i + 1];
    let dt = 1.5;
    if (next) {
      if (
        typeof cur.cdp_ts === 'number' &&
        typeof next.cdp_ts === 'number' &&
        next.cdp_ts > cur.cdp_ts &&
        next.cdp_ts - cur.cdp_ts < 30
      ) {
        dt = next.cdp_ts - cur.cdp_ts;
      } else {
        dt = (next.wall_ms - cur.wall_ms) / 1000;
      }
      dt = Math.max(0.02, Math.min(5.0, dt));
    }
    totalDur += dt;
    const fpath = join(recDir, 'frames', cur.file).replace(/'/g, `'\\''`);
    lines.push(`file '${fpath}'`);
    lines.push(`duration ${dt.toFixed(4)}`);
  }
  // ffmpeg concat demuxer requires repeating the final file line so its duration is applied.
  const lastPath = join(recDir, 'frames', frames.at(-1).file).replace(/'/g, `'\\''`);
  lines.push(`file '${lastPath}'`);

  const concatPath = join(recDir, 'concat.txt');
  await writeFile(concatPath, lines.join('\n') + '\n', 'utf8');

  const outMp4 = join(recDir, `${name}.mp4`);
  const encodeOnce = async (targetCrf) => {
    await runBin(ffmpeg, [
      '-y',
      '-hide_banner',
      '-loglevel', 'error',
      '-f', 'concat',
      '-safe', '0',
      '-i', concatPath,
      '-vf', 'scale=trunc(iw/2)*2:trunc(ih/2)*2,format=yuv420p',
      '-fps_mode', 'cfr',
      '-r', String(fps),
      '-c:v', 'libx264',
      '-preset', 'fast',
      '-crf', String(targetCrf),
      '-pix_fmt', 'yuv420p',
      '-color_range', 'tv',
      '-movflags', '+faststart',
      outMp4,
    ]);
  };

  await encodeOnce(crf);
  let st = await stat(outMp4);
  if (st.size > 180 * 1024 * 1024 && crf < 28) {
    crf = 28;
    await encodeOnce(crf);
    st = await stat(outMp4);
  }

  const { stdout: probeRaw } = await runBin(ffprobe, [
    '-v', 'error',
    '-show_format',
    '-show_streams',
    '-of', 'json',
    outMp4,
  ], 30_000);
  const probe = JSON.parse(probeRaw);
  const vstream = (probe.streams ?? []).find((s) => s.codec_type === 'video') ?? {};
  const dur = Number(probe.format?.duration ?? totalDur);

  // Extract 3 verification keyframes (start, middle, end).
  const thumbs = [
    ['thumb_start.png', Math.max(0.5, dur * 0.1)],
    ['thumb_mid.png', Math.max(0.5, dur * 0.5)],
    ['thumb_end.png', Math.max(0.5, dur * 0.92)],
  ];
  for (const [fname, ts] of thumbs) {
    await runBin(ffmpeg, [
      '-y',
      '-hide_banner',
      '-loglevel', 'error',
      '-ss', ts.toFixed(2),
      '-i', outMp4,
      '-frames:v', '1',
      join(recDir, fname),
    ], 30_000).catch(() => {});
  }

  const report = {
    name,
    mp4: outMp4,
    size_bytes: st.size,
    size_mb: Number((st.size / (1024 * 1024)).toFixed(2)),
    source_frames: frames.length,
    source_avg_fps: dur > 0 ? Number((frames.length / dur).toFixed(2)) : 0,
    duration_s: Number(dur.toFixed(2)),
    codec: vstream.codec_name ?? 'unknown',
    pix_fmt: vstream.pix_fmt ?? 'unknown',
    width: vstream.width ?? 0,
    height: vstream.height ?? 0,
    r_frame_rate: vstream.r_frame_rate ?? String(fps),
    crf,
    thumbs: thumbs.map((t) => t[0]),
  };

  await writeFile(join(recDir, 'encode-report.json'), JSON.stringify(report, null, 2) + '\n', 'utf8');
  console.log(JSON.stringify(report, null, 2));
}

main().catch((err) => {
  console.error(`encode-recording error: ${err.message}`);
  process.exit(1);
});
