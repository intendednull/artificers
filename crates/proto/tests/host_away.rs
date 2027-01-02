//! A lobby whose host is away: they stay host for a while, somebody else steps in after it, and the
//! maker of the room gets the role back whenever they return before the match.

use proto::testkit::Gen;
use proto::{
    BlobHash, BotKind, ClientMsg, ConnId, ErrorCode, LobbyOp, LobbySeat, LobbyState, MatchConfig,
    MatchMode, Out, PROTO_VERSION, Role, RoomCode, RoomConfig, RoomCore, RoomKind, SeatId,
    SeatKind, SeatToken, ServerMsg,
};

const LEVEL: BlobHash = BlobHash(0xBEEF);
const SECOND: u64 = 1_000;
const BOT: SeatKind = SeatKind::Bot(BotKind::Easy);

fn config() -> RoomConfig {
    RoomConfig::new(RoomCode("H0STRL".into()), RoomKind::Relay)
}

/// Somebody's page, as far as the room knows it.
struct Page {
    name: &'static str,
    conn: Option<ConnId>,
    token: Option<SeatToken>,
    error: Option<ErrorCode>,
    /// Messages with the lobby since the last look.
    lobbies: usize,
    /// The lobby as it was told last, and the row it takes for its own.
    lobby: Option<LobbyState>,
    row: Option<usize>,
    /// Claim tokens of harness slots, by row, as a session keeps them.
    claims: Vec<(SeatId, SeatToken)>,
}

impl Page {
    /// As the pages since v0.47.0 do it: they follow their seat by its owner. A seat that isn't
    /// found stays in its row, for the connection may be a new one.
    fn told(&mut self, now: LobbyState) {
        let me = self.seat().and_then(|s| s.owner);
        let mine = |s: &LobbySeat| s.owner == me && s.kind == SeatKind::Human;
        if let Some(i) = me.and_then(|_| now.seats.iter().position(mine)) {
            self.row = Some(i);
        }
        self.lobby = Some(now);
    }

    fn seat(&self) -> Option<&LobbySeat> {
        self.lobby.as_ref()?.seats.get(self.row?)
    }

    /// Whether the page shows what only the host may do.
    fn host_buttons(&self) -> bool {
        let admin = self.lobby.as_ref().map(|l| usize::from(l.admin.0));
        admin.is_some() && self.row == admin
    }
}

struct Lobby {
    room: RoomCore,
    now: u64,
    next: u16,
    drawn: u64,
    pages: Vec<Page>,
    /// What happened so far, for a failure's message.
    story: Vec<String>,
}

impl Lobby {
    fn new() -> Lobby {
        Lobby {
            room: RoomCore::new(config()),
            now: 0,
            next: 1,
            drawn: 0,
            pages: Vec::new(),
            story: Vec::new(),
        }
    }

    /// Everybody has the map, and is ready.
    fn with(names: &[&'static str]) -> Lobby {
        let mut l = Lobby::new();
        for name in names {
            l.join(name);
        }
        l.op(0, LobbyOp::SetLevel(LEVEL));
        for i in 0..names.len() {
            l.prepare(i);
        }
        l
    }

    fn prepare(&mut self, i: usize) {
        self.op(i, LobbyOp::BlobOk(LEVEL));
        self.op(i, LobbyOp::SetReady(true));
    }

    fn take(&mut self, out: Vec<Out>) {
        for o in out {
            let (Out::Send(c, _) | Out::Close(c)) = &o;
            let Some(p) = self.pages.iter_mut().find(|p| p.conn == Some(*c)) else {
                continue;
            };
            match o {
                Out::Close(_) => p.conn = None,
                Out::Send(
                    _,
                    ServerMsg::Welcome {
                        token, seat, lobby, ..
                    },
                ) => {
                    if p.row.is_none() {
                        p.row = seat.map(|s| usize::from(s.0));
                    }
                    p.token = token;
                    p.told(lobby);
                }
                Out::Send(_, ServerMsg::Error { code }) => p.error = Some(code),
                Out::Send(_, ServerMsg::ClaimToken { seat, token }) => {
                    p.claims.retain(|(s, t)| *s != seat && *t != token);
                    p.claims.push((seat, token));
                }
                Out::Send(_, ServerMsg::LobbyState(l)) => {
                    p.lobbies += 1;
                    p.told(l);
                }
                _ => {}
            }
        }
        self.sound();
    }

    /// True at any moment: one host at most, who drives every bot that moves.
    fn sound(&self) {
        let l = self.room.lobby();
        if l.seats.is_empty() || l.started {
            return;
        }
        let host = &l.seats[usize::from(l.admin.0)];
        for s in l.seats.iter().filter(|s| s.kind == BOT) {
            // Whoever gives up one of two seats, and the role with it, still drives their bots.
            let plays = |s: &LobbySeat, o| s.owner == o && s.kind == SeatKind::Human;
            assert!(
                s.owner.is_none() || l.seats.iter().any(|h| plays(h, s.owner)),
                "a bot of somebody who isn't here: {l:?}"
            );
            if host.kind == SeatKind::Human && host.owner.is_some() {
                assert!(s.owner.is_some(), "a bot without a driver: {l:?}");
                if s.owner == host.owner {
                    assert_eq!(s.level_ack, host.level_ack, "{l:?}");
                }
            }
        }
        // The host can show the claim token of every harness slot.
        let Some(p) = self
            .pages
            .iter()
            .find(|p| p.conn.is_some() && p.conn == host.owner)
        else {
            return;
        };
        for (i, s) in l.seats.iter().enumerate() {
            if s.kind == SeatKind::Bot(BotKind::LlmHarness) {
                let known = p.claims.iter().any(|(seat, _)| usize::from(seat.0) == i);
                assert!(known, "no claim token for row {i}: {:?} {l:?}", p.claims);
            }
        }
    }

    /// Whose seat is in row `i`: seats of two at one keyboard are called "Mara" and "Mara 2".
    fn whose(&self, i: usize) -> Option<&'static str> {
        let name = self.room.lobby().seats.get(i)?.name.clone();
        let first = name.split(' ').next()?;
        self.pages.iter().map(|p| p.name).find(|n| *n == first)
    }

