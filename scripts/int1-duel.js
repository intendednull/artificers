// Integration 1 evidence scenario, evaluated in the page by `scripts/web-bench.mjs --script`.
// From the real title: Quick Duel vs the Easy Bot on each starter map, the human seat played
// through the game bridge (`window.__brimstroke_game`, as an LLM seat would): each turn it casts
// wand 1 at the enemy's bearing. The first 15 s of each match run on the real clock and measure
// frame times (requestAnimationFrame deltas); then the walker clock fast-forwards to the result.
// Screenshots go to tests/out/int1/ (written by web-bench, relative to its cwd).
//
//   nix develop --command node scripts/web-bench.mjs --script scripts/int1-duel.js \
//     --until 'INT1 DONE' --timeout 900 --size 1280x720
(async () => {
  const ui = window.__brimstroke_ui;
  const g = window.__brimstroke_game;
  const out = 'tests/out/int1';
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  const shot = async (name) => {
    console.log(`web-bench:shot ${out}/${name}.png`);
    await sleep(400);
  };
  const modals = () => ui.snapshot().open_modals;
  const node = (id) => ui.snapshot().nodes[id];
  let planned = null;
  let casts = 0;
  const drive = () => {
    const s = g.state();
    if (!s.running || s.driver !== 'human' || s.phase !== 'Action' || planned === s.turn) return false;
    planned = s.turn;
    const obs = g.observe('brief');
    const enemy = (obs.artificers ?? []).find((w) => w.rel);
    const bearing = enemy ? enemy.rel.bearing_deg : 0;
    const r = g.act({ steps: [{ cast: { slot: 1, aim_deg: bearing + 8, power: 0.8, retreat: 'flee' } }] });
    if (r.error) console.log(`INT1 plan refused at turn ${s.turn}: ${r.error}`);
    else casts++;
    return !r.error;
  };
  const stats = (d) => {
    d.sort((a, b) => a - b);
    const q = (p) => d[Math.min(d.length - 1, Math.floor(p * d.length))].toFixed(1);
    const mean = (d.reduce((a, b) => a + b, 0) / d.length).toFixed(1);
    return `frames=${d.length} mean=${mean}ms p50=${q(0.5)}ms p95=${q(0.95)}ms p99=${q(0.99)}ms max=${d[d.length - 1].toFixed(1)}ms`;
  };

  try {
    await sleep(1500);
    await shot('01-title');
    const maps = ui.options('select.lobby.map').map((o) => o.label);
    for (let mi = 0; mi < 2; mi++) {
      ui.act({ Click: 'btn.title.quick_duel' });
      await sleep(600);
      const opts = ui.options('select.lobby.map').map((o) => o.label);
      const map = opts[mi] ?? maps[mi];
      ui.act({ Select: { id: 'select.lobby.map', option: map } });
      await sleep(300);
      if (mi === 0) await shot('02-lobby');
      ui.act({ Click: 'btn.lobby.toggle_ready' });
      ui.act({ Click: 'btn.lobby.start_match' });
      await sleep(300);
      if (ui.snapshot().active_screen !== 'screen.match_hud') throw new Error(`no match: ${ui.snapshot().active_screen}`);

      // Real clock: frame times while the duel plays.
      const deltas = [];
      let last = performance.now();
      let tookBlast = false;
      const t0 = performance.now();
      await new Promise((done) => {
        const frame = (now) => {
          deltas.push(now - last);
          last = now;
          if (drive() && !tookBlast) {
            tookBlast = true;
            // Ember Dart flight + blast: catch it mid-explosion.
            for (const [i, at] of [400, 800, 1200, 1600, 2000, 2600].entries())
              setTimeout(() => shot(`03-match-${mi}-after-cast-${i}`), at);
          }
          if (now - t0 < 15000) requestAnimationFrame(frame);
          else done();
        };
        requestAnimationFrame(frame);
      });
      deltas.shift();
      console.log(`INT1 FRAMES map="${map}" ${stats(deltas)}`);

      // Fast-forward on the walker clock to the result.
      ui.cmd({ manual_clock: true });
      let ms = 0;
      while (!modals().includes('modal.post_match') && ms < 45 * 60 * 1000) {
        drive();
        ui.cmd({ advance: 160 });
        ms += 160;
        if (ms % 16000 === 0) await sleep(0);
      }
      ui.cmd({ manual_clock: false });
      await sleep(500);
      const s = g.state();
      const winner = node('readout.post.winner')?.value;
      console.log(`INT1 RESULT map="${map}" result=${JSON.stringify(s.outcome)} winner="${winner}" ticks=${s.tick} round=${s.round} human_casts=${casts} sim_ms_fast_forwarded=${ms}`);
      const hl = Object.entries(ui.snapshot().nodes).find(([k]) => k === 'badge.post.highlight');
      console.log(`INT1 STATS map="${map}" ${node('list.post.stats')?.value} | highlight="${hl ? hl[1].label : ''}"`);
      await shot(`05-post-match-${mi}`);
      if (!modals().includes('modal.post_match')) throw new Error('no post-match');
      ui.act({ Click: 'btn.post.main_menu' });
      await sleep(800);
      casts = 0;
      planned = null;
    }
    console.log('INT1 DONE ok');
  } catch (e) {
    console.log(`INT1 DONE error ${e && e.stack ? e.stack : e}`);
  }
})();
