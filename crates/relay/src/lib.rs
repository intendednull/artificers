//! The Fly.io relay (tech §4.5): one binary serving the static client, `POST /api/rooms`,
//! `GET /ws?room=…`, `GET /healthz`, and a `RoomCore` per room (through `net::RoomHost`). It
//! never simulates (D4) and never depends on `sim` logic or `content`.
//!
//! - Rooms live in this Machine's memory ([`rooms`]). A join for a room another Machine owns
//!   is answered, without upgrading, with `fly-replay: instance=<machine id>` after asking the
//!   siblings over the private listener ([`siblings`]). Nobody owns it: the socket is upgraded
//!   and told `Error{RoomNotFound}` (UA `err.join.not_found`).
//! - Draining ([`Relay::drain`], on `SIGTERM`): no new rooms (`fly-replay: elsewhere=true`);
//!   every room is told `Draining` and handed off to a healthy sibling via private
//!   `POST /internal/adopt` (lobby rooms at once; mid-match rooms at the next turn-hash quorum
//!   or 20 s after `SIGTERM`). If no sibling accepts, rooms fall back to running locally until
//!   completion (`kill_timeout`).
//! - Idle: the relay holds no connections of its own, so Fly's proxy can stop the Machine once
//!   clients leave (`auto_stop_machines = "stop"`).
//!
//! [`devproxy`] emulates Fly's replay handling for local two-relay runs and tests.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Request, State, WebSocketUpgrade};
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use proto::{ErrorCode, ImportError, RoomCore, ServerMsg, encode};
use tokio::net::TcpListener;

pub mod chan;
pub mod devproxy;
pub mod rooms;
pub mod siblings;
pub mod statics;

use rooms::{AdoptRefuse, Clock, Entropy, Rooms, normalize_code};
use siblings::{Owners, Siblings};

/// Default soft cap of rooms per Machine (tech §4.5, to be measured).
pub const DEFAULT_MAX_ROOMS: usize = 300;
/// Codes drawn before giving up on creation (collisions are ~1e-9 per draw at 300 rooms).
const CODE_DRAWS: usize = 8;
/// Largest accepted `/internal/adopt` payload (covers `MAX_ROOM_BLOB_BYTES` 8 MiB + log + overhead).
const MAX_ADOPT_BODY: usize = 12 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct Config {
    /// Public listener (`0.0.0.0:8080` on Fly).
    pub addr: String,
    /// Private listener for `/internal/owns` (`fly-local-6pn:8081` on Fly).
    pub internal_addr: String,
    /// The trunk `dist/` directory.
    pub static_dir: PathBuf,
    /// This Machine's id (`FLY_MACHINE_ID`), the target of `fly-replay: instance=`.
    pub machine_id: String,
    pub siblings: Siblings,
    pub max_rooms: usize,
}

impl Config {
    /// Reads the environment (see `main.rs` for the variables).
    pub fn from_env() -> Config {
        let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        let fly_app = var("FLY_APP_NAME");
        let internal_port = 8081;
        let siblings = match (var("RELAY_SIBLINGS"), &fly_app) {
            (Some(list), _) => Siblings::Static(
                list.split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect(),
            ),
            (None, Some(app)) => Siblings::FlyDns {
                app: app.clone(),
                port: internal_port,
            },
            (None, None) => Siblings::None,
        };
        Config {
            addr: var("RELAY_ADDR").unwrap_or_else(|| "0.0.0.0:8080".into()),
            internal_addr: var("RELAY_INTERNAL_ADDR").unwrap_or_else(|| {
                if fly_app.is_some() {
                    format!("fly-local-6pn:{internal_port}")
                } else {
                    format!("127.0.0.1:{internal_port}")
                }
            }),
            static_dir: var("RELAY_STATIC_DIR")
                .unwrap_or_else(|| "dist".into())
                .into(),
            machine_id: var("FLY_MACHINE_ID")
                .or_else(|| var("RELAY_MACHINE_ID"))
                .unwrap_or_else(|| "local".into()),
            siblings,
            max_rooms: var("RELAY_MAX_ROOMS")
                .and_then(|v| v.parse().ok())
                .unwrap_or(DEFAULT_MAX_ROOMS),
        }
    }
}

struct App {
    rooms: Arc<Rooms>,
    owners: Owners,
    static_dir: PathBuf,
    machine_id: String,
    max_rooms: usize,
}

