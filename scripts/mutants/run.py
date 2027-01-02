"""Takes one part of the lobby's rule out at a time and says which tests notice. Only on this branch."""
import subprocess, sys
ROOM, LIVE, RELAY = 'crates/proto/src/room.rs', 'crates/proto/src/room_live.rs', 'crates/relay/src/rooms.rs'
M = [
 ('the role passes on at once', ROOM, 'self.cfg.kind == RoomKind::Relay && !self.host_expected(now)', 'self.cfg.kind == RoomKind::Relay'),
 ('the maker gets nothing back', ROOM, 'self.give_role_back(now, from, &token);', ''),
 ('the bots stay with the host in between', ROOM, 's.s.owner = Some(conn);\n                s.token = Some(token.clone());', ''),
 ('a bot keeps the map of its old driver', ROOM, '(s.s.level_ack, s.level_spawns) = (ack, spawns);', 'let _ = (ack, spawns);'),
 ('nobody follows a maker who left', ROOM, 'self.maker = (self.seats.get(usize::from(self.admin.0)))', 'let _ = (self.seats.get(usize::from(self.admin.0)))'),
 ('a late press is an error', ROOM, 'if self.just_gave_role_back(now, from) {', 'if false && self.just_gave_role_back(now, from) {'),
 ('a late press is excused for ever', ROOM, 'c == conn && now.saturating_sub(at) < SEATS_MOVED_MS', 'c == conn && now >= at'),
 ('the seat of an absent host goes after 30 s', ROOM, '(o.s.ready || i == usize::from(self.admin.0))', '(o.s.ready || i > 99)'),
 ('each seat of a page waits for itself', ROOM, 'human(o) && o.token == s.token &&', 'human(o) && std::ptr::eq(o, s) &&'),
 ('a guest who is not ready keeps the seat for 120 s', ROOM, 'long.min(self.cfg.unready_grace_ms)', 'long'),
 ('passers-by push the maker out', ROOM, 'let oldest = self.parked.iter().position(|s| !self.is_makers(s));', 'let oldest = Some(0);'),
 ('the maker is not first on the way to another server', ROOM, 'let freed = (self.parked.iter().filter(maker))', 'let freed = (self.parked.iter().filter(|s| maker(s) && s.out))'),
 ('bots vanish while the host is away', ROOM, '.map(|s| (s.s.owner, s.token.clone()))', '.filter(|s| s.s.owner.is_some()).map(|s| (s.s.owner, s.token.clone()))'),
 ('a claimed bot seat is host', ROOM, 's.s.kind != SeatKind::Human || s.s.owner.is_none() && !self.host_expected(now)', 's.s.owner.is_none() && !self.host_expected(now) && s.gone_since.is_some()'),
 ('a seat comes back at the end', ROOM, 'let i = usize::from(seat.row).min(self.seats.len());', 'let i = self.seats.len();'),
 ('the role stays in its row as a seat comes back', ROOM, 'if usize::from(self.admin.0) >= i {\n                self.admin = SeatId(self.admin.0 + 1);', 'if false {\n                self.admin = SeatId(self.admin.0 + 1);'),
 ('a book sent for the old row is refused', ROOM, 'if m.came {', 'if false && m.came {'),
 ('two seats come back in the wrong order', ROOM, '.min_by_key(|(_, s)| s.row)', '.max_by_key(|(_, s)| s.row)'),
 ('a glimpse starts the wait again', ROOM, 'filter(|b| lobby && glimpse(b))', 'filter(|b| false && lobby && glimpse(b))'),
 ('rows move as soon as somebody came in', ROOM, 'if now.saturating_sub(self.arrived) >= ROWS_REST_MS {', 'if now >= self.arrived {'),
 ('people who keep coming in put it off for ever', ROOM, 'now.saturating_sub(since) >= 3 * ROWS_REST_MS', 'now < since'),
 ('bots that wait do not wait for the map', ROOM, '                && s.s.owner == owner\n            {\n                (s.s.level_ack', '                && s.s.owner.is_some() && s.s.owner == owner\n            {\n                (s.s.level_ack'),
 ('no reason for a late player of a Live Trial', LIVE, 'self.parked.iter().any(|s| s.token.as_ref() == Some(&tok))', 'false'),
 ('a lobby closes after 150 s', RELAY, '} else if rooms.may_wait(&code, me) {', '} else if rooms.may_wait(&code, me) && false {'),
 ('a lobby never stops waiting for others', RELAY, '} else if rooms.may_wait(&code, me) {', '} else if rooms.may_wait(&code, me) || true {'),
 ('an address keeps as many as it likes', RELAY, 'sooner(true) >= too_many_theirs', 'true'),
 ('places do not matter', RELAY, 'sooner(false) >= too_many_here', 'true'),
 ('any empty room waits ten minutes', 'crates/proto/src/room/watching.rs', '&& n > 0).then_some(n)', ').then_some(n)'),
]
M = [m for m in M if 'wrong order' in m[0]]
part, parts = int(sys.argv[1]), int(sys.argv[2])
bad = 0
for k, (name, path, a, b) in enumerate(M):
    if k % parts != part: continue
    src = open(path).read()
    if src.count(a) != 1:
        print(f'?? {name}: found {src.count(a)} times'); bad += 1; continue
    open(path, 'w').write(src.replace(a, b))
    args = ['-p', 'proto', '--test', 'host_away', '--test', 'host_role', '--test', 'netcode', '--test', 'room_capacity', '--test', 'room_leave']
    if 'relay' in path or 'watching' in path: args = ['-p', 'relay', '--lib', '--test', 'away_lobby']
    r = subprocess.run(['cargo', 'nextest', 'run', '--no-fail-fast', *args], capture_output=True, text=True)
    open(path, 'w').write(src)
    out = r.stdout + r.stderr
    if 'could not compile' in out:
        print(f'?? {name}: does not compile'); print(out[-1500:]); bad += 1; continue
    hit = sorted({l.split()[-1] for l in out.splitlines() if l.strip().startswith('FAIL')})
    print(f'{"caught" if hit else "MISSED"}  {name}: {len(hit)} {hit[:3]}', flush=True)
    bad += not hit
sys.exit(bool(bad))