    fn tell(&mut self, i: usize, what: &str) {
        let rows: Vec<_> = (self.room.lobby().seats.iter())
            .map(|s| {
                format!(
                    "{}{}",
                    s.name,
                    if s.owner.is_some() { "" } else { " (away)" }
                )
            })
            .collect();
        let admin = self.room.lobby().admin.0;
        let line = format!(
            "{} {} {what}: host in row {admin} of {rows:?}",
            self.now, self.pages[i].name
        );
        self.story.push(line);
    }

    fn hello(&mut self, i: usize) {
        let conn = ConnId(self.next);
        let fresh = [(self.next % 251) as u8 + 1; 16];
        self.next += 1;
        let p = &mut self.pages[i];
        (p.conn, p.error) = (Some(conn), None);
        let hello = ClientMsg::Hello {
            proto: PROTO_VERSION,
            sim_id: 42,
            room: RoomCode("H0STRL".into()),
            token: p.token.clone(),
            name: p.name.into(),
            role: Role::Player,
            resume_seq: None,
        };
        let out = self.room.handle(self.now, conn, hello, fresh);
        self.take(out);
        self.tell(i, "came in");
    }

    fn join(&mut self, name: &'static str) -> usize {
        self.pages.push(Page {
            name,
            conn: None,
            token: None,
            error: None,
            lobbies: 0,
            lobby: None,
            row: None,
            claims: Vec::new(),
        });
        self.hello(self.pages.len() - 1);
        self.pages.len() - 1
    }

    fn back(&mut self, i: usize) {
        assert!(self.pages[i].conn.is_none());
        self.hello(i);
    }

    fn send(&mut self, i: usize, msg: ClientMsg) {
        let Some(conn) = self.pages[i].conn else {
            return;
        };
        self.pages[i].error = None;
        // Another one each time, as the server draws them, and never a player's.
        self.drawn += 1;
        let mut fresh = [0; 16];
        fresh[1..9].copy_from_slice(&self.drawn.to_le_bytes());
        let what = match &msg {
            ClientMsg::Lobby(op) => format!("{op:?}").chars().take(40).collect(),
            other => format!("{other:?}").chars().take(40).collect::<String>(),
        };
        let out = self.room.handle(self.now, conn, msg, fresh);
        self.take(out);
        self.tell(i, &what);
    }

    fn op(&mut self, i: usize, op: LobbyOp) {
        self.send(i, ClientMsg::Lobby(op));
    }

    /// The page closes its connection: a closed tab, or a reload.
    fn close(&mut self, i: usize) {
        if let Some(conn) = self.pages[i].conn.take() {
            let out = self.room.closed(self.now, conn);
            self.take(out);
            self.tell(i, "is gone");
        }
    }

    /// Time goes by. Everybody connected is heard, but not those in `hidden`.
    fn wait(&mut self, ms: u64, hidden: &[usize]) {
        let end = self.now + ms;
        while self.now < end {
            self.now = (self.now + 500).min(end);
            for i in (0..self.pages.len()).filter(|i| !hidden.contains(i)) {
                if let Some(conn) = self.pages[i].conn {
                    let out = self.room.handle(self.now, conn, ClientMsg::Ping, [99; 16]);
                    assert_eq!(out, [Out::Send(conn, ServerMsg::Pong)]);
                }
            }
            let out = self.room.tick(self.now);
            self.take(out);
        }
    }

    fn move_to_another_server(&mut self) {
        let bytes = self.room.export(self.now);
        for p in &mut self.pages {
            p.conn = None;
        }
        // Another computer, another clock.
        self.now = 7_000_000;
        self.room = RoomCore::import(config(), &bytes, self.now).expect("moves");
        self.tell(0, "and all others are on another server");
    }

    fn host(&self) -> String {
        let l = self.room.lobby();
        l.seats[usize::from(l.admin.0)].name.clone()
    }

    /// The pages that may do what only the host may.
    fn hosts(&self) -> Vec<&'static str> {
        let l = self.room.lobby();
        let host = l.seats.get(usize::from(l.admin.0)).and_then(|s| s.owner);
        let is = |p: &&Page| p.conn.is_some() && p.conn == host;
        self.pages.iter().filter(is).map(|p| p.name).collect()
    }

    /// Every connected page knows its own seat, and only the host's shows what the host may do.
    fn pages_are_right(&self) {
        let hosts = self.hosts();
        for p in self.pages.iter().filter(|p| p.conn.is_some()) {
            let seat = p.seat().expect("a seat");
            assert_eq!(seat.owner, p.conn, "{} sees another one's seat", p.name);
            assert_eq!(p.host_buttons(), hosts.contains(&p.name), "{}", p.name);
        }
    }

    fn names(&self) -> Vec<String> {
        let seats = self.room.lobby().seats;
        seats.into_iter().map(|s| s.name).collect()
    }

    fn bots_of(&self, i: usize) -> bool {
        let l = self.room.lobby();
        let mut bots = l.seats.iter().filter(|s| s.kind == BOT).peekable();
        bots.peek().is_some()
            && self.pages[i].conn.is_some()
            && bots.all(|s| s.owner == self.pages[i].conn)
    }

    fn starts(&mut self, i: usize) -> bool {
        self.op(i, LobbyOp::Start);
        self.room.lobby().started
    }
}

/// Every row of the table: how long the host is away, and what it means for them and the others.
#[test]
fn the_host_is_away_for_a_moment_or_for_long() {
    // (away in all, seat and role still theirs at the end)
    let rows = [
        (9 * SECOND, true),
        (30 * SECOND, true),
        (119 * SECOND, true),
        (121 * SECOND, false),
        (600 * SECOND, false),
    ];
    for hidden in [false, true] {
        for ready in [false, true] {
            for (ms, theirs) in rows {
                let case = format!("{ms} ms, hidden {hidden}, ready {ready}");
                let mut l = Lobby::with(&["Mara", "Ben"]);
                l.op(0, LobbyOp::AddBot(BotKind::Easy));
                l.op(0, LobbyOp::SetReady(ready));
                if !hidden {
                    l.close(0);
                }
                l.wait(ms, &[0]);
                assert_eq!(l.pages[0].conn.is_some(), hidden && ms < 10 * SECOND);
                if theirs {
                    assert_eq!(l.host(), "Mara", "{case}");
                    assert_eq!(l.names(), ["Mara", "Ben", "Easy Bot"], "{case}");
                    assert!(!l.starts(1), "{case}");
                    assert_eq!(l.pages[1].error, Some(ErrorCode::NotAdmin), "{case}");
                } else {
                    assert_eq!(l.hosts(), ["Ben"], "{case}");
                    assert_eq!(l.names(), ["Ben", "Easy Bot"], "{case}");
                    assert!(l.bots_of(1), "{case}");
                }
                if l.pages[0].conn.is_none() {
                    l.back(0);
                }
                assert_eq!(l.pages[0].error, None, "{case}");
                assert_eq!(l.hosts(), ["Mara"], "{case}");
                assert!(l.bots_of(0), "{case}");
                l.pages_are_right();
                assert_eq!(l.names(), ["Mara", "Ben", "Easy Bot"], "{case}");
                l.wait(300 * SECOND, &[]);
                assert_eq!(l.hosts(), ["Mara"], "{case}");
                l.op(0, LobbyOp::SetReady(true));
                assert!(l.starts(0), "{case}");
            }
        }
    }
}

