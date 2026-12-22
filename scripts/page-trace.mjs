// What was a page doing while it froze? Installed before the game, read by a walk.
// Times are the page's own. Nothing here changes what the game does, but it is only for tests.

// Runs in the page.
export function installTrace() {
  const T = window.__trace = { gaps: [], tasks: [], gl: [], links: [], decodes: [], sockets: [], ticks: [], polling: false };
  const now = () => performance.now();
  let last = 0;
  const frame = () => { const t = now(); if (last && t - last > 250) T.gaps.push([last, t]); last = t; requestAnimationFrame(frame); };
  requestAnimationFrame(frame);
  try { new PerformanceObserver(l => { for (const e of l.getEntries()) T.tasks.push([e.startTime, e.startTime + e.duration]); }).observe({ type: 'longtask', buffered: true }); } catch {}
  // The calls that can wait for the driver. Draws are left out: there are thousands a frame.
  for (const name of ['compileShader', 'linkProgram', 'getProgramParameter', 'getShaderParameter', 'getProgramInfoLog',
    'getActiveUniform', 'getUniformBlockIndex', 'getUniformLocation', 'texStorage2D', 'texImage2D', 'texSubImage2D', 'readPixels', 'getBufferSubData',
    'clientWaitSync', 'getError', 'finish', 'flush', 'bufferData', 'bufferSubData']) {
    const proto = WebGL2RenderingContext.prototype, call = proto[name];
    if (!call) continue;
    proto[name] = function (...a) {
      const t = now(), out = call.apply(this, a), end = now();
      if (name === 'linkProgram') T.links.push(t);
      if (end - t > 4) T.gl.push([t, end, name]);
      return out;
    };
  }
  const audio = window.BaseAudioContext.prototype, decode = audio.decodeAudioData;
  audio.decodeAudioData = function (...a) {
    const t = now(), p = decode.apply(this, a), done = () => T.decodes.push([t, now()]);
    p.then(done, done);
    return p;
  };
  window.WebSocket = new Proxy(window.WebSocket, {
    construct(target, args) {
      const ws = Reflect.construct(target, args);
      ws.addEventListener('open', () => T.sockets.push(now()));
      return ws;
    },
  });
  // From the match start: the match clock four times a second, and whether the page is behind.
  T.watch = () => {
    T.from = now();
    if (T.polling) return;
    T.polling = true;
    const id = setInterval(() => {
      const g = window.__artificers_game.state();
      if (g.running && !g.sandbox) T.ticks.push([now(), g.tick, g.catching_up]);
      if (now() - T.from > 20000) { clearInterval(id); T.polling = false; }
    }, 250);
  };
}

const overlap = (list, a, b) => list.reduce((n, [s, e]) => n + Math.max(0, Math.min(e, b) - Math.max(s, a)), 0);

// Runs in Node, on the page's `__trace`. Seconds count from the match start.
export function describeTrace(t) {
  const at = ms => `${((ms - t.from) / 1000).toFixed(1)}s`;
  const lines = [];
  for (const [a, b] of t.gaps.filter(([, b]) => b > t.from - 2000 && b < t.from + 20000)) {
    const calls = {};
    for (const [s, e, name] of t.gl) { const n = Math.min(e, b) - Math.max(s, a); if (n > 0) calls[name] = (calls[name] ?? 0) + n; }
    const top = Object.entries(calls).sort((x, y) => y[1] - x[1]).slice(0, 3).map(([k, n]) => `${k} ${Math.round(n)}`).join(', ');
    lines.push(`${Math.round(b - a)} ms at ${at(a)}: script ${Math.round(overlap(t.tasks, a, b))}, graphics calls [${top || 'none'}], `
      + `${t.links.filter(l => l >= a && l <= b).length} shaders linked, music decoding ${Math.round(overlap(t.decodes, a, b))}, ${t.sockets.filter(s => s >= a && s <= b).length} sockets opened`);
  }
  let replayed = 0, behind = 0;
  for (let i = 1; i < t.ticks.length; i++) {
    const [now, tick, late] = t.ticks[i], [then, before] = t.ticks[i - 1];
    if (tick >= before) replayed += Math.max(0, tick - before - (now - then) * 0.06 - 3);
    if (late) behind++;
  }
  const n = f => t.links.filter(f).length;
  lines.push(`replayed about ${Math.round(replayed)} ticks faster than real time, behind in ${behind} of ${t.ticks.length} samples; `
    + `shaders linked: ${n(l => l < t.from)} before the match, ${n(l => l >= t.from)} after`);
  return lines;
}
