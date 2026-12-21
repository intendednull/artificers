#!/usr/bin/env bash
# How long the kernel's TCP stalls a sparse stream after a loss: the ground truth behind the
# client tests' `Recovery::Tcp` link model (docs/handoff/live-netcode-options.md §10).
#
#   scripts/netem-sparse-tcp.sh [--loss PCT] [--secs S] [--conns N]
#
# Each case gets its own unprivileged user + network namespace, whose loopback has `tc netem`
# delay and loss. N connections each send a 24-byte message every 166 or 50 ms, with 30 small
# messages a second coming back, as a held Live Trial control does. Prints the delay beyond
# RTT/2 of the messages that were late. No relay, no root, no host network. The cases run at
# the same time: about `--secs` + 5 seconds in all. Needs the `sch_netem` module (netem-live.sh).
set -euo pipefail

loss=2.5 secs=50 conns=40
while [[ $# -gt 0 ]]; do
  case $1 in
    --loss) loss=$2; shift 2 ;;
    --secs) secs=$2; shift 2 ;;
    --conns) conns=$2; shift 2 ;;
    *) echo "netem-sparse-tcp: unknown flag $1" >&2; exit 2 ;;
  esac
done
grep -q '^sch_netem ' /proc/modules || { echo "netem-sparse-tcp: sch_netem is not loaded" >&2; exit 3; }
iproute=$(nix build --no-link --print-out-paths nixpkgs#iproute2)/bin

probe=$(cat <<'PY'
import asyncio, struct, sys, time
every, conns, secs, half = float(sys.argv[1]) / 1e3, int(sys.argv[2]), float(sys.argv[3]), float(sys.argv[4])
late = []
def nodelay(w): w.get_extra_info("socket").setsockopt(6, 1, 1)
async def serve(r, w):
    nodelay(w)
    async def down():
        while True:
            w.write(b"x" * 40); await asyncio.sleep(1 / 30)
    t = asyncio.create_task(down())
    try:
        while True:
            m = await r.readexactly(24)
            late.append((time.monotonic() - struct.unpack("d", m[:8])[0]) * 1e3 - half)
    except (asyncio.IncompleteReadError, ConnectionError):
        pass
    t.cancel(); w.close()
async def client(i):
    r, w = await asyncio.open_connection("127.0.0.1", 19191)
    nodelay(w)
    async def drain():
        while await r.read(4096): pass
    t = asyncio.create_task(drain())
    await asyncio.sleep(1 + i * every / conns)
    due = time.monotonic(); end = due + secs
    while due < end:
        w.write(struct.pack("d", time.monotonic()) + b"y" * 16)
        due += every
        await asyncio.sleep(max(0, due - time.monotonic()))
    await asyncio.sleep(1.5); w.close(); t.cancel()
async def main():
    await asyncio.start_server(serve, "127.0.0.1", 19191)
    await asyncio.gather(*[client(i) for i in range(conns)])
    n, s = len(late), sorted(x for x in late if x > 15)
    q = lambda p: s[int((len(s) - 1) * p)] if s else 0
    print(f"every {every * 1e3:.0f} ms: {n} messages, {100 * len(s) / n:.2f}% late, "
          f"extra delay p50 {q(.5):.0f} p90 {q(.9):.0f} p99 {q(.99):.0f} ms")
asyncio.run(main())
PY
)
pids=()
for rtt in 40 100; do
  for every in 166 50; do
    unshare --user --map-root-user --net bash -s -- "$iproute" "$rtt" "$loss" "$every" "$conns" "$secs" "$probe" <<'INNER' &
set -euo pipefail
"$1/ip" link set lo up
"$1/tc" qdisc add dev lo root netem limit 100000 delay "$(($2 / 2))ms" loss "$3%"
echo "TCP rtt $2 loss $3% $(nice python3 -I -c "$7" "$4" "$5" "$6" "$(($2 / 2))")"
INNER
    pids+=($!)
  done
done
for p in "${pids[@]}"; do wait "$p"; done