#[test]
fn somebody_else_can_start_two_minutes_after_the_host_has_gone() {
    for mode in [MatchMode::FreeForAll, MatchMode::Live] {
        let mut l = Lobby::with(&["Mara", "Ben", "Cy"]);
        l.op(
            0,
            LobbyOp::SetConfig(MatchConfig {
                mode,
                ..MatchConfig::duel()
            }),
        );
        l.close(0);
        for _ in 0..119 {
            l.wait(SECOND, &[]);
            for i in [1, 2] {
                assert!(!l.starts(i));
            }
        }
        l.wait(SECOND, &[]);
        assert_eq!(l.hosts(), ["Ben"]);
        assert!(!l.starts(2), "only one of them");
        assert!(l.starts(1));
        l.back(0);
        assert_eq!(l.pages[0].error, Some(ErrorCode::InProgress));
    }
}

/// Nobody starts without somebody who still has a seat, whoever is host.
#[test]
fn no_match_starts_while_a_seat_waits_for_its_player() {
    for mode in [MatchMode::FreeForAll, MatchMode::Live] {
        let mut l = Lobby::with(&["Mara", "Ben", "Cy"]);
        l.op(
            0,
            LobbyOp::SetConfig(MatchConfig {
                mode,
                ..MatchConfig::duel()
            }),
        );
        l.close(2);
        assert!(!l.starts(0));
        assert_eq!(l.pages[0].error, Some(ErrorCode::CannotStart));
        l.back(2);
        assert!(l.starts(0));
    }
}

#[test]
fn a_friend_who_follows_the_link_finds_the_host_away() {
    let mut l = Lobby::with(&["Mara"]);
    l.close(0);
    l.wait(30 * SECOND, &[]);
    let ben = l.join("Ben");
    l.wait(60 * SECOND, &[]);
    assert_eq!(l.host(), "Mara");
    assert!(l.hosts().is_empty());
    l.wait(30 * SECOND, &[]);
    assert_eq!(l.hosts(), ["Ben"]);
    // Nobody waits two more minutes for a host who has long been gone.
    let mut late = Lobby::with(&["Mara"]);
    late.close(0);
    late.wait(300 * SECOND, &[]);
    assert_eq!(late.names(), ["Mara"]);
    late.join("Ben");
    // Ben's page has to find its row first.
    late.wait(SECOND, &[]);
    assert_eq!(late.names(), ["Mara", "Ben"]);
    late.wait(SECOND, &[]);
    assert_eq!(late.hosts(), ["Ben"]);
    late.pages_are_right();
    assert_eq!(late.names(), ["Ben"]);
    for l in [&mut l, &mut late] {
        l.back(0);
        assert_eq!(l.hosts(), ["Mara"]);
        l.pages_are_right();
        l.close(ben);
        l.wait(300 * SECOND, &[]);
        assert_eq!(l.hosts(), ["Mara"]);
    }
}

#[test]
fn a_reload_or_another_tab_keeps_the_role() {
    let mut l = Lobby::with(&["Mara", "Ben"]);
    l.op(0, LobbyOp::AddBot(BotKind::Easy));
    l.close(0);
    l.wait(4 * SECOND, &[]);
    l.back(0);
    assert_eq!(l.hosts(), ["Mara"]);
    // Another tab takes the seat while the first one is still connected.
    let first = l.pages[0].conn.take();
    l.back(0);
    assert_ne!(l.pages[0].conn, first);
    assert_eq!(l.hosts(), ["Mara"]);
    assert!(l.bots_of(0));
    let out = l.room.closed(l.now, first.unwrap());
    l.take(out);
    assert_eq!(l.hosts(), ["Mara"]);
}

/// Guests come and go while the host is away. Neither the role nor the bots move for it.
#[test]
fn guests_who_leave_do_not_take_the_role_of_an_absent_host_along() {
    let mut l = Lobby::with(&["Mara", "Ben", "Cy"]);
    l.op(0, LobbyOp::AddBot(BotKind::Easy));
    l.close(0);
    l.close(1);
    assert_eq!(l.host(), "Mara");
    l.send(2, ClientMsg::LeaveSeat(SeatId(2)));
    assert_eq!(l.names(), ["Mara", "Ben", "Easy Bot"]);
    assert_eq!(l.host(), "Mara");
    l.wait(60 * SECOND, &[]);
    l.back(0);
    assert!(l.bots_of(0));
    assert_eq!(l.hosts(), ["Mara"]);
}

#[test]
fn guests_who_are_not_ready_hold_nobody_up_for_long() {
    for (ready, seconds) in [(false, 30), (true, 120)] {
        let mut l = Lobby::with(&["Mara", "Ben", "Cy"]);
        l.op(2, LobbyOp::SetReady(ready));
        l.close(2);
        l.wait(seconds * SECOND - 1, &[]);
        assert_eq!(l.names(), ["Mara", "Ben", "Cy"]);
        assert!(!l.starts(0));
        l.wait(1, &[]);
        assert_eq!(l.names(), ["Mara", "Ben"]);
        l.back(2);
        assert_eq!(l.names(), ["Mara", "Ben", "Cy"]);
        assert_eq!(l.hosts(), ["Mara"]);
        l.pages_are_right();
        l.close(2);
        // Not ready after a seat was given up, whatever they were before.
        l.wait(30 * SECOND, &[]);
        assert!(l.starts(0));
    }
}