/// A running relay.
pub struct Relay {
    pub addr: SocketAddr,
    pub internal_addr: SocketAddr,
    pub machine_id: String,
    rooms: Arc<Rooms>,
}

impl Relay {
    /// Binds both listeners and serves on the current tokio runtime.
    pub async fn start(cfg: Config) -> std::io::Result<Relay> {
        let rooms = Rooms::start(
            Entropy::open()?,
            Clock::new(),
            cfg.siblings.clone(),
            cfg.machine_id.clone(),
        )?;
        let app = Arc::new(App {
            rooms: Arc::clone(&rooms),
            owners: Owners::new(cfg.siblings.clone()),
            static_dir: cfg.static_dir.clone(),
            machine_id: cfg.machine_id.clone(),
            max_rooms: cfg.max_rooms,
        });
        let public = Router::new()
            .route("/healthz", get(healthz))
            .route("/api/rooms", post(create_room))
            .route("/ws", get(ws))
            .fallback(statics_handler)
            .with_state(Arc::clone(&app));
        // Private 6PN listener ONLY: `/internal/owns` and `/internal/adopt` (contains seat tokens).
        let internal = Router::new()
            .route("/internal/owns", get(owns))
            .route(
                "/internal/adopt",
                post(adopt).layer(DefaultBodyLimit::max(MAX_ADOPT_BODY)),
            )
            .with_state(Arc::clone(&app));
        let listener = TcpListener::bind(&cfg.addr).await?;
        let internal_listener = TcpListener::bind(&cfg.internal_addr).await?;
        let relay = Relay {
            addr: listener.local_addr()?,
            internal_addr: internal_listener.local_addr()?,
            machine_id: cfg.machine_id,
            rooms,
        };
        tokio::spawn(async move {
            let _ = axum::serve(listener, public).await;
        });
        tokio::spawn(async move {
            let _ = axum::serve(internal_listener, internal).await;
        });
        Ok(relay)
    }

    /// Enters draining (tech §4.5 deploys).
    pub fn drain(&self) {
        self.rooms.set_draining();
    }

    /// Overrides the mid-match drain handoff deadline (default 20 s, tech §4.5). For tests.
    pub fn set_handoff_deadline_ms(&self, ms: u64) {
        self.rooms.set_handoff_deadline_ms(ms);
    }

    /// Overrides the per-sibling `POST /internal/adopt` HTTP timeout (default 5 s). For tests.
    pub fn set_adopt_timeout_ms(&self, ms: u64) {
        self.rooms.set_adopt_timeout_ms(ms);
    }

    /// Overrides the empty open-session auto-close TTL (default 5 s). For tests.
    pub fn set_open_session_empty_ttl_ms(&self, ms: u64) {
        self.rooms.set_open_session_empty_ttl_ms(ms);
    }

    /// Overrides Live / Open-Session timing thresholds for fast integration tests.
    pub fn set_live_timings(
        &self,
        fast_forward_max_ticks: u32,
        donor_begin_timeout_ms: u64,
        donor_finish_timeout_ms: u64,
        hidden_tab_leave_ms: u64,
    ) {
        self.rooms.set_live_timings(
            fast_forward_max_ticks,
            donor_begin_timeout_ms,
            donor_finish_timeout_ms,
            hidden_tab_leave_ms,
        );
    }

    /// Rooms on this Machine, and how many are mid-match.
    pub fn rooms(&self) -> (usize, usize) {
        (self.rooms.count(), self.rooms.playing())
    }

    /// Resolves once draining, all pending handoffs have finished or fallen back, and no room is
    /// mid-match: the process may exit.
    pub async fn drained(&self) {
        loop {
            if self.rooms.draining()
                && self.rooms.playing() == 0
                && self.rooms.handoffs_pending() == 0
            {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    }
}

fn query_param<'a>(q: Option<&'a str>, key: &str) -> Option<&'a str> {
    q?.split('&')
        .filter_map(|kv| kv.split_once('='))
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v)
}

/// Fly adds this to replayed requests; a replayed request is never replayed again.
fn was_replayed(h: &HeaderMap) -> bool {
    h.contains_key("fly-replay-src")
}

fn replay(value: &str) -> Response {
    let mut res = (StatusCode::CONFLICT, "replay").into_response();
    if let Ok(v) = HeaderValue::from_str(value) {
        res.headers_mut().insert("fly-replay", v);
    }
    res
}

