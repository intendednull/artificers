//! How long a lobby waits for players who are only away, over real sockets. Hours pass by moving
//! the rooms' clock.
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use net::{Transport, TransportEvent, WsNative};
use proto::{
    ClientMsg, PROTO_VERSION, Role, RoomCode, SeatId, SeatToken, ServerMsg, decode_server, encode,
};
use relay::siblings::Siblings;
use relay::{Config, Relay};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::sleep;

const MINUTE: u64 = 60_000;

async fn relay(max_rooms: usize) -> Relay {
    let r = Relay::start(Config {
        addr: "127.0.0.1:0".into(),
        internal_addr: "127.0.0.1:0".into(),
        static_dir: std::env::temp_dir().join("away-lobby-empty"),
        machine_id: "m-a".into(),
        siblings: Siblings::None,
        max_rooms,
    })
    .await
    .unwrap();
    r.set_trust_fly_client_ip(true);
    r
}

async fn new_room(addr: SocketAddr, ip: &str) -> String {
    let mut s = TcpStream::connect(addr).await.unwrap();
    let head = format!(
        "POST /api/rooms HTTP/1.1\r\nHost: x\r\nFly-Client-IP: {ip}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
    );
    s.write_all(head.as_bytes()).await.unwrap();
    let mut text = String::new();
    s.read_to_string(&mut text).await.unwrap();
    let code = text.split("\"room\":\"").nth(1);
    code.unwrap_or_else(|| panic!("{text}"))[..6].into()
}

/// Connected until dropped.
struct Player(WsNative, SeatToken);

/// Joins `room`. `None`: the server does not let them in, or knows no such room.
async fn join(addr: SocketAddr, ip: &str, room: &str, token: Option<SeatToken>) -> Option<Player> {
    let url = format!("ws://{addr}/ws?room={room}");
    let ws = WsNative::connect_with_headers(&url, &[("Fly-Client-IP", ip)]);
    let mut p = Player(ws, SeatToken([0; 16]));
    let hello = ClientMsg::Hello {
        proto: PROTO_VERSION,
        sim_id: 1,
        room: RoomCode(room.into()),
        token,
        name: "Ada".into(),
        role: Role::Player,
        resume_seq: None,
    };
    loop {
        match p.hear().await {
            // A server that lets nobody in may have closed already.
            TransportEvent::Open => {
                let _ = p.0.send(&encode(&hello));
            }
            TransportEvent::Message(bytes) => {
                return match decode_server(&bytes).unwrap() {
                    ServerMsg::Welcome { token, .. } => {
                        p.1 = token.expect("a seat");
                        Some(p)
                    }
                    ServerMsg::Error { .. } => None,
                    other => panic!("{other:?}"),
                };
            }
            TransportEvent::Closed(_) => return None,
        }
    }
}

impl Player {
    fn say(&mut self, m: &ClientMsg) {
        self.0.send(&encode(m)).unwrap();
    }

    async fn hear(&mut self) -> TransportEvent {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(event) = self.0.poll() {
                return event;
            }
            assert!(Instant::now() < end, "no answer");
            sleep(Duration::from_millis(5)).await;
        }
    }
}

/// A lobby its only player has just vanished from.
async fn left_alone(r: &Relay, ip: &str) -> (String, SeatToken) {
    let code = new_room(r.addr, ip).await;
    let p = join(r.addr, ip, &code, None).await.expect("a new room");
    let token = p.1.clone();
    drop(p);
    (code, token)
}

async fn until(what: &str, done: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < end, "never: {what}");
        sleep(Duration::from_millis(20)).await;
    }
}

/// The rooms have noticed that everybody is gone.
async fn quiet(r: &Relay) {
    until("all sockets gone", || r.sockets() == 0).await;
    sleep(Duration::from_millis(300)).await;
}