/// The host's second player has just sat down and isn't ready yet; or a guest's.
#[test]
fn two_at_one_keyboard_come_back_together() {
    for who in [0, 1] {
        for seconds in [60, 300] {
            let mut l = Lobby::with(&["Mara", "Ben"]);
            l.op(who, LobbyOp::AddLocalSeat);
            let seats = |l: &Lobby| {
                let seats = l.room.lobby().seats;
                let mine = |s: &&proto::LobbySeat| s.owner == l.pages[who].conn;
                seats.iter().filter(mine).count()
            };
            assert_eq!(seats(&l), 2);
            l.close(who);
            l.wait(seconds * SECOND, &[]);
            assert_eq!(l.names().len(), if seconds < 120 { 3 } else { 1 });
            l.back(who);
            assert_eq!(seats(&l), 2, "page {who} after {seconds} s");
            l.pages_are_right();
            assert_eq!(l.hosts(), ["Mara"]);
        }
    }
}

/// The rows stay as they are for two seconds after somebody came in, but not for ever.
#[test]
fn people_who_keep_coming_in_hold_nobody_up() {
    let mut l = Lobby::with(&["Mara", "Ben"]);
    l.close(0);
    l.wait(119 * SECOND, &[]);
    for i in 0..8 {
        let eve = l.join("Eve");
        l.send(eve, ClientMsg::LeaveSeat(SeatId(2 - u8::from(i > 6))));
        l.wait(SECOND, &[]);
        let rests = l.names().contains(&"Mara".to_string());
        assert_eq!(rests, i < 6, "after {} s", 120 + i);
    }
    assert_eq!(l.hosts(), ["Ben"]);
    l.pages_are_right();
}

/// A hidden page connects for a moment, again and again, and nobody looks at it.
#[test]
fn a_host_who_only_shows_up_for_a_moment_holds_nobody_up() {
    let mut l = Lobby::with(&["Mara", "Ben"]);
    l.close(0);
    for _ in 0..3 {
        l.wait(39 * SECOND, &[]);
        assert!(l.hosts().is_empty());
        l.back(0);
        assert_eq!(l.hosts(), ["Mara"]);
        l.close(0);
    }
    l.wait(3 * SECOND, &[]);
    assert_eq!(l.hosts(), ["Ben"]);
    // Later too: connected, but never heard of again.
    l.back(0);
    assert_eq!(l.hosts(), ["Mara"]);
    l.wait(11 * SECOND, &[0]);
    assert_eq!(l.hosts(), ["Ben"]);
    // Somebody who is really there for a while has the whole time again.
    l.back(0);
    l.wait(4 * SECOND, &[]);
    l.close(0);
    l.wait(119 * SECOND, &[]);
    assert_eq!(l.host(), "Mara");
    l.wait(SECOND, &[]);
    assert_eq!(l.hosts(), ["Ben"]);
}

/// Two seats side by side, and somebody behind them.
#[test]
fn seats_of_one_page_come_back_in_their_order() {
    let mut l = Lobby::with(&["Mara"]);
    l.op(0, LobbyOp::AddLocalSeat);
    l.join("Ben");
    let before = l.names();
    assert_eq!(before.len(), 3);
    l.close(0);
    l.wait(130 * SECOND, &[]);
    assert_eq!(l.names(), ["Ben"]);
    l.back(0);
    assert_eq!(l.names(), before);
    l.pages_are_right();
}

#[test]
fn what_the_others_changed_stays_when_the_host_returns() {
    let mut l = Lobby::with(&["Mara", "Ben", "Cy"]);
    l.close(0);
    l.wait(130 * SECOND, &[]);
    let mut config = l.room.lobby().config;
    config.mode = MatchMode::FreeForAll;
    l.op(1, LobbyOp::SetConfig(config.clone()));
    l.op(1, LobbyOp::SetLevel(BlobHash(7)));
    l.op(1, LobbyOp::AddBot(BotKind::Easy));
    l.op(
        1,
        LobbyOp::SetTeam {
            seat: SeatId(1),
            team: sim::TeamId(5),
        },
    );
    for i in [1, 2] {
        l.op(i, LobbyOp::BlobOk(BlobHash(7)));
    }
    let before = l.room.lobby();
    l.back(0);
    let after = l.room.lobby();
    assert_eq!(l.hosts(), ["Mara"]);
    assert_eq!((&after.config, after.level), (&config, Some(BlobHash(7))));
    assert_eq!(after.seats[1..3], before.seats[..2]);
    // The bot has to wait until its new driver has the map, too.
    l.op(0, LobbyOp::SetReady(true));
    assert!(!l.starts(0));
    l.op(0, LobbyOp::BlobOk(BlobHash(7)));
    assert!(l.starts(0));
}

/// The host in between presses in the very moment in which the maker returns.
#[test]
fn a_press_that_comes_too_late_is_no_error() {
    for op in [
        LobbyOp::Start,
        LobbyOp::AddBot(BotKind::Easy),
        LobbyOp::Kick(SeatId(0)),
    ] {
        let mut l = Lobby::with(&["Mara", "Ben", "Cy"]);
        l.close(0);
        l.wait(130 * SECOND, &[]);
        l.back(0);
        let seats = l.names();
        l.pages[1].lobbies = 0;
        l.op(1, op.clone());
        assert_eq!(l.pages[1].error, None, "{op:?}");
        assert_eq!(l.pages[1].lobbies, 1, "the lobby says who is host now");
        // Nobody else is excused, and nobody for long.
        l.op(2, op.clone());
        assert_eq!(l.pages[2].error, Some(ErrorCode::NotAdmin));
        l.wait(2 * SECOND, &[]);
        l.op(1, op);
        assert_eq!(l.pages[1].error, Some(ErrorCode::NotAdmin));
        assert_eq!(l.names(), seats);
        assert!(!l.room.lobby().started);
    }
}

