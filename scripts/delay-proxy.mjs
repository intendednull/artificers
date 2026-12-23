// A TCP proxy on loopback that holds every chunk for `ms` in each direction, in order: a round
// trip of 2 × ms between a page and the local relay without root or a kernel module. No loss.
// `stall(true)` holds everything back until `stall(false)`, then all of it arrives together.
import net from 'node:net';

/** Listens on a free port and forwards to `port`. */
export async function startDelayProxy({port, host = '127.0.0.1', ms}) {
  const open = new Set();
  let stalled = false, waiting = [];
  const pass = (send) => { if (stalled) waiting.push(send); else send(); };
  const forward = (from, to) => {
    // Timers of one length fire in the order they were set, so chunks stay in order.
    from.on('data', (chunk) => setTimeout(() => pass(() => { if (!to.destroyed) to.write(chunk); }), ms));
    from.on('end', () => setTimeout(() => pass(() => to.end()), ms));
    from.on('error', () => to.destroy());
    from.on('close', () => { open.delete(from); setTimeout(() => pass(() => to.destroy()), ms); });
  };
  const server = net.createServer({allowHalfOpen: true}, (page) => {
    const relay = net.connect({port, host, allowHalfOpen: true});
    for (const s of [page, relay]) { s.setNoDelay(true); open.add(s); }
    forward(page, relay);
    forward(relay, page);
  });
  await new Promise((resolve, reject) => { server.once('error', reject); server.listen(0, '127.0.0.1', resolve); });
  return {
    port: server.address().port,
    stall: (on) => { stalled = on; if (!on) { const now = waiting; waiting = []; for (const send of now) send(); } },
    close: () => { server.close(); for (const s of open) s.destroy(); },
  };
}