async fn healthz(State(app): State<Arc<App>>) -> String {
    format!(
        "ok rooms={} playing={} draining={}\n",
        app.rooms.count(),
        app.rooms.playing(),
        app.rooms.draining()
    )
}

fn format_join_log(
    machine: &str,
    room: Option<&str>,
    outcome: &str,
    via_replay: bool,
    target: Option<&str>,
) -> String {
    let room = room.unwrap_or("-");
    match target {
        Some(t) => format!(
            "relay: join machine={machine} room={room} outcome={outcome} target={t} (fly-replay)"
        ),
        None => {
            let via = if via_replay { "fly-replay" } else { "direct" };
            format!("relay: join machine={machine} room={room} outcome={outcome} via={via}")
        }
    }
}

/// `POST /api/rooms`: creates a room on this Machine. `201 {"room":"XXXXXX"}`.
async fn create_room(State(app): State<Arc<App>>, headers: HeaderMap) -> Response {
    if app.rooms.draining() || app.rooms.count() >= app.max_rooms {
        if was_replayed(&headers) {
            return (StatusCode::SERVICE_UNAVAILABLE, "no capacity").into_response();
        }
        println!(
            "relay: room machine={} outcome=replayed target=elsewhere (fly-replay)",
            app.machine_id
        );
        return replay("elsewhere=true");
    }
    for _ in 0..CODE_DRAWS {
        let code = app.rooms.entropy.room_code();
        if app.rooms.owns(&code) || app.owners.find(&code).await.is_some() {
            continue;
        }
        if app.rooms.create(&code) {
            println!("relay: room machine={} room={code} created", app.machine_id);
            let mut res = (StatusCode::CREATED, format!("{{\"room\":\"{code}\"}}")).into_response();
            res.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            );
            return res;
        }
    }
    (StatusCode::SERVICE_UNAVAILABLE, "could not allocate a code").into_response()
}

/// `GET /ws?room=<code>`.
async fn ws(State(app): State<Arc<App>>, upgrade: WebSocketUpgrade, req: Request) -> Response {
    let replayed = was_replayed(req.headers());
    let code = query_param(req.uri().query(), "room").and_then(normalize_code);
    if let Some(code) = &code
        && !app.rooms.owns(code)
        && !replayed
    {
        let mut owner = app.owners.find_for_join(code, &app.machine_id).await;
        if owner.as_deref() == Some(app.machine_id.as_str()) {
            app.owners.forget(code);
            owner = app.owners.find_for_join(code, &app.machine_id).await;
        }
        if let Some(owner) = owner
            && owner != app.machine_id
        {
            println!(
                "{}",
                format_join_log(
                    &app.machine_id,
                    Some(code.as_str()),
                    "replayed",
                    false,
                    Some(owner.as_str()),
                )
            );
            return replay(&format!("instance={owner}"));
        }
    }
    let max = net::ws_config();
    let upgrade = upgrade
        .max_message_size(max.max_message_size.unwrap_or(1 << 17))
        .max_frame_size(max.max_frame_size.unwrap_or(1 << 17));
    let rooms = Arc::clone(&app.rooms);
    let machine_id = app.machine_id.clone();
    upgrade.on_upgrade(move |mut socket| async move {
        match code.as_deref().and_then(|c| rooms.join(c)) {
            Some(ends) => {
                let room = code.as_deref();
                ends.run_with_hook(socket, |msg| match msg {
                    ServerMsg::Welcome { .. } => {
                        println!(
                            "{}",
                            format_join_log(&machine_id, room, "welcomed", replayed, None)
                        );
                    }
                    ServerMsg::Error {
                        code: ErrorCode::RoomNotFound,
                    } => {
                        println!(
                            "{}",
                            format_join_log(&machine_id, room, "not_found", replayed, None)
                        );
                    }
                    ServerMsg::Error { code: err } => {
                        let outcome = format!("refused({err:?})");
                        println!(
                            "{}",
                            format_join_log(&machine_id, room, &outcome, replayed, None)
                        );
                    }
                    _ => {}
                })
                .await;
            }
            None => {
                println!(
                    "{}",
                    format_join_log(&machine_id, code.as_deref(), "not_found", replayed, None)
                );
                let msg = encode(&ServerMsg::Error {
                    code: ErrorCode::RoomNotFound,
                });
                let _ = socket
                    .send(axum::extract::ws::Message::Binary(msg.into()))
                    .await;
                chan::close_gracefully(socket).await;
            }
        }
    })
}