/// Time enough for every room to look at the clock twice.
async fn settled(r: &Relay) -> usize {
    sleep(Duration::from_millis(2_500)).await;
    r.rooms().0
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_still_leads_to_the_lobby_nine_minutes_later() {
    let r = relay(300).await;
    let (code, token) = left_alone(&r, "192.0.2.1").await;
    quiet(&r).await;
    r.advance_rooms_for_test(9 * MINUTE);
    assert_eq!(settled(&r).await, 1);
    let friend = join(r.addr, "192.0.2.2", &code, None).await;
    let host = join(r.addr, "192.0.2.1", &code, Some(token.clone())).await;
    assert!(friend.is_some() && host.is_some());
    // Ten more minutes from now on, not from the first time.
    drop((friend, host));
    quiet(&r).await;
    r.advance_rooms_for_test(9 * MINUTE);
    assert_eq!(settled(&r).await, 1);
    r.advance_rooms_for_test(MINUTE);
    until("the lobby closes", || r.rooms().0 == 0).await;
    assert!(
        join(r.addr, "192.0.2.1", &code, Some(token))
            .await
            .is_none()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_room_nobody_waits_for_still_closes_after_two_and_a_half_minutes() {
    let r = relay(300).await;
    // Nobody ever came; and somebody left for good.
    new_room(r.addr, "192.0.2.1").await;
    let code = new_room(r.addr, "192.0.2.1").await;
    let mut p = join(r.addr, "192.0.2.1", &code, None).await.unwrap();
    p.say(&ClientMsg::LeaveSeat(SeatId(0)));
    while !matches!(p.hear().await, TransportEvent::Closed(_)) {}
    drop(p);
    quiet(&r).await;
    assert_eq!(r.rooms().0, 2);
    r.advance_rooms_for_test(2 * MINUTE);
    assert_eq!(settled(&r).await, 2);
    r.advance_rooms_for_test(MINUTE);
    until("both close", || r.rooms().0 == 0).await;
}

/// Three lobbies of one address may wait. Of more, the oldest go as soon as they used to.
#[tokio::test(flavor = "multi_thread")]
async fn one_address_keeps_three_lobbies_waiting() {
    let r = relay(300).await;
    let mut codes = Vec::new();
    for _ in 0..5 {
        codes.push(left_alone(&r, "192.0.2.1").await.0);
        quiet(&r).await;
    }
    let other = left_alone(&r, "192.0.2.2").await.0;
    quiet(&r).await;
    r.advance_rooms_for_test(2 * MINUTE);
    assert_eq!(settled(&r).await, 6);
    r.advance_rooms_for_test(MINUTE);
    until("two close", || r.rooms().0 == 4).await;
    assert_eq!(settled(&r).await, 4);
    for (i, code) in codes.iter().enumerate() {
        let open = join(r.addr, "192.0.2.3", code, None).await.is_some();
        assert_eq!(open, i >= 2, "room {i}");
    }
    assert!(join(r.addr, "192.0.2.3", &other, None).await.is_some());
}

/// Fifty places stay free for new rooms, whoever the waiting lobbies belong to.
#[tokio::test(flavor = "multi_thread")]
async fn waiting_lobbies_make_room_when_places_get_scarce() {
    let r = relay(55).await;
    let mut codes = Vec::new();
    for n in 1..=4 {
        codes.push(left_alone(&r, &format!("192.0.2.{n}")).await.0);
        quiet(&r).await;
    }
    r.advance_rooms_for_test(3 * MINUTE);
    assert_eq!(settled(&r).await, 4);
    // Three more rooms, with somebody in them: now two have to go, and the oldest do.
    let mut busy = Vec::new();
    for n in 11..=13 {
        let ip = format!("192.0.2.{n}");
        let code = new_room(r.addr, &ip).await;
        busy.push(join(r.addr, &ip, &code, None).await.unwrap());
    }
    until("two close", || r.rooms().0 == 5).await;
    for (i, code) in codes.iter().enumerate() {
        let open = join(r.addr, "192.0.2.3", code, None).await.is_some();
        assert_eq!(open, i >= 2, "room {i}");
    }
}
