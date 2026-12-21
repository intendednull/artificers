#!/usr/bin/env node
// A small model of the Live Trial input path, for docs/handoff/tick-stamped-inputs.md: one player's
// sparse controls over TCP, the room's two-tick bundles, and the log back over TCP. It compares today's
// arrival order with tick-stamped inputs at several lead margins. Virtual time, one core, seconds to run.
//
//   node scripts/live-input-model.mjs [--seeds 8] [--secs 1800]
//
// The player taps a direction (0.4-1.5 s down, 0.4-1 s up) and casts every 0.5-1.5 s. Changes and casts
// leave at once and held controls repeat 50 ms after the last send. One-way delay is RTT/2 +/- 5 ms. A lost
// message is resent one round trip after the next delivered one was sent (RACK), or after RTT + 200 ms.
// Not modelled: lost acknowledgements, the congestion window, frame sampling and the client's play-out
// buffer. Kernel TCP under loss is slower than this (docs/handoff/live-netcode-options.md section 10), so
// compare rows with each other and measure the real thing with scripts/netem-live.sh.

const TICK = 1000 / 60;
const BUNDLE = 2 * TICK;
const JITTER = 5;
const REFRESH = 50;

const arg = (name, fallback) => {
  const i = process.argv.indexOf(`--${name}`);
  const v = i < 0 ? fallback : Number(process.argv[i + 1]);
  if (!Number.isInteger(v) || v < 1) throw new Error(`--${name} needs a positive whole number`);
  return v;
};
const seeds = arg('seeds', 8);
const secs = arg('secs', 1800);

function random(seed) {
  let s = seed | 0;
  return () => {
    s = (s + 0x6d2b79f5) | 0;
    let t = Math.imul(s ^ (s >>> 15), 1 | s);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** In-order arrival time of each message sent at the sorted times `sent`. */
function tcp(sent, rtt, loss, rand) {
  const arrive = sent.map((first, i) => {
    let at = first;
    let rto = rtt + 200;
    while (rand() < loss) {
      let next = i + 1;
      while (next < sent.length && sent[next] <= at) next++;
      while (next < sent.length && rand() < loss) next++;
      const acked = next < sent.length ? sent[next] + rtt : Infinity;
      at = Math.min(acked, at + rto);
      rto *= 2;
    }
    return at + rtt / 2 + (rand() * 2 - 1) * JITTER;
  });
  for (let i = 1; i < arrive.length; i++) arrive[i] = Math.max(arrive[i], arrive[i - 1]);
  return arrive;
}

/** What the player sends: `{ at, kind }`, kind `down`, `up`, `cast` or `refresh`. */
function controls(end, rand) {
  const events = [];
  for (let t = 500; t < end; ) {
    const down = t + 400 + rand() * 600;
    t = down + 400 + rand() * 1100;
    events.push({ at: down, kind: 'down' }, { at: t, kind: 'up' });
  }
  for (let t = 500; t < end; ) {
    t += 500 + rand() * 1000;
    events.push({ at: t, kind: 'cast' });
  }
  events.sort((a, b) => a.at - b.at);
  const all = [];
  let last = 0;
  for (const e of events) {
    for (; last + REFRESH < e.at; last += REFRESH) all.push({ at: last + REFRESH, kind: 'refresh' });
    all.push(e);
    last = e.at;
  }
  return all;
}

/** `margin` null: arrival order, as today. Otherwise the lead is the one-way delay plus `margin` ms. */
function session({ rtt, loss, margin, seed }) {
  const rand = random(seed);
  const sent = controls(secs * 1000, rand);
  const phase = rand() * BUNDLE;
  const arrive = tcp(sent.map((m) => m.at), rtt, loss, rand);
  const lead = margin === null ? 0 : (rtt / 2 + margin) / TICK;
  let free = 0;
  for (const [i, m] of sent.entries()) {
    // Bundle k holds ticks 2k and 2k + 1 and closes at phase + (k + 1) bundles.
    const open = 2 * Math.max(0, Math.ceil((arrive[i] - phase) / BUNDLE - 1));
    m.now = (m.at - phase) / TICK;
    if (margin === null) {
      m.tick = Math.max(open, free);
      free = m.tick + 1;
    } else {
      m.stamp = Math.ceil(m.now + lead - 1);
      m.tick = Math.max(m.stamp, open);
    }
  }
  const closes = Array.from({ length: Math.ceil((secs * 1000) / BUNDLE) + 200 }, (_, k) => phase + (k + 1) * BUNDLE);
  const back = tcp(closes, rtt, loss, rand);
  const real = sent.filter((m) => m.kind !== 'refresh');
  // Today a client can only expect the usual delay; with stamps it knows the tick.
  const usual = quantile(real.map((m) => m.tick - m.now), 0.5);
  return {
    echo: real.map((m) => back[m.tick >> 1] - m.at),
    miss: real.map((m) => Math.abs(m.tick - (m.stamp ?? Math.round(m.now + usual)))),
  };
}

function quantile(xs, q) {
  const v = [...xs].sort((a, b) => a - b);
  return v[Math.round((v.length - 1) * q)];
}

console.log('RTT  loss   inputs            echo p50 / p95 / p99 ms   off by >=1 tick   off by >=3 ticks');
for (const rtt of [40, 100]) {
  for (const loss of [0, 0.01, 0.025]) {
    for (const margin of [null, 5, 10, 17, 33]) {
      const echo = [];
      const miss = [];
      for (let seed = 1; seed <= seeds; seed++) {
        const r = session({ rtt, loss, margin, seed });
        for (const x of r.echo) echo.push(x);
        for (const x of r.miss) miss.push(x);
      }
      const share = (n) => `${((100 * miss.filter((x) => x >= n).length) / miss.length).toFixed(1)}%`;
      const label = margin === null ? 'arrival order' : `stamped +${margin} ms`;
      const ms = [0.5, 0.95, 0.99].map((q) => quantile(echo, q).toFixed(0).padStart(4)).join(' /');
      console.log(
        `${String(rtt).padStart(3)}  ${`${loss * 100}%`.padEnd(5)}  ${label.padEnd(15)}  ${ms}` +
          `${share(1).padStart(22)}${share(3).padStart(18)}`,
      );
    }
  }
}