/// Rows move down as somebody returns. What the others send about their old row in that moment is
/// still meant for their own seat, and never hits the one who came.
#[test]
fn a_returning_seat_does_not_get_what_was_meant_for_another() {
    let mut l = Lobby::with(&["Mara", "Ben", "Cy"]);
    l.close(0);
    l.close(1);
    l.wait(130 * SECOND, &[]);
    assert_eq!(l.names(), ["Cy"]);
    // Both take their old rows, whoever is first.
    l.back(1);
    assert_eq!(l.names(), ["Cy", "Ben"]);
    l.back(0);
    assert_eq!(l.names(), ["Mara", "Cy", "Ben"]);
    let skin = LobbyOp::SetSkin {
        seat: SeatId(0),
        skin: Some(BlobHash(5)),
        tombstone: sim::TombstoneMask::SOLID,
    };
    l.op(2, skin.clone());
    assert_eq!(l.pages[2].error, None);
    let skins: Vec<_> = l.room.lobby().seats.iter().map(|s| s.skin).collect();
    assert_eq!(skins, [None, Some(BlobHash(5)), None]);
    // Once the rows have settled, a row is a row.
    l.wait(2 * SECOND, &[]);
    l.op(2, skin);
    assert_eq!(l.pages[2].error, Some(ErrorCode::NotAdmin));
}

#[test]
fn a_host_who_leaves_on_purpose_is_gone_for_good() {
    let mut l = Lobby::with(&["Mara", "Ben", "Cy"]);
    l.op(0, LobbyOp::AddBot(BotKind::Easy));
    l.send(0, ClientMsg::LeaveSeat(SeatId(0)));
    assert_eq!(l.hosts(), ["Ben"]);
    assert!(l.bots_of(1));
    // By the link, as anybody else.
    l.pages[0].token = None;
    l.back(0);
    assert_eq!(l.hosts(), ["Ben"]);
    // Now it is Ben's room, with the same rights.
    l.close(1);
    l.wait(119 * SECOND, &[]);
    assert_eq!(l.host(), "Ben");
    l.wait(SECOND, &[]);
    assert_eq!(l.hosts(), ["Cy"]);
    l.back(1);
    assert_eq!(l.hosts(), ["Ben"]);
}

#[test]
fn a_kick_is_final_for_the_maker_too() {
    let mut l = Lobby::with(&["Mara", "Ben"]);
    l.close(0);
    l.wait(130 * SECOND, &[]);
    l.move_to_another_server();
    l.back(1);
    // The seat they gave up travels as an ordinary one.
    assert_eq!(l.names(), ["Ben", "Mara"]);
    assert_eq!(l.hosts(), ["Ben"]);
    l.op(1, LobbyOp::Kick(SeatId(1)));
    l.back(0);
    assert_eq!(l.pages[0].error, Some(ErrorCode::BadToken));
    assert_eq!(l.hosts(), ["Ben"]);
}

#[test]
fn the_role_survives_the_move_to_another_server() {
    // The host is away when the room moves. The waiting starts anew.
    let mut l = Lobby::with(&["Mara", "Ben"]);
    l.op(0, LobbyOp::AddBot(BotKind::Easy));
    l.close(0);
    l.wait(60 * SECOND, &[]);
    l.move_to_another_server();
    l.back(1);
    l.wait(119 * SECOND, &[]);
    assert_eq!(l.host(), "Mara");
    l.wait(2 * SECOND, &[]);
    assert_eq!(l.hosts(), ["Ben"]);
    assert!(l.bots_of(1));
    // Somebody else is host when it moves, and the maker returns afterwards, first or last.
    for maker_first in [false, true] {
        let mut l = Lobby::with(&["Mara", "Ben"]);
        l.op(0, LobbyOp::AddBot(BotKind::Easy));
        l.close(0);
        l.wait(130 * SECOND, &[]);
        assert_eq!(l.hosts(), ["Ben"]);
        l.move_to_another_server();
        for i in if maker_first { [0, 1] } else { [1, 0] } {
            l.back(i);
        }
        assert_eq!(l.hosts(), ["Mara"]);
        assert!(l.bots_of(0));
        l.wait(300 * SECOND, &[]);
        assert_eq!(l.hosts(), ["Mara"]);
    }
    // Everybody is back at once: nothing has happened.
    let mut l = Lobby::with(&["Mara", "Ben"]);
    l.move_to_another_server();
    l.back(1);
    l.back(0);
    assert_eq!(l.hosts(), ["Mara"]);
}

#[test]
fn in_a_running_match_the_role_moves_at_once_as_before() {
    let mut l = Lobby::with(&["Mara", "Ben"]);
    l.op(0, LobbyOp::AddBot(BotKind::Easy));
    assert!(l.starts(0));
    l.close(0);
    assert_eq!(l.hosts(), ["Ben"]);
    assert!(l.bots_of(1), "the bots need a driver");
    l.back(0);
    assert_eq!(l.hosts(), ["Ben"]);
}

#[test]
fn a_full_room_has_no_place_for_a_late_host_and_passers_by_do_not_cost_theirs() {
    let mut l = Lobby::with(&["Mara", "Ben"]);
    l.close(0);
    l.wait(130 * SECOND, &[]);
    // More people than a room remembers come, and vanish.
    for _ in 0..9 {
        let i = l.join("Eve");
        l.close(i);
        l.wait(31 * SECOND, &[]);
    }
    assert_eq!(l.names(), ["Ben"]);
    for _ in 0..5 {
        l.op(1, LobbyOp::AddBot(BotKind::Easy));
    }
    l.back(0);
    assert_eq!(l.pages[0].error, Some(ErrorCode::RoomFull));
    assert_eq!(l.hosts(), ["Ben"]);
    l.wait(2 * SECOND, &[]);
    l.op(1, LobbyOp::Kick(SeatId(5)));
    l.back(0);
    assert_eq!(l.pages[0].error, None);
    assert_eq!(l.hosts(), ["Mara"]);
}

/// A guest's seat comes back above a harness slot. The host still has to show its claim token.
#[test]
fn a_returning_guest_does_not_cost_the_host_a_claim_token() {
    let mut l = Lobby::with(&["Mara", "Ben"]);
    l.op(0, LobbyOp::AddBot(BotKind::LlmHarness));
    l.op(0, LobbyOp::AddBot(BotKind::LlmHarness));
    let tokens = |l: &Lobby| {
        let mut claims = l.pages[0].claims.clone();
        claims.sort_by_key(|(seat, _)| *seat);
        claims
    };
    let before = tokens(&l);
    l.op(1, LobbyOp::SetReady(false));
    l.close(1);
    l.wait(31 * SECOND, &[]);
    l.back(1);
    assert_eq!(l.whose(1), Some("Ben"));
    // `Lobby::sound` has looked whether every slot has one. Here: whether it is the right one.
    assert_eq!(tokens(&l), before);
}

