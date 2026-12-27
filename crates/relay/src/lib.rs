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
//! - Idle ([`Relay::sleep_when_idle`], [`idle`]): with `RELAY_IDLE_EXIT_SECS` set, a relay that
//!   has had no room, party or socket for that long stops accepting connections and exits 0.
//!
//! [`devproxy`] emulates Fly's replay handling for local two-relay runs and tests.

use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::{ConnectInfo, DefaultBodyLimit, Request, State, WebSocketUpgrade};
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use proto::{
    ErrorCode, ImportError, PARTY_MAX_MSG, PartyClientMsg, PartyConfig, PartyCore, PartyErrorCode,
    PartySecret, PartyServerMsg, RoomCore, ServerMsg, decode_party_client, derive_party_code,
    encode, normalize_party_code, party_code_log_id, verify_party_secret,
};
use tokio::net::TcpListener;
use tokio::sync::{Notify, Semaphore};
use tokio::task::JoinHandle;

pub mod chan;
pub mod devproxy;
mod feedback;
pub mod idle;
pub mod parties;
pub mod rooms;
mod shares;
pub mod siblings;
pub mod statics;

use idle::Activity;
use parties::{
    FirstWsFrame, MAX_PARTY_ADOPT_BODY, MAX_REVIVE_BODY, OwnerState, PARTY_OWNER_STATE_HEADER,
    Parties, PartyConcurrentLimits, PartyLimiter, PartyOwners, PartyRateLimits, extract_client_ip,
    parse_revive_json, read_first_data_frame, read_first_revive_frame, send_party_error_and_close,
};
use rooms::{AdoptRefuse, Clock, Entropy, Rooms, normalize_code};
use siblings::{Owners, Siblings};

/// Default soft cap of rooms per Machine (tech §4.5, to be measured).
pub const DEFAULT_MAX_ROOMS: usize = 300;
/// Codes drawn before giving up on creation (collisions are ~1e-9 per draw at 300 rooms).
const CODE_DRAWS: usize = 8;
/// Largest accepted `/internal/adopt` payload (covers `MAX_ROOM_BLOB_BYTES` 8 MiB + log + overhead).
const MAX_ADOPT_BODY: usize = 12 * 1024 * 1024;
/// Time limit for reading an incoming `/internal/adopt` body.
const ADOPT_BODY_READ_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
/// Time limit for waiting on incoming handoff byte budget.
const ADOPT_BUDGET_WAIT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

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
    room_limiter: PartyLimiter,
    rooms: Arc<Rooms>,
    handoff_in: Arc<Semaphore>,
    owners: Owners,
    parties: Arc<Parties>,
    party_owners: Arc<PartyOwners>,
    party_limiter: Arc<PartyLimiter>,
    trust_fly_client_ip: AtomicBool,
    feedback: feedback::Service,
    static_dir: PathBuf,
    machine_id: String,
    max_rooms: usize,
    activity: Activity,
}

/// A running relay.
pub struct Relay {
    pub addr: SocketAddr,
    pub internal_addr: SocketAddr,
    pub machine_id: String,
    rooms: Arc<Rooms>,
    parties: Arc<Parties>,
    party_limiter: Arc<PartyLimiter>,
    app: Arc<App>,
    stop_serving: Arc<Notify>,
    serving: Mutex<Option<JoinHandle<()>>>,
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
        let party_owners = Arc::new(PartyOwners::new(cfg.siblings.clone()));
        let parties = Parties::start(
            Entropy::open()?,
            Clock::new(),
            cfg.siblings.clone(),
            Arc::clone(&party_owners),
            cfg.machine_id.clone(),
        )?;
        parties.attach_rooms(rooms.clone());
        let party_limiter = Arc::new(PartyLimiter::new(PartyRateLimits::default()));
        // Only trust `Fly-Client-IP` when deployed behind Fly Proxy (`FLY_APP_NAME` set).
        let trust_fly_client_ip = std::env::var("FLY_APP_NAME")
            .ok()
            .is_some_and(|v| !v.is_empty());
        let room_limiter = PartyLimiter::new(PartyRateLimits {
            create_per_window: 64,
            ..PartyRateLimits::default()
        });
        room_limiter.set_concurrent_limits(PartyConcurrentLimits {
            parties_per_v4: 48,
            parties_per_v6_64: 48,
            parties_per_v6_56: 96,
            sockets_per_v4: 128,
            sockets_per_v6_64: 128,
            sockets_per_v6_56: 256,
        });
        let app = Arc::new(App {
            room_limiter,
            rooms: Arc::clone(&rooms),
            handoff_in: Arc::new(Semaphore::new(rooms::HANDOFF_BUDGET_BYTES)),
            owners: Owners::new(cfg.siblings.clone()),
            parties: Arc::clone(&parties),
            party_owners,
            party_limiter: Arc::clone(&party_limiter),
            trust_fly_client_ip: AtomicBool::new(trust_fly_client_ip),
            feedback: feedback::Service::from_env(),
            static_dir: cfg.static_dir.clone(),
            machine_id: cfg.machine_id.clone(),
            max_rooms: cfg.max_rooms,
            activity: Activity::default(),
        });
        let public = Router::new()
            .route("/healthz", get(healthz))
            .route("/api/feedback", post(feedback::submit))
            .route("/api/rooms", post(create_room))
            .route("/api/parties", post(create_party))
            .route(
                "/api/parties/revive",
                post(revive_party).layer(DefaultBodyLimit::max(MAX_REVIVE_BODY)),
            )
            .route("/ws", get(ws))
            .route("/ws/party", get(ws_party))
            .fallback(statics_handler)
            .layer(axum::middleware::from_fn_with_state(
                Arc::clone(&app),
                count_answer,
            ))
            .with_state(Arc::clone(&app));
        // Private 6PN listener ONLY: `/internal/owns` and `/internal/adopt` (contains seat/party tokens).
        let internal = Router::new()
            .route("/internal/owns", get(owns))
            .route(
                "/internal/watch-key",
                post(register_watch).layer(DefaultBodyLimit::max(32)),
            )
            .route(
                "/internal/adopt",
                post(adopt).layer(DefaultBodyLimit::max(MAX_ADOPT_BODY)),
            )
            .with_state(Arc::clone(&app));
        let listener = TcpListener::bind(&cfg.addr).await?;
        let internal_listener = TcpListener::bind(&cfg.internal_addr).await?;
        let addr = listener.local_addr()?;
        let internal_addr = internal_listener.local_addr()?;
        // Live input batches are tiny and latency-bound: send each at once rather than letting
        // Nagle's algorithm hold it for the previous segment's ack
        // (`docs/handoff/live-netcode-options.md` §2).
        let listener =
            axum::serve::ListenerExt::tap_io(listener, |tcp: &mut tokio::net::TcpStream| {
                let _ = tcp.set_nodelay(true);
            });
        let stop_serving = Arc::new(Notify::new());
        let stop = Arc::clone(&stop_serving);
        let serving = tokio::spawn(async move {
            let _ = axum::serve(
                listener,
                public.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .with_graceful_shutdown(async move { stop.notified().await })
            .await;
        });
        tokio::spawn(async move {
            let _ = axum::serve(internal_listener, internal).await;
        });
        Ok(Relay {
            addr,
            internal_addr,
            machine_id: cfg.machine_id,
            rooms,
            parties,
            party_limiter,
            app,
            stop_serving,
            serving: Mutex::new(Some(serving)),
        })
    }