/// `GET /internal/owns?room=<code>` (private listener): `200 <machine id>` or `404`.
async fn owns(State(app): State<Arc<App>>, req: Request) -> Response {
    match query_param(req.uri().query(), "room").and_then(normalize_code) {
        Some(code) if app.rooms.owns(&code) => app.machine_id.clone().into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

/// `POST /internal/adopt?room=<code>` (private listener ONLY): adopts an exported room from a
/// draining sibling (tech §4.5). Registers the room before answering `200`. Refuses when
/// draining, at room capacity, already owned, or on version/payload mismatch. Never logs `body`
/// (contains seat tokens).
async fn adopt(State(app): State<Arc<App>>, uri: Uri, body: Bytes) -> Response {
    let Some(code) = query_param(uri.query(), "room").and_then(normalize_code) else {
        return (StatusCode::BAD_REQUEST, "bad room code").into_response();
    };
    if app.rooms.draining() {
        println!(
            "relay: handoff machine={} room={code} outcome=refused(draining)",
            app.machine_id
        );
        return (StatusCode::SERVICE_UNAVAILABLE, "draining").into_response();
    }
    if app.rooms.count() >= app.max_rooms {
        println!(
            "relay: handoff machine={} room={code} outcome=refused(capacity)",
            app.machine_id
        );
        return (StatusCode::SERVICE_UNAVAILABLE, "at capacity").into_response();
    }
    let cfg = app.rooms.room_config(code.clone());
    let now = app.rooms.clock.now();
    let room = match RoomCore::import(cfg, &body, now) {
        Ok(r) => r,
        Err(ImportError::VersionMismatch) => {
            println!(
                "relay: handoff machine={} room={code} outcome=refused(version)",
                app.machine_id
            );
            return (StatusCode::UNPROCESSABLE_ENTITY, "version mismatch").into_response();
        }
        Err(ImportError::Malformed) => {
            println!(
                "relay: handoff machine={} room={code} outcome=refused(malformed)",
                app.machine_id
            );
            return (StatusCode::BAD_REQUEST, "malformed").into_response();
        }
    };
    match app.rooms.adopt(&code, room, app.max_rooms) {
        Ok(()) => {
            println!(
                "relay: handoff machine={} room={code} outcome=adopted",
                app.machine_id
            );
            (StatusCode::OK, app.machine_id.clone()).into_response()
        }
        Err(AdoptRefuse::Draining) => {
            println!(
                "relay: handoff machine={} room={code} outcome=refused(draining)",
                app.machine_id
            );
            (StatusCode::SERVICE_UNAVAILABLE, "draining").into_response()
        }
        Err(AdoptRefuse::AtCapacity) => {
            println!(
                "relay: handoff machine={} room={code} outcome=refused(capacity)",
                app.machine_id
            );
            (StatusCode::SERVICE_UNAVAILABLE, "at capacity").into_response()
        }
        Err(AdoptRefuse::AlreadyOwned) => {
            println!(
                "relay: handoff machine={} room={code} outcome=refused(already_owned)",
                app.machine_id
            );
            (StatusCode::CONFLICT, "already owned").into_response()
        }
        Err(AdoptRefuse::Stopped) => (StatusCode::SERVICE_UNAVAILABLE, "stopped").into_response(),
    }
}

async fn statics_handler(State(app): State<Arc<App>>, req: Request) -> Response {
    statics::serve(&app.static_dir, req.method(), req.uri(), req.headers()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn join_log_lines_contain_only_machine_room_and_outcome() {
        assert_eq!(
            format_join_log("m-a", Some("ABC234"), "welcomed", false, None),
            "relay: join machine=m-a room=ABC234 outcome=welcomed via=direct"
        );
        assert_eq!(
            format_join_log("m-a", Some("ABC234"), "welcomed", true, None),
            "relay: join machine=m-a room=ABC234 outcome=welcomed via=fly-replay"
        );
        assert_eq!(
            format_join_log("m-b", Some("ABC234"), "replayed", false, Some("m-a")),
            "relay: join machine=m-b room=ABC234 outcome=replayed target=m-a (fly-replay)"
        );
        assert_eq!(
            format_join_log("m-b", None, "not_found", false, None),
            "relay: join machine=m-b room=- outcome=not_found via=direct"
        );
    }
}