/// Somebody has two seats, and gets only one of them back because the lobby has filled up. Once that
/// one is gone as well, the other one must not let them in.
#[test]
fn a_seat_that_never_came_back_opens_no_door() {
    for kicked in [false, true] {
        for who in [0, 2] {
            let mut l = Lobby::with(&["Mara", "Ben", "Cy"]);
            l.op(who, LobbyOp::AddLocalSeat);
            l.close(who);
            l.wait(130 * SECOND, &[]);
            let host = if who == 0 { 1 } else { 0 };
            while l.names().len() < 5 {
                l.op(host, LobbyOp::AddBot(BotKind::Easy));
            }
            l.back(who);
            assert_eq!(l.names().len(), 6);
            l.wait(2 * SECOND, &[]);
            let name = l.pages[who].name;
            let row = (0..6).find(|i| l.whose(*i) == Some(name)).unwrap();
            let seat = SeatId(row as u8);
            if !kicked {
                l.send(who, ClientMsg::LeaveSeat(seat));
            } else if who == 0 {
                l.op(who, LobbyOp::Kick(seat)); // The host's own.
            } else {
                l.op(host, LobbyOp::Kick(seat));
            }
            assert!(l.pages[who].conn.is_none());
            let hosts = l.hosts();
            l.back(who);
            assert_eq!(l.pages[who].error, Some(ErrorCode::BadToken), "{name}");
            assert_eq!(l.hosts(), hosts);
        }
    }
}

/// The host gives up one of two seats, and the role with it. The bots stay with their page until it
/// goes, and must not let its player in after a kick.
#[test]
fn bots_open_no_door_either() {
    for moved in [false, true] {
        let mut l = Lobby::with(&["Mara", "Ben"]);
        l.op(0, LobbyOp::AddLocalSeat);
        l.op(0, LobbyOp::AddBot(BotKind::Easy));
        l.send(0, ClientMsg::LeaveSeat(SeatId(0)));
        assert_eq!(l.hosts(), ["Ben"]);
        if moved {
            l.move_to_another_server();
            l.back(1);
        } else {
            l.close(0);
        }
        l.wait(2 * SECOND, &[]);
        assert!(l.bots_of(1), "moved {moved}");
        let row = (0..3).find(|i| l.whose(*i) == Some("Mara")).unwrap();
        l.op(1, LobbyOp::Kick(SeatId(row as u8)));
        l.back(0);
        assert_eq!(l.pages[0].error, Some(ErrorCode::BadToken));
        assert!(l.bots_of(1));
    }
}

fn skin(row: u8) -> LobbyOp {
    LobbyOp::SetSkin {
        seat: SeatId(row),
        skin: Some(BlobHash(5)),
        tombstone: sim::TombstoneMask::SOLID,
    }
}

/// A page sends its book and its figure right after it is welcomed, and its own bot is in the next
/// row. They belong to the player.
#[test]
fn what_a_page_sends_on_its_return_is_for_its_own_seat() {
    let mut l = Lobby::with(&["Mara"]);
    l.op(0, LobbyOp::AddBot(BotKind::Easy));
    l.join("Ben");
    l.close(0);
    l.wait(130 * SECOND, &[]);
    assert_eq!(l.names(), ["Easy Bot", "Ben"]);
    l.back(0);
    l.op(0, skin(0));
    let worn: Vec<_> = l.room.lobby().seats.iter().map(|s| s.skin).collect();
    assert_eq!(worn, [Some(BlobHash(5)), None, None]);
    // And they may use the rows at once, for they have only ever seen these.
    l.op(0, LobbyOp::Kick(SeatId(1)));
    assert_eq!(l.names(), ["Mara", "Ben"]);
}

/// The host stands between a guest who returns and a bot of their own. Whichever lobby they saw, the
/// figure is for a player.
#[test]
fn a_figure_is_never_lost_between_a_player_and_their_bot() {
    let mut l = Lobby::with(&["Mara", "Ben", "Cy"]);
    l.op(1, LobbyOp::SetReady(false));
    l.close(1);
    l.send(0, ClientMsg::LeaveSeat(SeatId(0)));
    assert_eq!(l.hosts(), ["Cy"]);
    l.op(2, LobbyOp::AddBot(BotKind::Easy));
    // Ben's row is the first one from now on.
    l.back(1);
    l.wait(4 * SECOND, &[]);
    l.close(1);
    l.wait(31 * SECOND, &[]);
    assert_eq!(l.names(), ["Cy", "Easy Bot"]);
    l.back(1);
    assert_eq!(l.names(), ["Ben", "Cy", "Easy Bot"]);
    l.op(2, skin(1));
    let worn: Vec<_> = l.room.lobby().seats.iter().map(|s| s.skin).collect();
    assert_eq!(worn, [None, Some(BlobHash(5)), None]);
}

fn book(row: u8) -> LobbyOp {
    LobbyOp::SetSpellbook {
        seat: SeatId(row),
        spellbook: sim::Spellbook {
            name: "For one of them".into(),
            spell_names: Default::default(),
            spells: std::array::from_fn(|_| sim::SpellRef(Vec::new())),
            ultimates: std::array::from_fn(|_| sim::SpellRef(Vec::new())),
            swift: sim::UtilityId(0),
        },
    }
}