    /// Enters draining (tech §4.5 deploys).
    pub fn drain(&self) {
        self.rooms.set_draining();
        self.parties.set_draining();
    }

    /// Overrides the mid-match drain handoff deadline (default 20 s, tech §4.5). For tests.
    pub fn set_handoff_deadline_ms(&self, ms: u64) {
        self.rooms.set_handoff_deadline_ms(ms);
    }

    /// Overrides the per-sibling `POST /internal/adopt` HTTP timeout (default 5 s). For tests.
    pub fn set_adopt_timeout_ms(&self, ms: u64) {
        self.rooms.set_adopt_timeout_ms(ms);
        self.parties.set_adopt_timeout_ms(ms);
    }

    /// Overrides the empty-party idle TTL (default 150 s, hub-spec §4.2). For tests.
    pub fn set_party_idle_ttl_ms(&self, ms: u64) {
        self.parties.set_idle_ttl_ms(ms);
    }

    /// Overrides the unjoined-party TTL (default 30 s, H2). For tests.
    pub fn set_party_unjoined_ttl_ms(&self, ms: u64) {
        self.parties.set_unjoined_ttl_ms(ms);
    }

    /// Overrides the un-welcomed party WS hello deadline (default 10 s, H3). For tests.
    pub fn set_party_hello_timeout_ms(&self, ms: u64) {
        self.parties.set_hello_timeout_ms(ms);
    }

    /// Overrides per-IP party rate limits. For tests.
    pub fn set_party_rate_limits(&self, limits: PartyRateLimits) {
        self.party_limiter.set_limits(limits);
    }

    /// Overrides per-IP concurrent party/socket limits (R2). For tests.
    pub fn set_party_concurrent_limits(&self, limits: PartyConcurrentLimits) {
        self.party_limiter.set_concurrent_limits(limits);
    }

    /// Overrides the initial post-revival sibling tie-break cadence (default 250 ms). For tests.
    pub fn set_party_revival_recheck_ms(&self, ms: u64) {
        self.parties.set_revival_recheck_ms(ms);
    }

    /// Overrides the delay before a joined revival promotes to `EstablishedRevival`. For tests.
    pub fn set_party_established_after_ms(&self, ms: u64) {
        self.parties.set_established_after_ms(ms);
    }

    /// Current active `(parties, sockets)` tracked for `ip` (R2). For tests.
    pub fn party_active_counts(&self, ip: IpAddr) -> (u32, u32) {
        (
            self.party_limiter.active_parties_for(ip),
            self.party_limiter.active_sockets_for(ip),
        )
    }

    /// Overrides whether `Fly-Client-IP` is trusted for per-IP party rate limits. For tests.
    pub fn set_trust_fly_client_ip(&self, trust: bool) {
        self.app.trust_fly_client_ip.store(trust, Ordering::Relaxed);
    }

    /// Overrides the empty open-session auto-close TTL (default 5 s). For tests.
    pub fn set_open_session_empty_ttl_ms(&self, ms: u64) {
        self.rooms.set_open_session_empty_ttl_ms(ms);
    }

