//! Browser proof for the P2P fallback (tech §4.6), driven by `scripts/p2p-proof.mjs`. Not part
//! of the shipped client.
//!
//! One page hosts (`P2pHost` + its own `Session` over `Loopback`), the other joins
//! (`Session` over `RtcWeb`). The driver carries the invite and answer codes between them like
//! a player pasting into chat, readies both, starts, and lets each page play
//! `proto::testkit::FakeSim` frames on a timer until the match ends; both pages must report the
//! same turn-hash trail.
//!
//! Build: `cargo build -p net --example p2p_proof --target wasm32-unknown-unknown`, then
//! `wasm-bindgen --target web`. Natively this compiles to nothing.

#[cfg(target_arch = "wasm32")]
mod web {
    use std::cell::RefCell;

    use net::testkit::{FakeFactory, play_frame};
    use net::{
        HostEvent, Loopback, P2pHost, RtcConfig, RtcWeb, Session, SessionConfig, SessionState,
        Transport, TransportKind,
    };
    use proto::testkit::{FakeRules, FakeSim, Gen};
    use proto::{LobbyOp, Role, RoomCode};
    use wasm_bindgen::prelude::*;

    const ROOM: &str = "P2PH05";
    const SIM_ID: u64 = 7;

    fn factory() -> FakeFactory {
        FakeFactory {
            rules: FakeRules {
                turn_limit: 20,
                ..FakeRules::default()
            },
        }
    }

    fn rtc_config(stun: &str) -> RtcConfig {
        RtcConfig {
            stun: stun
                .split(',')
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect(),
        }
    }

    enum Mode {
        Host(Box<HostPage>),
        Guest {
            link: Option<RtcWeb>,
            room: String,
            me: Option<Box<Session<RtcWeb, FakeSim, FakeFactory>>>,
        },
    }

    struct HostPage {
        host: P2pHost,
        me: Session<Loopback, FakeSim, FakeFactory>,
        invites: Vec<String>,
        events: Vec<String>,
        level_set: bool,
    }

    struct Page {
        role: Mode,
        rng: Gen,
    }

    thread_local! {
        static PAGE: RefCell<Option<Page>> = const { RefCell::new(None) };
    }

    fn with<R>(f: impl FnOnce(&mut Page) -> R) -> Result<R, JsValue> {
        PAGE.with(|p| {
            p.borrow_mut()
                .as_mut()
                .map(f)
                .ok_or_else(|| JsValue::from_str("no page role yet"))
        })
    }

    fn entropy() -> Box<dyn FnMut() -> [u8; 16]> {
        // The client uses crypto.getRandomValues; Math.random is enough for a proof.
        Box::new(|| std::array::from_fn(|_| (js_sys::Math::random() * 256.0) as u8))
    }