#[test]
fn only_in() {
    let books = |l: &Lobby| -> Vec<(String, bool)> {
        let seats = l.room.lobby().seats;
        (seats.into_iter())
            .map(|s| (s.name, s.spellbook.is_some()))
            .collect()
    };
    for moved in ["in"] {
        // Ben's row is above the host, and the host's above the bot.
        let mut l = Lobby::with(&["Mara", "Ben", "Cy"]);
        l.op(1, LobbyOp::SetReady(false));
        l.close(1);
        l.send(0, ClientMsg::LeaveSeat(SeatId(0)));
        l.op(2, LobbyOp::AddBot(BotKind::Easy));
        l.back(1);
        l.wait(4 * SECOND, &[]);
        assert_eq!(l.names(), ["Ben", "Cy", "Easy Bot"]);
        assert_eq!(l.hosts(), ["Cy"]);
        // The row that means both, and then the one that only means the bot.
        let (both, bot) = match moved {
            "in" => {
                l.close(1);
                l.wait(31 * SECOND, &[]);
                assert_eq!(l.names(), ["Cy", "Easy Bot"]);
                l.back(1);
                (1, 2)
            }
            "out" => {
                l.send(1, ClientMsg::LeaveSeat(SeatId(0)));
                (1, 2)
            }
            _ => {
                l.op(2, LobbyOp::Kick(SeatId(0)));
                (1, 2)
            }
        };
        l.pages[2].lobbies = 0;
        l.op(2, book(both));
        assert!(
            books(&l).iter().all(|(_, has)| !has),
            "{moved}: {:?}",
            books(&l)
        );
        assert_eq!(l.pages[2].error, None, "{moved}");
        assert_eq!(l.pages[2].lobbies, 1, "{moved}: they are told the rows");
        l.op(2, book(bot));
        let bots: Vec<_> = books(&l).into_iter().filter(|(_, has)| *has).collect();
        assert_eq!(bots, [("Easy Bot".to_string(), true)], "{moved}");
        // A figure is never for a bot.
        l.op(2, skin(both));
        let seats = l.room.lobby().seats;
        let worn: Vec<_> = seats.iter().filter(|s| s.skin.is_some()).collect();
        assert_eq!(worn.len(), 1);
        assert_eq!(worn[0].name, "Cy", "{moved}");
        // Once the rows have settled, a row is a row.
        l.wait(2 * SECOND, &[]);
        let row = l.names().iter().position(|n| n == "Cy").unwrap();
        l.op(2, book(row as u8));
        assert!(books(&l)[row].1, "{moved}");
    }
}

#[test]
fn only_out() {
    let books = |l: &Lobby| -> Vec<(String, bool)> {
        let seats = l.room.lobby().seats;
        (seats.into_iter())
            .map(|s| (s.name, s.spellbook.is_some()))
            .collect()
    };
    for moved in ["out"] {
        // Ben's row is above the host, and the host's above the bot.
        let mut l = Lobby::with(&["Mara", "Ben", "Cy"]);
        l.op(1, LobbyOp::SetReady(false));
        l.close(1);
        l.send(0, ClientMsg::LeaveSeat(SeatId(0)));
        l.op(2, LobbyOp::AddBot(BotKind::Easy));
        l.back(1);
        l.wait(4 * SECOND, &[]);
        assert_eq!(l.names(), ["Ben", "Cy", "Easy Bot"]);
        assert_eq!(l.hosts(), ["Cy"]);
        // The row that means both, and then the one that only means the bot.
        let (both, bot) = match moved {
            "in" => {
                l.close(1);
                l.wait(31 * SECOND, &[]);
                assert_eq!(l.names(), ["Cy", "Easy Bot"]);
                l.back(1);
                (1, 2)
            }
            "out" => {
                l.send(1, ClientMsg::LeaveSeat(SeatId(0)));
                (1, 2)
            }
            _ => {
                l.op(2, LobbyOp::Kick(SeatId(0)));
                (1, 2)
            }
        };
        l.pages[2].lobbies = 0;
        l.op(2, book(both));
        assert!(
            books(&l).iter().all(|(_, has)| !has),
            "{moved}: {:?}",
            books(&l)
        );
        assert_eq!(l.pages[2].error, None, "{moved}");
        assert_eq!(l.pages[2].lobbies, 1, "{moved}: they are told the rows");
        l.op(2, book(bot));
        let bots: Vec<_> = books(&l).into_iter().filter(|(_, has)| *has).collect();
        assert_eq!(bots, [("Easy Bot".to_string(), true)], "{moved}");
        // A figure is never for a bot.
        l.op(2, skin(both));
        let seats = l.room.lobby().seats;
        let worn: Vec<_> = seats.iter().filter(|s| s.skin.is_some()).collect();
        assert_eq!(worn.len(), 1);
        assert_eq!(worn[0].name, "Cy", "{moved}");
        // Once the rows have settled, a row is a row.
        l.wait(2 * SECOND, &[]);
        let row = l.names().iter().position(|n| n == "Cy").unwrap();
        l.op(2, book(row as u8));
        assert!(books(&l)[row].1, "{moved}");
    }
}

#[test]
fn only_kicked() {
    let books = |l: &Lobby| -> Vec<(String, bool)> {
        let seats = l.room.lobby().seats;
        (seats.into_iter())
            .map(|s| (s.name, s.spellbook.is_some()))
            .collect()
    };
    for moved in ["kicked"] {
        // Ben's row is above the host, and the host's above the bot.
        let mut l = Lobby::with(&["Mara", "Ben", "Cy"]);
        l.op(1, LobbyOp::SetReady(false));
        l.close(1);
        l.send(0, ClientMsg::LeaveSeat(SeatId(0)));
        l.op(2, LobbyOp::AddBot(BotKind::Easy));
        l.back(1);
        l.wait(4 * SECOND, &[]);
        assert_eq!(l.names(), ["Ben", "Cy", "Easy Bot"]);
        assert_eq!(l.hosts(), ["Cy"]);
        // The row that means both, and then the one that only means the bot.
        let (both, bot) = match moved {
            "in" => {
                l.close(1);
                l.wait(31 * SECOND, &[]);
                assert_eq!(l.names(), ["Cy", "Easy Bot"]);
                l.back(1);
                (1, 2)
            }
            "out" => {
                l.send(1, ClientMsg::LeaveSeat(SeatId(0)));
                (1, 2)
            }
            _ => {
                l.op(2, LobbyOp::Kick(SeatId(0)));
                (1, 2)
            }
        };
        l.pages[2].lobbies = 0;
        l.op(2, book(both));
        assert!(
            books(&l).iter().all(|(_, has)| !has),
            "{moved}: {:?}",
            books(&l)
        );
        assert_eq!(l.pages[2].error, None, "{moved}");
        assert_eq!(l.pages[2].lobbies, 1, "{moved}: they are told the rows");
        l.op(2, book(bot));
        let bots: Vec<_> = books(&l).into_iter().filter(|(_, has)| *has).collect();
        assert_eq!(bots, [("Easy Bot".to_string(), true)], "{moved}");
        // A figure is never for a bot.
        l.op(2, skin(both));
        let seats = l.room.lobby().seats;
        let worn: Vec<_> = seats.iter().filter(|s| s.skin.is_some()).collect();
        assert_eq!(worn.len(), 1);
        assert_eq!(worn[0].name, "Cy", "{moved}");
        // Once the rows have settled, a row is a row.
        l.wait(2 * SECOND, &[]);
        let row = l.names().iter().position(|n| n == "Cy").unwrap();
        l.op(2, book(row as u8));
        assert!(books(&l)[row].1, "{moved}");
    }
}