    /// Advance the room pump clock for socket tests without sleeping for minutes.
    #[doc(hidden)]
    pub fn advance_party_for_test(&self, ms: u64) {
        self.parties
            .clock_offset_ms
            .fetch_add(ms, Ordering::Relaxed);
    }
    #[doc(hidden)]
    pub fn advance_rooms_for_test(&self, ms: u64) {
        self.rooms
            .clock_offset_ms
            .fetch_add(ms, std::sync::atomic::Ordering::Relaxed);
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

    /// Active parties on this Machine.
    pub fn parties(&self) -> usize {
        self.parties.count()
    }

    /// WebSockets open on this Machine.
    pub fn sockets(&self) -> usize {
        self.app.activity.sockets.get()
    }

    /// Keeps the idle time that `/healthz` reports, and resolves with it once there has been no
    /// room, party or socket for `after` (`None`: never). By then the relay takes no new rooms or
    /// parties and accepts no connections, and the process should exit.
    pub async fn sleep_when_idle(&self, after: Option<std::time::Duration>) -> std::time::Duration {
        let activity = &self.app.activity;
        let mut since = tokio::time::Instant::now();
        loop {
            if self.rooms.count() > 0 || self.parties.count() > 0 || activity.sockets.get() > 0 {
                since = tokio::time::Instant::now();
            }
            let idle = since.elapsed();
            activity.set_idle(idle);
            if idle::due(idle, after, activity.answers.get())
                && self.rooms.close_if_empty(&self.parties)
            {
                self.stop_serving(idle::CLOSE_GRACE).await;
                return idle;
            }
            tokio::time::sleep(idle::look_every(after)).await;
        }
    }

    /// Stops accepting connections and lets open answers finish, for at most `within`.
    async fn stop_serving(&self, within: std::time::Duration) {
        self.stop_serving.notify_one();
        let serving = self.serving.lock().ok().and_then(|mut s| s.take());
        if let Some(serving) = serving {
            let _ = tokio::time::timeout(within, serving).await;
        }
    }

    /// Resolves once draining, all pending handoffs (rooms and parties) have finished or fallen
    /// back, and no room is mid-match: the process may exit.
    pub async fn drained(&self) {
        loop {
            if self.rooms.draining()
                && self.rooms.playing() == 0
                && self.rooms.handoffs_pending() == 0
                && self.parties.handoffs_pending() == 0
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

fn client_ip(app: &App, headers: &HeaderMap, peer: SocketAddr) -> IpAddr {
    extract_client_ip(
        app.trust_fly_client_ip.load(Ordering::Relaxed),
        headers,
        peer,
    )
}

/// Counts a request as being answered until its handler returns. A file download goes on after
/// that and carries its own count ([`statics::serve`]).
async fn count_answer(State(app): State<Arc<App>>, req: Request, next: Next) -> Response {
    let _answer = app.activity.answers.open();
    next.run(req).await
}

async fn healthz(State(app): State<Arc<App>>) -> String {
    format!(
        "ok rooms={} playing={} parties={} sockets={} idle_s={} draining={}\n",
        app.rooms.count(),
        app.rooms.playing(),
        app.parties.count(),
        app.activity.sockets.get(),
        app.activity.idle().as_secs(),
        app.rooms.draining()
    )
}

// A Lab or Practice code can be used to join a party's open session.
// Log the routing outcome without the address, even at creation time.
fn format_join_log(machine: &str, outcome: &str, via_replay: bool, target: Option<&str>) -> String {
    match target {
        Some(t) => {
            format!("relay: join machine={machine} outcome={outcome} target={t} (fly-replay)")
        }
        None => {
            let via = if via_replay { "fly-replay" } else { "direct" };
            format!("relay: join machine={machine} outcome={outcome} via={via}")
        }
    }
}

/// `POST /api/rooms`: creates a room on this Machine. `201 {"room":"XXXXXX"}`.
async fn create_room(
    State(app): State<Arc<App>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    let ip = client_ip(&app, &headers, peer);
    if !app.room_limiter.allow_create(ip) {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    }
    let Some(slot) = app.room_limiter.acquire_party_slot(ip) else {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    };
    let slot = Arc::new(slot);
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
        if app
            .rooms
            .create_with_slot(&code, Some(Arc::clone(&slot)), Some(ip), app.max_rooms)
        {
            println!("relay: room machine={} created", app.machine_id);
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

/// `GET /ws?room=<code>` (or `/ws?party=<code>`, hub-spec §4.1).
async fn ws(
    State(app): State<Arc<App>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    upgrade: WebSocketUpgrade,
    req: Request,
) -> Response {
    if query_param(req.uri().query(), "room").is_none()
        && query_param(req.uri().query(), "party").is_some()
    {
        return ws_party(State(app), ConnectInfo(peer), upgrade, req).await;
    }
    let ip = client_ip(&app, req.headers(), peer);
    static ROOM_SOCKETS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1500);
    let Ok(machine_slot) = ROOM_SOCKETS.try_acquire() else {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    };
    let Some(slot) = app.room_limiter.acquire_socket_slot(ip) else {
        println!("relay: room socket outcome=busy");
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    };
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
                format_join_log(&app.machine_id, "replayed", false, Some(owner.as_str()),)
            );
            return replay(&format!("instance={owner}"));
        }
    }
    let max = net::ws_config();
    let upgrade = upgrade
        .read_buffer_size(4096)
        .write_buffer_size(0)
        .max_message_size(max.max_message_size.unwrap_or(1 << 17))
        .max_frame_size(max.max_frame_size.unwrap_or(1 << 17));
    let rooms = Arc::clone(&app.rooms);
    let machine_id = app.machine_id.clone();
    let open = app.activity.sockets.open();
    upgrade.on_upgrade(move |mut socket| async move {
        let _open = open;
        let _slot = (slot, machine_slot);
        match code.as_deref().and_then(|c| rooms.join_for(c, Some(ip))) {
            Some(ends) => {
                ends.run_with_hook(socket, |msg| match msg {
                    ServerMsg::Welcome { .. } => {
                        println!(
                            "{}",
                            format_join_log(&machine_id, "welcomed", replayed, None)
                        );
                    }
                    ServerMsg::Error {
                        code: ErrorCode::RoomNotFound,
                    } => {
                        println!(
                            "{}",
                            format_join_log(&machine_id, "not_found", replayed, None)
                        );
                    }
                    ServerMsg::Error { code: err } => {
                        let outcome = format!("refused({err:?})");
                        println!("{}", format_join_log(&machine_id, &outcome, replayed, None));
                    }
                    _ => {}
                })
                .await;
            }
            None => {
                println!(
                    "{}",
                    format_join_log(&machine_id, "not_found", replayed, None)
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

fn format_party_join_log(
    machine: &str,
    party: Option<&str>,
    outcome: &str,
    via_replay: bool,
    target: Option<&str>,
) -> String {
    // L2: Never log clear invite codes; emit a non-reversible 8-hex BLAKE3 fingerprint.
    let party_id = party.map(party_code_log_id);
    let party = party_id.as_deref().unwrap_or("-");
    match target {
        Some(t) => format!(
            "relay: party_join machine={machine} party={party} outcome={outcome} target={t} (fly-replay)"
        ),
        None => {
            let via = if via_replay { "fly-replay" } else { "direct" };
            format!("relay: party_join machine={machine} party={party} outcome={outcome} via={via}")
        }
    }
}

/// `POST /api/parties`: creates a new party on this Machine.
/// Returns `201 {"party":"<13-char>","secret":"<32-hex>"}` with `Cache-Control: no-store`.
/// Never logs `secret` or the clear invite code.
async fn create_party(
    State(app): State<Arc<App>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    let ip = client_ip(&app, &headers, peer);
    if !app.party_limiter.allow_create(ip) {
        return (StatusCode::TOO_MANY_REQUESTS, "rate limited").into_response();
    }
    if app.parties.draining() {
        if was_replayed(&headers) {
            return (StatusCode::SERVICE_UNAVAILABLE, "no capacity").into_response();
        }
        println!(
            "relay: party machine={} outcome=replayed target=elsewhere (fly-replay)",
            app.machine_id
        );
        return replay("elsewhere=true");
    }
    // R2: Enforce per-address concurrent live-party cap before checking global capacity.
    let Some(mut slot_guard) = app.party_limiter.acquire_party_slot(ip) else {
        return (StatusCode::TOO_MANY_REQUESTS, "too many concurrent parties").into_response();
    };
    if app.parties.count() >= app.max_rooms {
        if was_replayed(&headers) {
            return (StatusCode::SERVICE_UNAVAILABLE, "no capacity").into_response();
        }
        println!(
            "relay: party machine={} outcome=replayed target=elsewhere (fly-replay)",
            app.machine_id
        );
        return replay("elsewhere=true");
    }
    for _ in 0..CODE_DRAWS {
        let secret = PartySecret(app.parties.entropy.bytes16());
        let code = derive_party_code(&secret);
        if app.parties.owns(&code.0)
            || app
                .party_owners
                .find_other(&code.0, &app.machine_id)
                .await
                .is_some()
        {
            continue;
        }
        match app
            .parties
            .create(secret.clone(), false, app.max_rooms, Some(slot_guard))
        {
            Ok((created, _)) => {
                println!(
                    "relay: party machine={} party={} created",
                    app.machine_id,
                    party_code_log_id(&created.0)
                );
                let body = format!(
                    "{{\"party\":\"{}\",\"secret\":\"{}\"}}",
                    created.0,
                    secret.to_hex()
                );
                let mut res = (StatusCode::CREATED, body).into_response();
                res.headers_mut().insert(
                    header::CONTENT_TYPE,
                    HeaderValue::from_static("application/json"),
                );
                res.headers_mut()
                    .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
                return res;
            }
            Err(Some(returned_guard)) => {
                slot_guard = returned_guard;
            }
            Err(None) => break,
        }
    }
    (
        StatusCode::SERVICE_UNAVAILABLE,
        "could not allocate a party",
    )
        .into_response()
}

/// `POST /api/parties/revive`: revives an expired party after verifying `secret` derives `party`
/// in constant time (`blake3` + `subtle`). Probes siblings first and resolves simultaneous
/// revivals with precedence `RetiredAlias > Existing > EstablishedRevival > FreshRevival`, then
/// lower Machine id (R3, hub-spec §4.5). Never logs `secret` or clear code.
async fn revive_party(
    State(app): State<Arc<App>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let ip = client_ip(&app, &headers, peer);
    if app.party_limiter.is_auth_blocked(ip) {
        return (StatusCode::TOO_MANY_REQUESTS, "rate limited").into_response();
    }
    let Some((code, secret)) = parse_revive_json(&body) else {
        app.party_limiter.record_auth_failure(ip);
        return (StatusCode::BAD_REQUEST, "malformed revive request").into_response();
    };
    if !verify_party_secret(&code, &secret) {
        app.party_limiter.record_auth_failure(ip);
        return (StatusCode::FORBIDDEN, "invalid revival proof").into_response();
    }
    // H1: Retired alias cannot be revived by a kicked member holding the old secret.
    if app.parties.is_retired_alias(&code.0) {
        app.party_limiter.record_auth_failure(ip);
        return (StatusCode::FORBIDDEN, "invalid revival proof").into_response();
    }
    if app.parties.owns(&code.0) {
        let mut res = (
            StatusCode::OK,
            format!("{{\"party\":\"{}\",\"revived\":false}}", code.0),
        )
            .into_response();
        res.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        res.headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        return res;
    }
    // M1: Gate on create rate limit AND concurrent party cap BEFORE probing siblings via
    // `find_other`, defeating sibling-probe amplification from self-generated `(code, secret)`
    // pairs. `slot_guard` drops automatically on early return (sibling replay/conflict/draining).
    if !app.party_limiter.allow_create(ip) {
        return (StatusCode::TOO_MANY_REQUESTS, "rate limited").into_response();
    }
    let Some(slot_guard) = app.party_limiter.acquire_party_slot(ip) else {
        return (StatusCode::TOO_MANY_REQUESTS, "too many concurrent parties").into_response();
    };
    let replayed = was_replayed(&headers);
    if let Some(owner) = app.party_owners.find_other(&code.0, &app.machine_id).await {
        // R3/H1: A sibling holding `code` as a retired alias always refuses revival directly.
        if owner.state == OwnerState::RetiredAlias {
            app.party_limiter.record_auth_failure(ip);
            return (StatusCode::FORBIDDEN, "invalid revival proof").into_response();
        }
        if !replayed {
            return replay(&format!("instance={}", owner.id));
        }
        return (StatusCode::CONFLICT, "owned by sibling machine").into_response();
    }
    if app.parties.draining() {
        if replayed {
            return (StatusCode::SERVICE_UNAVAILABLE, "no capacity").into_response();
        }
        return replay("elsewhere=true");
    }
    if app.parties.count() >= app.max_rooms {
        if replayed {
            return (StatusCode::SERVICE_UNAVAILABLE, "no capacity").into_response();
        }
        return replay("elsewhere=true");
    }
    let Ok((_, instance_id)) = app
        .parties
        .create(secret, true, app.max_rooms, Some(slot_guard))
    else {
        if app.parties.is_retired_alias(&code.0) {
            app.party_limiter.record_auth_failure(ip);
            return (StatusCode::FORBIDDEN, "invalid revival proof").into_response();
        }
        if app.parties.owns(&code.0) {
            let mut res = (
                StatusCode::OK,
                format!("{{\"party\":\"{}\",\"revived\":false}}", code.0),
            )
                .into_response();
            res.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            );
            res.headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            return res;
        }
        return (StatusCode::SERVICE_UNAVAILABLE, "could not revive party").into_response();
    };
    // Immediate sibling tie-break (R3): any sibling holding `RetiredAlias`, `Existing`,
    // `EstablishedRevival`, or a `FreshRevival` with a lower Machine id wins!
    let siblings = app.party_owners.find_all(&code.0).await;
    if let Some(winner) = siblings
        .into_iter()
        .find(|other| other.beats(OwnerState::FreshRevival, &app.machine_id))
    {
        app.parties.evict_duplicate(&code.0, instance_id);
        if winner.state == OwnerState::RetiredAlias {
            app.party_limiter.record_auth_failure(ip);
            return (StatusCode::FORBIDDEN, "invalid revival proof").into_response();
        }
        if !replayed {
            return replay(&format!("instance={}", winner.id));
        }
        return (StatusCode::CONFLICT, "owned by higher-priority machine").into_response();
    }
    println!(
        "relay: party machine={} party={} revived",
        app.machine_id,
        party_code_log_id(&code.0)
    );
    let mut res = (
        StatusCode::CREATED,
        format!("{{\"party\":\"{}\",\"revived\":true}}", code.0),
    )
        .into_response();
    res.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

/// `GET /ws/party?party=<code>` (and `/ws?party=<code>`): party WebSocket with sibling
/// `fly-replay` affinity, per-IP rate limiting + concurrent socket/party caps (R2),
/// shared-NAT-safe auth throttling, and direct WS revival via `PartySecret`.
async fn ws_party(
    State(app): State<Arc<App>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    upgrade: WebSocketUpgrade,
    req: Request,
) -> Response {
    let ip = client_ip(&app, req.headers(), peer);
    if !app.party_limiter.allow_connect(ip) {
        return (StatusCode::TOO_MANY_REQUESTS, "rate limited").into_response();
    }
    // R2 + M1: Enforce per-address concurrent socket cap before probing siblings or upgrading;
    // `socket_guard` drops automatically if we return `fly-replay` below.
    let Some(socket_guard) = app.party_limiter.acquire_socket_slot(ip) else {
        return (StatusCode::TOO_MANY_REQUESTS, "too many concurrent sockets").into_response();
    };
    let replayed = was_replayed(req.headers());
    let code = query_param(req.uri().query(), "party").and_then(normalize_party_code);
    if let Some(code) = &code
        && !app.parties.owns(&code.0)
        && !replayed
        && let Some(owner) = app.party_owners.find_other(&code.0, &app.machine_id).await
    {
        println!(
            "{}",
            format_party_join_log(
                &app.machine_id,
                Some(code.0.as_str()),
                "replayed",
                false,
                Some(owner.id.as_str()),
            )
        );
        return replay(&format!("instance={}", owner.id));
    }
    // Cap WS buffers and frame size tightly for party sockets (4 KiB protocol cap; allow 16 KiB
    // wire frame so `PartyCore` can reply with `PartyErrorCode::TooLarge` cleanly on slightly
    // oversized frames).
    let upgrade = upgrade
        .read_buffer_size(4096)
        .write_buffer_size(0)
        .max_message_size((PARTY_MAX_MSG as usize) * 4)
        .max_frame_size((PARTY_MAX_MSG as usize) * 4);
    let app_bg = Arc::clone(&app);
    let open = app.activity.sockets.open();
    upgrade.on_upgrade(move |mut socket| async move {
        let _open = open;
        let _socket_guard = socket_guard;
        let code_str = code.as_ref().map(|c| c.0.as_str());
        let auth_blocked = app_bg.party_limiter.is_auth_blocked(ip);
        let hello_timeout = app_bg.parties.hello_timeout();

        if let Some(ends) = code_str.and_then(|c| app_bg.parties.join_for(c, Some(ip))) {
            // L3: If this IP/64 hit the auth-failure throttle, only allow valid-token reconnects
            // through (so shared NAT members are never locked out), and mask any failure as
            // `RateLimited` so attackers get zero existence oracle.
            let initial_frame = if auth_blocked {
                match read_first_data_frame(&mut socket, hello_timeout).await {
                    Some(Ok(raw)) => match decode_party_client(&raw) {
                        Ok(PartyClientMsg::Hello { token: Some(_), .. }) => Some(raw),
                        _ => {
                            send_party_error_and_close(socket, PartyErrorCode::RateLimited).await;
                            return;
                        }
                    },
                    Some(Err(e)) => {
                        send_party_error_and_close(socket, e).await;
                        return;
                    }
                    None => {
                        chan::close_gracefully(socket).await;
                        return;
                    }
                }
            } else {
                None
            };

            let machine_id = app_bg.machine_id.clone();
            let limiter = Arc::clone(&app_bg.party_limiter);
            ends.run_with_hook(socket, initial_frame, auth_blocked, |msg| match msg {
                PartyServerMsg::Welcome { .. } => {
                    println!(
                        "{}",
                        format_party_join_log(&machine_id, code_str, "welcomed", replayed, None)
                    );
                }
                PartyServerMsg::Error { code: err } => {
                    if matches!(
                        err,
                        PartyErrorCode::PartyNotFound
                            | PartyErrorCode::BadToken
                            | PartyErrorCode::BadRevivalProof
                    ) {
                        limiter.record_auth_failure(ip);
                    }
                    let outcome = format!("refused({err:?})");
                    println!(
                        "{}",
                        format_party_join_log(&machine_id, code_str, &outcome, replayed, None)
                    );
                }
                _ => {}
            })
            .await;
            return;
        }

        // L3: Unknown party + auth-throttled IP -> immediately return `RateLimited` (identical to
        // failed/tokenless probes on live parties: zero enumeration oracle).
        if auth_blocked {
            send_party_error_and_close(socket, PartyErrorCode::RateLimited).await;
            return;
        }

        // Not currently hosted locally: read the first data frame to see if the client is silently
        // reviving an expired party using its `PartySecret` (hub-spec §4.5).
        match read_first_revive_frame(&mut socket, code.as_ref(), hello_timeout).await {
            FirstWsFrame::Revive {
                code: norm_code,
                secret,
                raw,
            } => {
                let (ends, created_instance) = if let Some(ends) =
                    app_bg.parties.join_for(&norm_code.0, Some(ip))
                {
                    (ends, None)
                } else {
                    // M1 + H2 + R2: Gate on per-IP creation rate limit AND concurrent party cap
                    // BEFORE probing siblings via `find_other`, defeating sibling-probe
                    // amplification. `slot_guard` drops automatically if a sibling owns the code.
                    if !app_bg.party_limiter.allow_create(ip) {
                        send_party_error_and_close(socket, PartyErrorCode::RateLimited).await;
                        return;
                    }
                    let Some(slot_guard) = app_bg.party_limiter.acquire_party_slot(ip) else {
                        send_party_error_and_close(socket, PartyErrorCode::RateLimited).await;
                        return;
                    };
                    // Re-check siblings before reviving locally (R3: retired alias refuses directly).
                    if let Some(owner) = app_bg
                        .party_owners
                        .find_other(&norm_code.0, &app_bg.machine_id)
                        .await
                    {
                        if owner.state == OwnerState::RetiredAlias {
                            app_bg.party_limiter.record_auth_failure(ip);
                            send_party_error_and_close(socket, PartyErrorCode::PartyNotFound).await;
                        } else {
                            chan::close_gracefully(socket).await;
                        }
                        return;
                    }
                    let Some((_, ends, inst)) = app_bg.parties.revive_and_join_for(
                        secret,
                        app_bg.max_rooms,
                        slot_guard,
                        Some(ip),
                    ) else {
                        send_party_error_and_close(socket, PartyErrorCode::PartyNotFound).await;
                        return;
                    };
                    (ends, inst)
                };
                if let Some(instance_id) = created_instance {
                    let siblings = app_bg.party_owners.find_all(&norm_code.0).await;
                    if let Some(winner) = siblings
                        .into_iter()
                        .find(|other| other.beats(OwnerState::FreshRevival, &app_bg.machine_id))
                    {
                        app_bg.parties.evict_duplicate(&norm_code.0, instance_id);
                        if winner.state == OwnerState::RetiredAlias {
                            app_bg.party_limiter.record_auth_failure(ip);
                            send_party_error_and_close(socket, PartyErrorCode::PartyNotFound).await;
                        } else {
                            chan::close_gracefully(socket).await;
                        }
                        return;
                    }
                    println!(
                        "relay: party machine={} party={} revived_via_ws",
                        app_bg.machine_id,
                        party_code_log_id(&norm_code.0)
                    );
                }
                let machine_id = app_bg.machine_id.clone();
                let limiter = Arc::clone(&app_bg.party_limiter);
                ends.run_with_hook(socket, Some(raw), false, |msg| match msg {
                    PartyServerMsg::Welcome { .. } => {
                        println!(
                            "{}",
                            format_party_join_log(
                                &machine_id,
                                Some(norm_code.0.as_str()),
                                "welcomed_revive",
                                replayed,
                                None
                            )
                        );
                    }
                    PartyServerMsg::Error { code: err } => {
                        if matches!(
                            err,
                            PartyErrorCode::PartyNotFound
                                | PartyErrorCode::BadToken
                                | PartyErrorCode::BadRevivalProof
                        ) {
                            limiter.record_auth_failure(ip);
                        }
                        let outcome = format!("refused({err:?})");
                        println!(
                            "{}",
                            format_party_join_log(
                                &machine_id,
                                Some(norm_code.0.as_str()),
                                &outcome,
                                replayed,
                                None
                            )
                        );
                    }
                    _ => {}
                })
                .await;
            }
            FirstWsFrame::Error(err_code) => {
                if matches!(
                    err_code,
                    PartyErrorCode::PartyNotFound
                        | PartyErrorCode::BadToken
                        | PartyErrorCode::BadRevivalProof
                ) {
                    app_bg.party_limiter.record_auth_failure(ip);
                }
                println!(
                    "{}",
                    format_party_join_log(
                        &app_bg.machine_id,
                        code_str,
                        &format!("refused({err_code:?})"),
                        replayed,
                        None,
                    )
                );
                send_party_error_and_close(socket, err_code).await;
            }
            FirstWsFrame::Closed => {
                chan::close_gracefully(socket).await;
            }
        }
    })
}

/// Install a room key on the private listener. The request body is never logged.
async fn register_watch(
    State(app): State<Arc<App>>,
    uri: Uri,
    body: Result<Bytes, axum::extract::rejection::BytesRejection>,
) -> Response {
    let Some(code) = query_param(uri.query(), "room").and_then(normalize_code) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Ok(bytes) = body else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if bytes.len() != 32 {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let mut ticket = [0; 16];
    let mut key = [0; 16];
    ticket.copy_from_slice(&bytes[..16]);
    key.copy_from_slice(&bytes[16..]);
    let (status, age) = app
        .rooms
        .register(&code, proto::WatchTicket(ticket), proto::WatchKey(key))
        .await;
    // Older party servers only accept 200, and cannot advertise Live safely.
    if let Some(age) = age {
        return (StatusCode::ACCEPTED, [("x-trial-age-ms", age.to_string())]).into_response();
    }
    StatusCode::from_u16(status)
        .unwrap_or(StatusCode::SERVICE_UNAVAILABLE)
        .into_response()
}
/// Private room and party ownership lookup. Returns the owning machine id or 404.
async fn owns(State(app): State<Arc<App>>, req: Request) -> Response {
    let q = req.uri().query();
    if let Some(code) = query_param(q, "room").and_then(normalize_code) {
        return if app.rooms.owns(&code) {
            app.machine_id.clone().into_response()
        } else {
            StatusCode::NOT_FOUND.into_response()
        };
    }
    if let Some(code) = query_param(q, "party").and_then(normalize_party_code) {
        return if let Some(state) = app.parties.owns_state(&code.0) {
            let mut res = app.machine_id.clone().into_response();
            res.headers_mut().insert(
                PARTY_OWNER_STATE_HEADER,
                HeaderValue::from_static(state.as_header_value()),
            );
            res
        } else {
            StatusCode::NOT_FOUND.into_response()
        };
    }
    StatusCode::NOT_FOUND.into_response()
}

/// `POST /internal/adopt?room=<code>` or `POST /internal/adopt?party=<code>` (private listener
/// ONLY): adopts an exported room or party from a draining sibling (tech §4.5, hub-spec §4.1).
/// Registers before answering `200`. Never logs `body` (contains seat/member tokens & secrets).
async fn adopt(State(app): State<Arc<App>>, uri: Uri, headers: HeaderMap, body: Body) -> Response {
    if query_param(uri.query(), "room").is_none() && query_param(uri.query(), "party").is_some() {
        let bytes = match tokio::time::timeout(
            ADOPT_BODY_READ_TIMEOUT,
            axum::body::to_bytes(body, MAX_PARTY_ADOPT_BODY),
        )
        .await
        {
            Ok(Ok(b)) => b,
            Ok(Err(_)) => {
                return (StatusCode::PAYLOAD_TOO_LARGE, "party handoff too large").into_response();
            }
            Err(_) => {
                return (StatusCode::REQUEST_TIMEOUT, "handoff body timed out").into_response();
            }
        };
        return adopt_party(app, uri, bytes);
    }
    let Some(code) = query_param(uri.query(), "room").and_then(normalize_code) else {
        return (StatusCode::BAD_REQUEST, "bad room code").into_response();
    };
    let declared_len: usize = match headers.get(header::CONTENT_LENGTH) {
        Some(v) => match v.to_str().ok().and_then(|s| s.trim().parse::<usize>().ok()) {
            Some(n) if n <= MAX_ADOPT_BODY => n,
            Some(_) => {
                return (StatusCode::PAYLOAD_TOO_LARGE, "handoff too large").into_response();
            }
            None => return (StatusCode::BAD_REQUEST, "bad content-length").into_response(),
        },
        None => MAX_ADOPT_BODY,
    };
    if app.rooms.draining() {
        println!(
            "relay: handoff machine={} outcome=refused(draining)",
            app.machine_id
        );
        return (StatusCode::SERVICE_UNAVAILABLE, "draining").into_response();
    }
    if app.rooms.count() >= app.max_rooms {
        println!(
            "relay: handoff machine={} outcome=refused(capacity)",
            app.machine_id
        );
        return (StatusCode::SERVICE_UNAVAILABLE, "at capacity").into_response();
    }
    let weight = declared_len.clamp(rooms::MIN_HANDOFF_BYTES, rooms::HANDOFF_BUDGET_BYTES) as u32;
    let Ok(Ok(_permit)) = tokio::time::timeout(
        ADOPT_BUDGET_WAIT_TIMEOUT,
        app.handoff_in.acquire_many(weight),
    )
    .await
    else {
        return (StatusCode::SERVICE_UNAVAILABLE, "handoff busy").into_response();
    };
    if app.rooms.draining() {
        println!(
            "relay: handoff machine={} outcome=refused(draining)",
            app.machine_id
        );
        return (StatusCode::SERVICE_UNAVAILABLE, "draining").into_response();
    }
    if app.rooms.count() >= app.max_rooms {
        println!(
            "relay: handoff machine={} outcome=refused(capacity)",
            app.machine_id
        );
        return (StatusCode::SERVICE_UNAVAILABLE, "at capacity").into_response();
    }
    let body = match tokio::time::timeout(
        ADOPT_BODY_READ_TIMEOUT,
        axum::body::to_bytes(body, declared_len.min(MAX_ADOPT_BODY)),
    )
    .await
    {
        Ok(Ok(bytes)) => bytes,
        Ok(Err(_)) => {
            return (StatusCode::PAYLOAD_TOO_LARGE, "handoff too large").into_response();
        }
        Err(_) => {
            return (StatusCode::REQUEST_TIMEOUT, "handoff body timed out").into_response();
        }
    };
    let cfg = app.rooms.room_config(code.clone());
    let now = app.rooms.clock.now();
    let room = match RoomCore::import(cfg, &body, now) {
        Ok(r) => r,
        Err(ImportError::VersionMismatch) => {
            println!(
                "relay: handoff machine={} outcome=refused(version)",
                app.machine_id
            );
            return (StatusCode::UNPROCESSABLE_ENTITY, "version mismatch").into_response();
        }
        Err(ImportError::Malformed) => {
            println!(
                "relay: handoff machine={} outcome=refused(malformed)",
                app.machine_id
            );
            return (StatusCode::BAD_REQUEST, "malformed").into_response();
        }
    };
    drop(body);
    match app.rooms.adopt(&code, room, app.max_rooms) {
        Ok(()) => {
            println!("relay: handoff machine={} outcome=adopted", app.machine_id);
            (StatusCode::OK, app.machine_id.clone()).into_response()
        }
        Err(AdoptRefuse::Draining) => {
            println!(
                "relay: handoff machine={} outcome=refused(draining)",
                app.machine_id
            );
            (StatusCode::SERVICE_UNAVAILABLE, "draining").into_response()
        }
        Err(AdoptRefuse::AtCapacity) => {
            println!(
                "relay: handoff machine={} outcome=refused(capacity)",
                app.machine_id
            );
            (StatusCode::SERVICE_UNAVAILABLE, "at capacity").into_response()
        }
        Err(AdoptRefuse::AlreadyOwned) => {
            println!(
                "relay: handoff machine={} outcome=refused(already_owned)",
                app.machine_id
            );
            (StatusCode::CONFLICT, "already owned").into_response()
        }
        Err(AdoptRefuse::Stopped) => (StatusCode::SERVICE_UNAVAILABLE, "stopped").into_response(),
    }
}

/// Adopts an exported party from a draining sibling (`POST /internal/adopt?party=<code>`,
/// private 6PN listener ONLY). Never logs `body` or clear party codes.
fn adopt_party(app: Arc<App>, uri: Uri, body: Bytes) -> Response {
    let Some(code) = query_param(uri.query(), "party").and_then(normalize_party_code) else {
        return (StatusCode::BAD_REQUEST, "bad party code").into_response();
    };
    let log_id = party_code_log_id(&code.0);
    if body.len() > MAX_PARTY_ADOPT_BODY {
        return (StatusCode::PAYLOAD_TOO_LARGE, "party handoff too large").into_response();
    }
    if app.parties.draining() {
        println!(
            "relay: party_handoff machine={} party={log_id} outcome=refused(draining)",
            app.machine_id
        );
        return (StatusCode::SERVICE_UNAVAILABLE, "draining").into_response();
    }
    if app.parties.count() >= app.max_rooms {
        println!(
            "relay: party_handoff machine={} party={log_id} outcome=refused(capacity)",
            app.machine_id
        );
        return (StatusCode::SERVICE_UNAVAILABLE, "at capacity").into_response();
    }
    let cfg = PartyConfig::new(code.clone(), PartySecret([0; 16]));
    let now = app.parties.clock.now();
    let party = match PartyCore::import(cfg, &body, now) {
        Ok(p) => p,
        Err(ImportError::VersionMismatch) => {
            println!(
                "relay: party_handoff machine={} party={log_id} outcome=refused(version)",
                app.machine_id
            );
            return (StatusCode::UNPROCESSABLE_ENTITY, "version mismatch").into_response();
        }
        Err(ImportError::Malformed) => {
            println!(
                "relay: party_handoff machine={} party={log_id} outcome=refused(malformed)",
                app.machine_id
            );
            return (StatusCode::BAD_REQUEST, "malformed").into_response();
        }
    };
    match app.parties.adopt(&code.0, party, app.max_rooms) {
        Ok(()) => {
            println!(
                "relay: party_handoff machine={} party={log_id} outcome=adopted",
                app.machine_id
            );
            (StatusCode::OK, app.machine_id.clone()).into_response()
        }
        Err(AdoptRefuse::Draining) => {
            println!(
                "relay: party_handoff machine={} party={log_id} outcome=refused(draining)",
                app.machine_id
            );
            (StatusCode::SERVICE_UNAVAILABLE, "draining").into_response()
        }
        Err(AdoptRefuse::AtCapacity) => {
            println!(
                "relay: party_handoff machine={} party={log_id} outcome=refused(capacity)",
                app.machine_id
            );
            (StatusCode::SERVICE_UNAVAILABLE, "at capacity").into_response()
        }
        Err(AdoptRefuse::AlreadyOwned) => {
            println!(
                "relay: party_handoff machine={} party={log_id} outcome=refused(already_owned)",
                app.machine_id
            );
            (StatusCode::CONFLICT, "already owned").into_response()
        }
        Err(AdoptRefuse::Stopped) => (StatusCode::SERVICE_UNAVAILABLE, "stopped").into_response(),
    }
}

async fn statics_handler(State(app): State<Arc<App>>, req: Request) -> Response {
    let answer = app.activity.answers.open();
    statics::serve(
        &app.static_dir,
        req.method(),
        req.uri(),
        req.headers(),
        Some(answer),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn join_log_lines_omit_room_addresses() {
        assert_eq!(
            format_join_log("m-a", "welcomed", false, None),
            "relay: join machine=m-a outcome=welcomed via=direct"
        );
        assert_eq!(
            format_join_log("m-a", "welcomed", true, None),
            "relay: join machine=m-a outcome=welcomed via=fly-replay"
        );
        assert_eq!(
            format_join_log("m-b", "replayed", false, Some("m-a")),
            "relay: join machine=m-b outcome=replayed target=m-a (fly-replay)"
        );
        assert_eq!(
            format_join_log("m-b", "not_found", false, None),
            "relay: join machine=m-b outcome=not_found via=direct"
        );
    }

    #[test]
    fn party_join_log_lines_hash_party_code_and_never_log_clear_code() {
        let clear = "ABC23456789AB";
        let hash = party_code_log_id(clear);
        let direct = format_party_join_log("m-a", Some(clear), "welcomed", false, None);
        assert_eq!(
            direct,
            format!("relay: party_join machine=m-a party={hash} outcome=welcomed via=direct")
        );
        assert!(!direct.contains(clear));
        let replayed = format_party_join_log("m-b", Some(clear), "replayed", false, Some("m-a"));
        assert_eq!(
            replayed,
            format!(
                "relay: party_join machine=m-b party={hash} outcome=replayed target=m-a (fly-replay)"
            )
        );
        assert!(!replayed.contains(clear));
    }
}