    fn once<T: 'static>(t: T, dead: fn() -> T) -> Box<dyn FnMut() -> T> {
        let mut t = Some(t);
        Box::new(move || t.take().unwrap_or_else(dead))
    }

    fn dead_loopback() -> Loopback {
        Loopback::pair().0
    }

    #[wasm_bindgen]
    pub fn host_new(stun: &str, seed: u32) {
        let (host, mine) = P2pHost::new(RoomCode(ROOM.into()), rtc_config(stun), entropy());
        let cfg = SessionConfig::new(
            RoomCode(ROOM.into()),
            "Host",
            Role::Player,
            SIM_ID,
            TransportKind::P2p,
        );
        let me = Session::new(cfg, once(mine, dead_loopback), factory());
        PAGE.with(|p| {
            *p.borrow_mut() = Some(Page {
                role: Mode::Host(Box::new(HostPage {
                    host,
                    me,
                    invites: Vec::new(),
                    events: Vec::new(),
                    level_set: false,
                })),
                rng: Gen(u64::from(seed)),
            })
        });
    }

    /// Host: starts an invite; its code shows up in `take_invite`.
    #[wasm_bindgen]
    pub fn host_invite() -> Result<u16, JsValue> {
        with(|p| match &mut p.role {
            Mode::Host(h) => h.host.invite().map_err(|e| format!("{e:?}").into()),
            _ => Err(JsValue::from_str("not the host")),
        })?
    }

    #[wasm_bindgen]
    pub fn take_invite() -> Result<Option<String>, JsValue> {
        with(|p| match &mut p.role {
            Mode::Host(h) => h.invites.pop(),
            _ => None,
        })
    }

    #[wasm_bindgen]
    pub fn host_accept(answer: &str) -> Result<u16, JsValue> {
        with(|p| match &mut p.role {
            Mode::Host(h) => h.host.accept(answer).map_err(|e| format!("{e:?}").into()),
            _ => Err(JsValue::from_str("not the host")),
        })?
    }

    /// Host: the tab is leaving (`pagehide`).
    #[wasm_bindgen]
    pub fn host_shutdown() -> Result<(), JsValue> {
        with(|p| {
            if let Mode::Host(h) = &mut p.role {
                h.host.shutdown();
            }
        })
    }

    /// Guest: answers an invite. The answer code shows up in `take_answer`.
    #[wasm_bindgen]
    pub fn guest_new(stun: &str, invite: &str, seed: u32) -> Result<(), JsValue> {
        let (link, room) = RtcWeb::answer(&rtc_config(stun), invite)
            .map_err(|e| JsValue::from_str(&format!("invalid invite: {e:?}")))?;
        PAGE.with(|p| {
            *p.borrow_mut() = Some(Page {
                role: Mode::Guest {
                    link: Some(link),
                    room,
                    me: None,
                },
                rng: Gen(u64::from(seed)),
            })
        });
        Ok(())
    }

    #[wasm_bindgen]
    pub fn take_answer() -> Result<Option<String>, JsValue> {
        with(|p| match &p.role {
            Mode::Guest { link: Some(l), .. } => l.local_code().and_then(Result::ok),
            _ => None,
        })
    }

    /// Both: ready up. Host: also `Start` when `start` is set.
    #[wasm_bindgen]
    pub fn lobby(ready: bool, start: bool) -> Result<(), JsValue> {
        with(|p| {
            let r = match &mut p.role {
                Mode::Host(h) => {
                    let mut r = h.me.lobby_op(LobbyOp::SetReady(ready));
                    if start {
                        r = r.and_then(|_| h.me.lobby_op(LobbyOp::Start));
                    }
                    r
                }
                Mode::Guest { me: Some(me), .. } => me.lobby_op(LobbyOp::SetReady(ready)),
                Mode::Guest { .. } => return Err(JsValue::from_str("not connected")),
            };
            r.map_err(|_| JsValue::from_str("not connected"))
        })?
    }

    /// One frame: handshakes, room, session, play. Returns the page's status as JSON.
    #[wasm_bindgen]
    pub fn frame(now_ms: f64) -> Result<String, JsValue> {
        let now = now_ms as u64;
        with(|p| {
            let rng = &mut p.rng;
            match &mut p.role {
                Mode::Host(h) => {
                    let HostPage {
                        host,
                        me,
                        invites,
                        events,
                        level_set,
                    } = &mut **h;
                    for ev in host.pump(now) {
                        match ev {
                            HostEvent::Invite { code, .. } => invites.push(code),
                            other => events.push(format!("{other:?}")),
                        }
                    }
                    me.pump(now);
                    if !*level_set && *me.state() == SessionState::Lobby {
                        *level_set = me.set_level(vec![1, 2, 3, 4]).is_ok();
                    }
                    play_frame(me, rng);
                    // The room answers this frame's messages in the same frame.
                    host.pump(now);
                    status(me, events.join("; "))
                }
                Mode::Guest { link, room, me } => {
                    if me.is_none() && link.as_ref().is_some_and(RtcWeb::is_open) {
                        let cfg = SessionConfig::new(
                            RoomCode(room.clone()),
                            "Guest",
                            Role::Player,
                            SIM_ID,
                            TransportKind::P2p,
                        );
                        let t = link.take().unwrap();
                        *me = Some(Box::new(Session::new(cfg, once(t, dead_rtc), factory())));
                    }
                    let Some(s) = me else {
                        let closed = link.as_mut().map(|l| {
                            // Surface a failed handshake without consuming a pending `Open`.
                            if let Some(Err(e)) = l.local_code() {
                                return format!("{e:?}");
                            }
                            String::new()
                        });
                        return format!(
                            r#"{{"state":"Handshake","note":{:?}}}"#,
                            closed.unwrap_or_default()
                        );
                    };
                    s.pump(now);
                    play_frame(s, rng);
                    status(s, String::new())
                }
            }
        })
    }

    fn dead_rtc() -> RtcWeb {
        // Never opens: P2P cannot reconnect, the host is the room (tech §4.6 v1 limit).
        let mut r = RtcWeb::offer(&RtcConfig::default(), 0, "");
        r.close();
        r
    }

    fn status<T: Transport>(s: &Session<T, FakeSim, FakeFactory>, note: String) -> String {
        let seats = s.lobby().map_or(0, |l| l.seats.len());
        let ready = s
            .lobby()
            .map_or(0, |l| l.seats.iter().filter(|x| x.ready).count());
        let (turns, last, outcome) = match s.lockstep() {
            Some(ls) => (
                ls.hash_trail().len(),
                ls.hash_trail()
                    .last()
                    .map(|h| format!("{}:{}:{:016x}", h.turn, h.tick, h.hash))
                    .unwrap_or_default(),
                ls.outcome().map(|o| format!("{o:?}")).unwrap_or_default(),
            ),
            None => (0, String::new(), String::new()),
        };
        let trail = s
            .lockstep()
            .map(|ls| {
                ls.hash_trail()
                    .iter()
                    .fold(0xcbf2_9ce4_8422_2325u64, |h, t| {
                        (h ^ t.hash ^ u64::from(t.turn)).wrapping_mul(0x0100_0000_01b3)
                    })
            })
            .unwrap_or(0);
        format!(
            r#"{{"state":{:?},"badge":{:?},"seats":{seats},"ready":{ready},"turns":{turns},"last":{last:?},"trail":"{trail:016x}","outcome":{outcome:?},"rtt":{},"note":{note:?}}}"#,
            format!("{:?}", s.state()),
            format!("{:?}", s.badge()),
            s.rtt().map_or(-1, |r| r as i64),
        )
    }
}