/// A bot can stand above its host, once the host has come back to a lower row.
#[test]
fn a_second_player_is_called_after_the_first_and_not_after_a_bot() {
    let mut l = Lobby::with(&["Mara", "Ben"]);
    l.op(0, LobbyOp::AddBot(BotKind::Easy));
    l.close(1);
    l.send(0, ClientMsg::LeaveSeat(SeatId(0)));
    assert_eq!(l.names(), ["Ben", "Easy Bot"]);
    l.join("Cy");
    l.wait(130 * SECOND, &[]);
    assert_eq!(l.names(), ["Easy Bot", "Cy"]);
    assert_eq!(l.hosts(), ["Cy"]);
    l.op(2, LobbyOp::AddLocalSeat);
    assert_eq!(l.names(), ["Easy Bot", "Cy", "Cy 3"]);
}

/// One page with six seats is one absent player, not six.
#[test]
fn an_absent_page_counts_once() {
    let mut l = Lobby::with(&["Mara"]);
    for _ in 0..3 {
        l.op(0, LobbyOp::AddLocalSeat);
    }
    l.join("Ben");
    assert_eq!(l.room.away_players(), None);
    l.close(0);
    l.close(1);
    assert_eq!(l.room.away_players(), Some(2));
    // The same with seats the lobby has freed.
    l.back(1);
    l.wait(130 * SECOND, &[]);
    assert_eq!(l.names(), ["Ben"]);
    l.close(1);
    assert_eq!(l.room.away_players(), Some(2));
}

/// The last one leaves, and the room is taken by somebody who has nothing to do with them.
#[test]
fn whoever_enters_an_empty_lobby_is_its_host() {
    let mut l = Lobby::with(&["Mara"]);
    l.op(0, LobbyOp::AddBot(BotKind::Easy));
    l.op(0, LobbyOp::AddBot(BotKind::LlmHarness));
    l.send(0, ClientMsg::LeaveSeat(SeatId(0)));
    assert_eq!(l.names(), ["LLM Harness Slot"]);
    l.join("Ben");
    l.wait(2 * SECOND, &[]);
    assert_eq!(l.hosts(), ["Ben"]);
    l.close(1);
    l.wait(60 * SECOND, &[]);
    l.back(1);
    assert_eq!(l.hosts(), ["Ben"]);
}

/// Whatever happens in whatever order: the bots are the host's ([`Lobby::sound`]), and nobody waits
/// longer than two minutes for one.
#[test]
fn nobody_is_stuck_whatever_happens() {
    for seed in 0..400 {
        let mut g = Gen(0x9E37_79B9 * (seed + 1));
        let mut roll = |n: u64| g.next_u64() % n;
        let names = ["Cy", "Dee", "Eve", "Fay", "Gus", "Hal", "Ida"];
        let mut l = Lobby::with(&["Mara", "Ben"]);
        let mut without = 0;
        // Kicked, or gone on purpose, with their last seat.
        let mut out = Vec::new();
        for _ in 0..200 {
            let i = roll(l.pages.len() as u64) as usize;
            let here = l.pages[i].conn.is_some();
            match roll(12) {
                0 | 1 if here => l.close(i),
                2..=4 if !here && l.pages[i].token.is_some() => {
                    l.back(i);
                    if out.contains(&l.pages[i].name) {
                        let p = &l.pages[i];
                        let story = l.story.join("\n");
                        assert!(
                            p.conn.is_none(),
                            "seed {seed}: {} is in again\n{story}",
                            p.name
                        );
                        assert_eq!(p.error, Some(ErrorCode::BadToken), "seed {seed}");
                    }
                    if l.pages[i].conn.is_none() {
                        l.pages[i].token = None; // Full, or kicked.
                    }
                }
                5 if l.pages.len() < 9 => {
                    l.join(names[l.pages.len() - 2]);
                }
                6 if here && roll(4) == 0 => {
                    let mine =
                        |s: &LobbySeat| s.owner == l.pages[i].conn && s.kind == SeatKind::Human;
                    if let Some(s) = l.room.lobby().seats.iter().position(mine) {
                        l.send(i, ClientMsg::LeaveSeat(SeatId(s as u8)));
                        if l.pages[i].conn.is_none() {
                            out.push(l.pages[i].name);
                        }
                    }
                }
                6 if here && roll(3) == 0 => l.op(i, LobbyOp::AddLocalSeat),
                7 if roll(4) == 0 => l.op(i, LobbyOp::AddBot(BotKind::LlmHarness)),
                7 => l.op(i, LobbyOp::AddBot(BotKind::Easy)),
                8 if roll(3) == 0 => {
                    let row = roll(6) as usize;
                    let (whose, seats) = (l.whose(row), l.names().len());
                    l.op(i, LobbyOp::Kick(SeatId(row as u8)));
                    if let Some(name) = whose
                        && l.names().len() < seats
                        && !(0..6).any(|i| l.whose(i) == Some(name))
                    {
                        out.push(name);
                    }
                }
                9 => l.op(i, LobbyOp::SetReady(roll(2) == 0)),
                10 if roll(8) == 0 => {
                    l.move_to_another_server();
                    without = 0;
                }
                _ => {}
            }
            let step = [0, 500, 5_000, 29_000][roll(4) as usize];
            for _ in 0..step / 500 {
                l.wait(500, &[]);
                let somebody = l.pages.iter().any(|p| p.conn.is_some());
                let host = l.hosts();
                assert!(host.len() <= 1, "seed {seed}: {host:?}");
                without = if somebody && host.is_empty() {
                    without + 500
                } else {
                    0
                };
                // Two minutes, and up to six seconds in which others come in.
                assert!(without <= 126_000, "seed {seed}: {:?}", l.room.lobby());
            }
            if step == 0 {
                l.wait(1, &[]);
            }
        }
    }
}
