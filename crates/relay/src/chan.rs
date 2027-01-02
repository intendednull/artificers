//! Room and socket tasks share bounded, ordered mailboxes.
use crate::shares::Shares;
use axum::extract::ws::{Message, WebSocket};
use net::{CloseReason, SendError, Transport, TransportEvent};
use std::collections::VecDeque;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore, mpsc};

const QUEUE: usize = 256;
const SOCKET_BYTES: usize = 512 * 1024;
const IN_BYTES: usize = 256 * 1024;
const CONTROL_RESERVE: usize = 2 << 20;
const PARTY_QUEUE: usize = 128;
const PARTY_SOCKET_BYTES: usize = 64 * 1024;
const PARTY_IN_BYTES: usize = 32 * 1024;
const PARTY_OUT_CONTROL: usize = 8 * 1024;
const PARTY_IN_CONTROL: usize = 4 * 1024;
static OUT_POOL: LazyLock<Arc<Semaphore>> = LazyLock::new(|| Arc::new(Semaphore::new(32 << 20)));
static IN_POOL: LazyLock<Arc<Semaphore>> = LazyLock::new(|| Arc::new(Semaphore::new(8 << 20)));
pub const FIRST_MESSAGE_TIMEOUT: Duration = Duration::from_secs(10);
pub(crate) const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
const FINISH: Duration = Duration::from_secs(5);

#[derive(Clone, Copy)]
pub(crate) struct Limits {
    queue: usize,
    out_bytes: usize,
    in_bytes: usize,
    out_control: usize,
    in_control: usize,
    hello_timeout: Duration,
    max_pre_hello_controls: Option<u32>,
    is_terminal: fn(&[u8]) -> bool,
}

fn is_room_terminal(bytes: &[u8]) -> bool {
    bytes.len() <= 16
        && matches!(
            proto::decode_server(bytes),
            Ok(proto::ServerMsg::Error { .. }
                | proto::ServerMsg::MatchEnded { .. }
                | proto::ServerMsg::Desync { .. }
                | proto::ServerMsg::Draining)
        )
}

fn is_party_terminal(bytes: &[u8]) -> bool {
    bytes.len() <= 16
        && matches!(
            proto::decode_party_server(bytes),
            Ok(proto::PartyServerMsg::Error { .. }
                | proto::PartyServerMsg::Kicked
                | proto::PartyServerMsg::Draining)
        )
}

const ROOM_LIMITS: Limits = Limits {
    queue: QUEUE,
    out_bytes: SOCKET_BYTES,
    in_bytes: IN_BYTES,
    out_control: 16 << 10,
    in_control: 4096,
    hello_timeout: FIRST_MESSAGE_TIMEOUT,
    max_pre_hello_controls: None,
    is_terminal: is_room_terminal,
};

pub(crate) fn party_limits(hello_timeout: Duration) -> Limits {
    Limits {
        queue: PARTY_QUEUE,
        out_bytes: PARTY_SOCKET_BYTES,
        in_bytes: PARTY_IN_BYTES,
        out_control: PARTY_OUT_CONTROL,
        in_control: PARTY_IN_CONTROL,
        hello_timeout,
        max_pre_hello_controls: Some(crate::parties::MAX_PRE_HELLO_CONTROL_FRAMES),
        is_terminal: is_party_terminal,
    }
}

struct Frame<T> {
    value: T,
    _local: OwnedSemaphorePermit,
    _control: Option<OwnedSemaphorePermit>,
    _pool: OwnedSemaphorePermit,
    _address: Vec<OwnedSemaphorePermit>,
}

#[derive(Default)]
struct Queue {
    frames: VecDeque<Frame<Vec<u8>>>,
    closed: bool,
}
struct Output {
    limits: Limits,
    control: Arc<Semaphore>,
    shares: Shares,
    state: Mutex<Queue>,
    ready: Notify,
    finish: Notify,
    bytes: Arc<Semaphore>,
}
impl Output {
    fn lock(&self) -> std::sync::MutexGuard<'_, Queue> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn close(&self) {
        let mut q = self.lock();
        if q.closed {
            return;
        }
        q.closed = true;
        // Keep only the terminal notice, including on a busy connection.
        let last = q
            .frames
            .pop_back()
            .filter(|f| (self.limits.is_terminal)(&f.value));
        q.frames.clear();
        q.frames.extend(last);
        self.ready.notify_one();
        self.finish.notify_one();
    }
    async fn recv(&self) -> Option<Frame<Vec<u8>>> {
        loop {
            {
                let mut q = self.lock();
                if let Some(frame) = q.frames.pop_front() {
                    return Some(frame);
                }
                if q.closed {
                    return None;
                }
            }
            self.ready.notified().await;
        }
    }
}
struct WakeOnDrop(Arc<Notify>);
impl Drop for WakeOnDrop {
    fn drop(&mut self) {
        self.0.notify_one();
    }
}

pub struct ChanTransport {
    inbound: mpsc::Receiver<Frame<TransportEvent>>,
    out: Arc<Output>,
    done: bool,
    closing: bool,
}
pub struct SocketEnds {
    inbound: mpsc::Sender<Frame<TransportEvent>>,
    in_bytes: Arc<Semaphore>,
    in_control: Arc<Semaphore>,
    out: Arc<Output>,
    // Declared after `inbound` so the channel closes before the host is woken.
    wake: WakeOnDrop,
    /// There is space again for what waits. The host's own writing must not count as news for it.
    written: Arc<Notify>,
}
pub fn channel(wake: Arc<Notify>) -> (ChanTransport, SocketEnds) {
    channel_for(wake, Arc::default(), Shares::default())
}
pub(crate) fn channel_for(
    wake: Arc<Notify>,
    written: Arc<Notify>,
    shares: Shares,
) -> (ChanTransport, SocketEnds) {
    channel_with_limits(wake, written, shares, ROOM_LIMITS)
}
pub(crate) fn channel_with_limits(
    wake: Arc<Notify>,
    written: Arc<Notify>,
    shares: Shares,
    limits: Limits,
) -> (ChanTransport, SocketEnds) {
    let (tx, rx) = mpsc::channel(limits.queue);
    let out = Arc::new(Output {
        limits,
        control: Arc::new(Semaphore::new(limits.out_control)),
        shares,
        state: Mutex::default(),
        ready: Notify::new(),
        finish: Notify::new(),
        bytes: Arc::new(Semaphore::new(limits.out_bytes)),
    });
    (
        ChanTransport {
            inbound: rx,
            out: out.clone(),
            done: false,
            closing: false,
        },
        SocketEnds {
            inbound: tx,
            in_bytes: Arc::new(Semaphore::new(limits.in_bytes)),
            in_control: Arc::new(Semaphore::new(limits.in_control)),
            out,
            wake: WakeOnDrop(wake),
            written,
        },
    )
}
impl Drop for ChanTransport {
    fn drop(&mut self) {
        self.out.close();
    }
}
impl Transport for ChanTransport {
    fn send(&mut self, bytes: &[u8]) -> Result<(), SendError> {
        let mut q = self.out.lock();
        if self.done || q.closed || q.frames.len() >= self.out.limits.queue {
            return Err(SendError);
        }
        let len = u32::try_from(bytes.len()).map_err(|_| SendError)?;
        let local = self
            .out
            .bytes
            .clone()
            .try_acquire_many_owned(len)
            .map_err(|_| SendError)?;
        // Small frames can use the socket's reserved allowance. They
        // still count against the socket until the write completes.
        let control = self.out.control.clone().try_acquire_many_owned(len).ok();
        let len = if control.is_some() { 0 } else { len };
        let pool = OUT_POOL
            .clone()
            .try_acquire_many_owned(len)
            .map_err(|_| SendError)?;
        q.frames.push_back(Frame {
            _control: control,
            _address: self.out.shares.outgoing(len).ok_or(SendError)?,
            value: bytes.to_vec(),
            _local: local,
            _pool: pool,
        });
        self.out.ready.notify_one();
        Ok(())
    }
    fn poll(&mut self) -> Option<TransportEvent> {
        if self.done {
            return None;
        }
        let ev = if self.closing {
            TransportEvent::Closed(CloseReason::Local)
        } else {
            match self.inbound.try_recv() {
                Ok(f) => f.value,
                Err(mpsc::error::TryRecvError::Empty) => return None,
                Err(mpsc::error::TryRecvError::Disconnected) => {
                    TransportEvent::Closed(CloseReason::Remote)
                }
            }
        };
        self.done = matches!(ev, TransportEvent::Closed(_));
        Some(ev)
    }
    fn close(&mut self) {
        self.closing = true;
        self.inbound.close();
        self.out.close();
    }
    fn send_spare_capacity(&self) -> usize {
        self.out.limits.queue - self.out.lock().frames.len()
    }
    fn origin(&self) -> Option<usize> {
        self.out.shares.origin()
    }
    fn send_spare_bytes(&self) -> usize {
        self.out.bytes.available_permits()
    }
    fn shared_spare_bytes(&self) -> usize {
        OUT_POOL
            .available_permits()
            .saturating_sub(CONTROL_RESERVE)
            .min(self.out.shares.spare())
    }
}
impl SocketEnds {
    /// Plays the socket in a test: writes everything that waits, says so and returns it.
    #[cfg(test)]
    pub(crate) fn write_all(&self) -> Vec<Vec<u8>> {
        let frames = std::mem::take(&mut self.out.lock().frames);
        let written: Vec<_> = frames.into_iter().map(|f| f.value).collect();
        if !written.is_empty() {
            self.written.notify_one();
        }
        written
    }
    pub(crate) async fn deliver(&self, ev: TransportEvent) -> bool {
        let len = match &ev {
            TransportEvent::Message(bytes) => bytes.len(),
            _ => 0,
        };
        if len > self.out.limits.in_bytes {
            return false;
        }
        let Ok(local) = self.in_bytes.clone().acquire_many_owned(len as u32).await else {
            return false;
        };
        let control = self
            .in_control
            .clone()
            .try_acquire_many_owned(len as u32)
            .ok();
        let len = if control.is_some() { 0 } else { len as u32 };
        let Ok(pool) = IN_POOL.clone().try_acquire_many_owned(len) else {
            return false;
        };
        let Some(address) = self.out.shares.incoming(len) else {
            return false;
        };
        let ok = self
            .inbound
            .send(Frame {
                _control: control,
                _address: address,
                value: ev,
                _local: local,
                _pool: pool,
            })
            .await
            .is_ok();
        self.wake.0.notify_one();
        ok
    }
    pub async fn run(self, ws: WebSocket) {
        self.run_with_hook(ws, |_| {}).await;
    }
    pub async fn run_with_hook(
        self,
        ws: WebSocket,
        mut on_first_outcome: impl FnMut(&proto::ServerMsg),
    ) {
        let mut logged = false;
        self.run_with_frame_hook(ws, None, move |value| {
            if !logged
                && let Ok(msg) = proto::decode_server(value)
                && matches!(
                    msg,
                    proto::ServerMsg::Welcome { .. } | proto::ServerMsg::Error { .. }
                )
            {
                logged = true;
                on_first_outcome(&msg);
            }
        })
        .await;
    }
    pub(crate) async fn run_with_frame_hook(
        self,
        ws: WebSocket,
        initial_frame: Option<Vec<u8>>,
        on_outbound: impl FnMut(&mut Vec<u8>),
    ) {
        let out = self.out.clone();
        let driver = self.drive(ws, initial_frame, on_outbound);
        tokio::pin!(driver);
        tokio::select! {
            ()=&mut driver=>{},
            ()=out.finish.notified()=>{let _=tokio::time::timeout(FINISH,driver).await;}
        }
    }
    async fn drive(
        mut self,
        mut ws: WebSocket,
        initial_frame: Option<Vec<u8>>,
        mut on_outbound: impl FnMut(&mut Vec<u8>),
    ) {
        if !self.deliver(TransportEvent::Open).await {
            return;
        }
        let mut heard = false;
        if let Some(frame) = initial_frame {
            heard = true;
            if !self.deliver(TransportEvent::Message(frame)).await {
                return;
            }
        }
        let mut pre_hello_controls: u32 = 0;
        let hello_deadline = tokio::time::Instant::now() + self.out.limits.hello_timeout;
        loop {
            tokio::select! {
                ()=tokio::time::sleep_until(hello_deadline),if !heard=>return close_gracefully(ws).await,
                m=ws.recv(), if !self.inbound.is_closed()=>{
                    if matches!(m,Some(Ok(Message::Binary(_)|Message::Text(_)))){
                        heard=true;
                    } else if !heard
                        && let Some(limit) = self.out.limits.max_pre_hello_controls
                        && matches!(m, Some(Ok(Message::Ping(_) | Message::Pong(_))))
                    {
                        pre_hello_controls = pre_hello_controls.saturating_add(1);
                        if pre_hello_controls > limit {
                            close_gracefully(ws).await;
                            return;
                        }
                    }
                    if !self.on_recv(m).await{return;}
                }
                frame=self.out.recv()=>match frame{
                    Some(Frame{mut value,_local,_pool,_address,_control})=>{
                        on_outbound(&mut value);
                        let large=value.len()>=4096;
                        let result=tokio::time::timeout(WRITE_TIMEOUT,ws.send(Message::Binary(value.into()))).await;
                        drop((_local,_pool,_address,_control));
                        if !matches!(result,Ok(Ok(()))){return;}
                        if large || self.out.lock().frames.len()==self.out.limits.queue/8{self.written.notify_one();}
                    }
                    None=>return close_gracefully(ws).await,
                }
            }
        }
    }
    /// `false` when the socket is done.
    async fn on_recv(&mut self, m: Option<Result<Message, axum::Error>>) -> bool {
        match m {
            Some(Ok(Message::Binary(b))) => self.deliver(TransportEvent::Message(b.to_vec())).await,
            // Text is not part of the protocol: hand it to the room, which refuses it as
            // malformed and closes the connection.
            Some(Ok(Message::Text(t))) => {
                self.deliver(TransportEvent::Message(t.as_str().as_bytes().to_vec()))
                    .await
            }
            Some(Ok(Message::Ping(_) | Message::Pong(_))) => true,
            Some(Ok(Message::Close(_))) | None => {
                self.deliver(TransportEvent::Closed(CloseReason::Remote))
                    .await;
                false
            }
            Some(Err(e)) => {
                self.deliver(TransportEvent::Closed(CloseReason::Error(e.to_string())))
                    .await;
                false
            }
        }
    }
}

/// How long to wait for the peer's close reply.
const CLOSE_LINGER: Duration = Duration::from_secs(2);

/// Sends a close frame and reads until the peer answers (bounded). Dropping a socket with
/// unread input makes the kernel reset the connection, which can discard the last messages
/// (an `Error` explaining the close) before the client reads them.
pub async fn close_gracefully(mut ws: WebSocket) {
    if !matches!(
        tokio::time::timeout(CLOSE_LINGER, ws.send(Message::Close(None))).await,
        Ok(Ok(()))
    ) {
        return;
    }
    let _ = tokio::time::timeout(CLOSE_LINGER, async {
        while let Some(Ok(_)) = ws.recv().await {}
    })
    .await;
}

/// Tests using the entire process allowance need their own relay process.
/// Nextest already provides one. Keep the same coverage under cargo test.
#[cfg(test)]
fn run_in_own_process(name: &str) -> bool {
    const CHILD: &str = "ARTIFICERS_QUEUE_TEST";
    if std::env::var_os("NEXTEST").is_some() || std::env::var(CHILD).as_deref() == Ok(name) {
        return false;
    }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--color", "never"])
        .env(CHILD, name)
        .output()
        .unwrap();
    let report = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && report.contains("1 passed"),
        "{name}: {report}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trial_result_survives_closing_behind_a_partial_download() {
        let (mut t, socket) = channel(Arc::new(Notify::new()));
        t.send(&[0; 4096]).unwrap();
        let result = proto::encode(&proto::ServerMsg::MatchEnded {
            outcome: proto::Outcome::Draw,
        });
        t.send(&result).unwrap();
        t.close();
        let q = socket.out.lock();
        assert!(q.closed);
        assert_eq!(q.frames.len(), 1);
        assert_eq!(q.frames[0].value, result);
    }

    #[test]
    fn room_capacity_accounts_for_pending_frames() {
        let (mut t, _s) = channel(Arc::new(Notify::new()));
        let bytes = vec![1; 64 * 1024];
        for _ in 0..8 {
            assert!(t.send(&bytes).is_ok());
        }
        assert!(t.send(&[1]).is_err());
    }
    #[test]
    fn party_capacity_accounts_for_pending_bytes() {
        let (mut t, _s) = channel_with_limits(
            Arc::default(),
            Arc::default(),
            Shares::default(),
            party_limits(FIRST_MESSAGE_TIMEOUT),
        );
        let bytes = vec![1; 4 * 1024];
        for _ in 0..16 {
            assert!(t.send(&bytes).is_ok());
        }
        assert!(t.send(&[1]).is_err());
    }
    #[test]
    fn room_capacity_many_independent_queues() {
        if run_in_own_process("chan::tests::room_capacity_many_independent_queues") {
            return;
        }
        let mut sockets: Vec<_> = (0..96).map(|_| channel(Arc::new(Notify::new()))).collect();
        let bytes = vec![1; 64 * 1024];
        for (t, _) in &mut sockets {
            for _ in 0..12 {
                if t.send(&bytes).is_err() {
                    break;
                }
            }
        }
        #[cfg(target_os = "linux")]
        {
            let status = std::fs::read_to_string("/proc/self/status").unwrap();
            let rss: usize = status
                .lines()
                .find(|l| l.starts_with("VmRSS:"))
                .unwrap()
                .split_whitespace()
                .nth(1)
                .unwrap()
                .parse()
                .unwrap();
            eprintln!("resident KiB {rss}");
            assert!(rss < 64 * 1024);
        }
        // A different room continues to answer while these queues are held.
        let mut room = net::RoomHost::new(
            proto::RoomConfig::new(proto::RoomCode("ABC123".into()), proto::RoomKind::Relay),
            Box::new(|| [1; 16]),
        );
        let (mut player, link) = net::Loopback::pair();
        room.accept(link).unwrap();
        player
            .send(&proto::encode(&proto::ClientMsg::Hello {
                proto: proto::PROTO_VERSION,
                sim_id: 1,
                room: proto::RoomCode("ABC123".into()),
                role: proto::Role::Player,
                name: "Ada".into(),
                token: None,
                resume_seq: None,
            }))
            .unwrap();
        for now in 1..=10 {
            player
                .send(&proto::encode(&proto::ClientMsg::Ping))
                .unwrap();
            room.pump(now);
            assert!(std::iter::from_fn(||player.poll()).any(|ev|matches!(ev,TransportEvent::Message(b) if proto::decode_server(&b)==Ok(proto::ServerMsg::Pong))));
        }
        for (t, _) in &mut sockets {
            t.close();
            assert_eq!(t.out.bytes.available_permits(), SOCKET_BYTES);
        }
        let (mut other, _peer) = channel(Arc::new(Notify::new()));
        assert!(other.send(&bytes).is_ok());
    }
}

#[cfg(test)]
mod socket_tests {
    use super::*;
    use crate::parties::{PartyLimiter, PartyRateLimits};
    use axum::{Router, extract::ws::WebSocketUpgrade, routing::get};
    use std::time::Instant;
    #[test]
    fn room_capacity_writer_finishes_with_a_paused_or_occasional_reader() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        for occasional in [false, true] {
            let (mut t, ends) = channel(Arc::new(Notify::new()));
            let limiter = Arc::new(PartyLimiter::new(PartyRateLimits::default()));
            let ip = "192.0.2.1".parse().unwrap();
            let pair = Arc::new(Mutex::new(Some((
                ends,
                limiter.acquire_socket_slot(ip).unwrap(),
            ))));
            let app = Router::new().route(
                "/",
                get(move |upgrade: WebSocketUpgrade| {
                    let (ends, guard) = pair.lock().unwrap().take().unwrap();
                    async move {
                        upgrade.on_upgrade(move |ws| async move {
                            ends.run(ws).await;
                            drop(guard);
                        })
                    }
                }),
            );
            let listener = runtime
                .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
                .unwrap();
            let addr = listener.local_addr().unwrap();
            let server = runtime.spawn(async move {
                let _ = axum::serve(listener, app).await;
            });
            let mut peer = net::WsNative::connect(&format!("ws://{addr}/"));
            let end = Instant::now() + Duration::from_secs(5);
            while !matches!(peer.poll(), Some(TransportEvent::Open)) {
                assert!(Instant::now() < end);
                std::thread::sleep(Duration::from_millis(1));
            }
            let frame = vec![1; 60 * 1024];
            let mut last = Instant::now();
            for _ in 0..2000 {
                if t.send(&frame).is_ok() {
                    last = Instant::now();
                } else if last.elapsed() > Duration::from_millis(200) {
                    break;
                } else {
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
            assert!(t.send_spare_bytes() < frame.len());
            t.close();
            assert!(t.out.lock().frames.is_empty());
            let closed = Instant::now();
            if occasional {
                std::thread::sleep(Duration::from_secs(4));
                let _ = peer.poll();
            }
            while limiter.active_sockets_for(ip) > 0 {
                assert!(closed.elapsed() < FINISH + Duration::from_secs(2));
                std::thread::sleep(Duration::from_millis(10));
            }
            assert_eq!(t.out.bytes.available_permits(), SOCKET_BYTES);
            server.abort();
        }
    }

    #[test]
    fn a_written_frame_is_no_news_for_the_room() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let (wake, written) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
        let (mut t, ends) = channel_for(Arc::clone(&wake), Arc::clone(&written), Shares::default());
        let ends = Arc::new(Mutex::new(Some(ends)));
        let app = Router::new().route(
            "/",
            get(move |upgrade: WebSocketUpgrade| {
                let ends = ends.lock().unwrap().take().unwrap();
                async move { upgrade.on_upgrade(move |ws| ends.run(ws)) }
            }),
        );
        let listener = runtime
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let addr = listener.local_addr().unwrap();
        let server = runtime.spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        let mut peer = net::WsNative::connect(&format!("ws://{addr}/"));
        let hears = |n: &Notify, ms| {
            let soon = Duration::from_millis(ms);
            let heard = runtime.block_on(async { tokio::time::timeout(soon, n.notified()).await });
            heard.is_ok()
        };
        assert!(hears(&wake, 5_000), "the connection opens");
        // A small one, then large ones.
        for len in [100, 4096, 60 * 1024] {
            t.send(&vec![1; len]).unwrap();
            let end = Instant::now() + Duration::from_secs(5);
            while !matches!(peer.poll(), Some(TransportEvent::Message(b)) if b.len() == len) {
                assert!(Instant::now() < end, "{len} bytes");
                std::thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(hears(&written, 200), len >= 4096, "{len} bytes");
        }
        assert!(!hears(&wake, 50), "only what the other end says counts");
        peer.send(&[1]).unwrap();
        assert!(hears(&wake, 5_000));
        server.abort();
    }

    #[test]
    fn room_capacity_inbound_backpressure_ends_when_polled() {
        tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap()
            .block_on(async {
                let (mut room, s) = channel(Arc::new(Notify::new()));
                for _ in 0..4 {
                    assert!(
                        s.deliver(TransportEvent::Message(vec![1; IN_BYTES / 4]))
                            .await
                    );
                }
                assert_eq!(s.in_bytes.available_permits(), 0);
                assert!(
                    tokio::time::timeout(
                        Duration::from_millis(20),
                        s.deliver(TransportEvent::Message(vec![1]))
                    )
                    .await
                    .is_err()
                );
                room.poll();
                assert!(s.deliver(TransportEvent::Message(vec![1])).await);
                drop(room);
                assert_eq!(s.in_bytes.available_permits(), IN_BYTES);
            });
    }
}

#[cfg(test)]
mod share_tests {
    use super::*;
    use crate::shares::Accounts;
    use net::RoomHost;
    use proto::{
        BlobHash, ClientMsg, ConnId, LobbyOp, Role, RoomCode, RoomConfig, RoomCore, RoomKind,
        ServerMsg, decode_server, encode,
    };
    use std::net::IpAddr;

    fn address(i: u8) -> IpAddr {
        IpAddr::from([192, 0, 2, i])
    }
    fn hello() -> ClientMsg {
        ClientMsg::Hello {
            proto: proto::PROTO_VERSION,
            sim_id: 1,
            room: RoomCode("ABC123".into()),
            name: "Ada".into(),
            role: Role::Player,
            token: None,
            resume_seq: None,
        }
    }
    fn match_room(files: bool) -> RoomHost<ChanTransport> {
        let cfg = RoomConfig::new(RoomCode("ABC123".into()), RoomKind::Relay);
        let mut r = RoomCore::new(cfg.clone());
        for i in 1..=2 {
            r.handle(0, ConnId(i), hello(), [i as u8; 16]);
        }
        let bytes = vec![1; 8192];
        let hash = BlobHash::of(&bytes);
        if files {
            r.handle(
                0,
                ConnId(1),
                ClientMsg::Blob {
                    hash,
                    offset: 0,
                    bytes,
                },
                [0; 16],
            );
        }
        r.handle(
            0,
            ConnId(1),
            ClientMsg::Lobby(LobbyOp::SetLevel(hash)),
            [0; 16],
        );
        for i in 1..=2 {
            for op in [LobbyOp::BlobOk(hash), LobbyOp::SetReady(true)] {
                r.handle(0, ConnId(i), ClientMsg::Lobby(op), [0; 16]);
            }
        }
        r.handle(0, ConnId(1), ClientMsg::Lobby(LobbyOp::Start), [0; 16]);
        assert!(r.lobby().started);
        RoomHost::from_room(
            RoomCore::import(cfg, &r.export(0), 0).unwrap(),
            Box::new(|| [9; 16]),
        )
    }
    fn connect(h: &mut RoomHost<ChanTransport>, accounts: &Accounts, ip: IpAddr) -> SocketEnds {
        let (t, s) = channel_for(Arc::default(), Arc::default(), accounts.shares(Some(ip)));
        h.accept(t).unwrap();
        s
    }
    fn send(s: &SocketEnds, msg: ClientMsg) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        assert!(rt.block_on(s.deliver(TransportEvent::Message(encode(&msg)))));
    }
    fn has(s: &SocketEnds, test: impl Fn(ServerMsg) -> bool) -> bool {
        s.out
            .lock()
            .frames
            .iter()
            .any(|f| test(decode_server(&f.value).unwrap()))
    }
    fn join(s: &SocketEnds, identity: u8) {
        let mut msg = hello();
        if let ClientMsg::Hello { token, .. } = &mut msg {
            *token = Some(proto::SeatToken([identity; 16]));
        }
        send(s, msg);
    }
    #[test]
    fn room_share_small_frames_still_flow() {
        if run_in_own_process("chan::share_tests::room_share_small_frames_still_flow") {
            return;
        }
        let (mut t, _s) = channel(Arc::default());
        let _full = OUT_POOL
            .clone()
            .try_acquire_many_owned(OUT_POOL.available_permits() as u32)
            .unwrap();
        assert!(t.send(&encode(&ServerMsg::Pong)).is_ok());
    }
    #[test]
    fn room_share_prefixes_leave_capacity_for_friends() {
        let a = Accounts::default();
        for ip in [address(1), "2001:db8::1".parse().unwrap()] {
            let shares = a.shares(Some(ip));
            assert!(shares.outgoing((8 << 20) + 1).is_none());
        }
    }
    #[test]
    fn room_share_waiting_for_files_preserves_a_healthy_connection() {
        for files in [false, true] {
            let a = Accounts::default();
            let mut h = match_room(files);
            let w = connect(&mut h, &a, address(1));
            join(&w, 1);
            let shares = a.shares(Some(address(1)));
            let held = shares.outgoing(shares.spare() as u32).unwrap();
            for t in [0, 5000, 10000, 15000] {
                send(&w, ClientMsg::Ping);
                h.pump(t);
                assert_eq!(h.connections(), 1);
            }
            drop(held);
            h.pump(15001);
            h.pump(15002);
            assert!(has(&w, |m| matches!(m, ServerMsg::Log { .. })));
        }
    }
    #[test]
    fn room_share_a_waiting_peer_does_not_delay_the_next() {
        let mut h = match_room(false);
        let a = Accounts::default();
        let s = connect(&mut h, &a, address(1));
        join(&s, 1);
        let b = connect(&mut h, &a, address(2));
        join(&b, 2);
        let shares = a.shares(Some(address(1)));
        let _held = shares.outgoing(shares.spare() as u32).unwrap();
        h.pump(0);
        assert!(!has(&s, |m| matches!(m, ServerMsg::Log { .. })));
        assert!(has(&b, |m| matches!(m, ServerMsg::Log { .. })));
    }
    #[test]
    fn room_share_each_origin_gets_time_to_introduce_itself() {
        let a = Accounts::default();
        let mut h = match_room(false);
        let mut waiting = Vec::new();
        for _ in 0..32 {
            waiting.push(connect(&mut h, &a, address(1)));
        }
        let p = connect(&mut h, &a, address(2));
        for now in (0..300).step_by(3) {
            waiting.push(connect(&mut h, &a, address(1)));
            h.pump(now);
        }
        let mut msg = hello();
        if let ClientMsg::Hello { token, .. } = &mut msg {
            *token = Some(proto::SeatToken([1; 16]));
        }
        send(&p, msg);
        h.pump(300);
        assert!(has(&p, |m| matches!(
            m,
            ServerMsg::Welcome { seat: Some(_), .. }
        )));
    }
}

#[cfg(test)]
mod portion_tests {
    use super::*;
    #[test]
    fn room_share_snapshot_with_a_room_update() {
        let (mut t, _peer) = channel(Arc::default());
        let bytes = vec![1; 400 << 10];
        for (i, chunk) in bytes.chunks(proto::SNAPSHOT_CHUNK_BYTES).enumerate() {
            let frame = proto::encode(&proto::ServerMsg::SnapshotChunk {
                transfer_id: 1,
                offset: (i * proto::SNAPSHOT_CHUNK_BYTES) as u32,
                bytes: chunk.to_vec(),
            });
            t.send(&frame).unwrap();
        }
        t.send(&proto::encode(&proto::ServerMsg::Pong)).unwrap();
        assert!(t.send_spare_bytes() > 64 << 10);
    }
}

#[cfg(all(test, target_os = "linux"))]
mod usage_tests {
    use super::*;
    use crate::rooms::{Clock, Entropy, Rooms, file_tests::filled};
    use crate::shares::ROOM_MAP_FLOOR;
    use crate::siblings::Siblings;

    fn resident_kib() -> usize {
        let status = std::fs::read_to_string("/proc/self/status").unwrap();
        status
            .lines()
            .find(|l| l.starts_with("VmRSS:"))
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse()
            .unwrap()
    }

    #[test]
    fn room_share_combined_resident_size() {
        if run_in_own_process("chan::usage_tests::room_share_combined_resident_size") {
            return;
        }
        let rooms = Rooms::start(
            Entropy::open().unwrap(),
            Clock::new(),
            Siblings::None,
            "m-test".into(),
        )
        .unwrap();
        // 4 full 8 MiB rooms filling the 32 MiB shared file pool.
        for i in 0..4 {
            let code = format!("R{i:05}");
            rooms.adopt(&code, filled(&code), 300).unwrap();
        }
        let mut sockets: Vec<_> = (0..1500).map(|_| channel(Arc::default())).collect();
        let large = vec![1; 64 << 10];
        for (transport, _) in sockets.iter_mut().take(64) {
            for _ in 0..8 {
                transport.send(&large).unwrap();
            }
        }
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        rt.block_on(async {
            for (_, s) in sockets.iter().take(32) {
                for _ in 0..4 {
                    assert!(s.deliver(TransportEvent::Message(large.clone())).await);
                }
            }
            for (transport, s) in sockets.iter_mut().skip(64) {
                transport.send(&[1; 16 << 10]).unwrap();
                assert!(s.deliver(TransportEvent::Message(vec![1; 4096])).await);
            }
        });
        let rss_base = resident_kib();
        eprintln!("combined base (4 full rooms + 1500 room sockets) KiB {rss_base}");

        // 48 live rooms with 32 KiB map floors that fill the 12 MiB shared history pool.
        let live_template =
            crate::rooms::history_tests::live_room_with_map("ABC123", 4, ROOM_MAP_FLOOR)
                .export(185_000);
        for i in 4..52u32 {
            let code = format!("R{i:05}");
            let room = proto::RoomCore::import(
                rooms.room_config("ABC123".into()),
                &live_template,
                200_000,
            )
            .unwrap();
            rooms.adopt(&code, room, 300).unwrap();
        }
        drop(live_template);
        assert_eq!(rooms.history.bytes(), proto::history::SERVER_BYTES);
        let rss_history = resident_kib();
        eprintln!("plus 48 live rooms (32 KiB maps + 12 MiB history pool) KiB {rss_history}");

        // Matches in turns whose logs fill the space that all of them share.
        let used = resident_kib();
        let long = crate::rooms::tests::long_match(
            rooms.room_config("ABC123".into()),
            proto::room::MAX_TURN_LOG_BYTES - proto::room::HELD_INPUT_BYTES,
        )
        .export(0);
        let matches = (crate::shares::TURN_LOG_BYTES / proto::room::MAX_TURN_LOG_BYTES) as u32;
        for i in 52..52 + matches {
            let cfg = rooms.room_config("ABC123".into());
            let room = proto::RoomCore::import(cfg, &long, 0).unwrap();
            rooms.adopt(&format!("R{i:05}"), room, 300).unwrap();
        }
        drop(long);
        let rss_turns = resident_kib();
        eprintln!(
            "plus {matches} long matches in turns KiB {rss_turns} ({} more)",
            rss_turns - used
        );

        // The remaining rooms at their 32 KiB map floor (300 rooms total).
        for i in 52 + matches..300u32 {
            let code = format!("R{i:05}");
            let mut r = proto::RoomCore::new(proto::RoomConfig::new(
                proto::RoomCode(code.clone()),
                proto::RoomKind::Relay,
            ));
            r.handle(
                0,
                proto::ConnId(1),
                proto::ClientMsg::Hello {
                    proto: proto::PROTO_VERSION,
                    sim_id: 1,
                    room: proto::RoomCode(code.clone()),
                    role: proto::Role::Player,
                    name: "Ada".into(),
                    token: None,
                    resume_seq: None,
                },
                [1; 16],
            );
            let mut bytes = vec![7u8; ROOM_MAP_FLOOR];
            bytes[..4].copy_from_slice(&i.to_le_bytes());
            let hash = proto::BlobHash::of(&bytes);
            for (n, part) in bytes.chunks(proto::room::BLOB_CHUNK).enumerate() {
                r.handle(
                    0,
                    proto::ConnId(1),
                    proto::ClientMsg::Blob {
                        hash,
                        offset: (n * proto::room::BLOB_CHUNK) as u32,
                        bytes: part.to_vec(),
                    },
                    [1; 16],
                );
            }
            assert_eq!(r.file_bytes(), ROOM_MAP_FLOOR);
            let room =
                proto::RoomCore::import(rooms.room_config(code.clone()), &r.export(0), 0).unwrap();
            rooms.adopt(&code, room, 300).unwrap();
        }
        let rss_floors = resident_kib();
        eprintln!("plus 248 rooms at 32 KiB floor (300 rooms total) KiB {rss_floors}");

        // Dedicated late-joiner snapshot pool (8 MiB).
        let snapshots: Vec<Vec<u8>> = (0..8).map(|i| vec![i + 1; 1 << 20]).collect();
        let rss_snapshots = resident_kib();
        eprintln!("plus 8 MiB snapshots KiB {rss_snapshots}");

        // 1,000 party sockets using their own control allowance (8 KiB out + 4 KiB in).
        let mut party: Vec<_> = (0..1000)
            .map(|_| {
                channel_with_limits(
                    Arc::default(),
                    Arc::default(),
                    Shares::default(),
                    party_limits(FIRST_MESSAGE_TIMEOUT),
                )
            })
            .collect();
        rt.block_on(async {
            for (transport, s) in &mut party {
                transport.send(&[1; PARTY_OUT_CONTROL]).unwrap();
                assert!(
                    s.deliver(TransportEvent::Message(vec![1; PARTY_IN_CONTROL]))
                        .await
                );
            }
        });
        assert_eq!(IN_POOL.available_permits(), 0);
        assert_eq!(OUT_POOL.available_permits(), 0);
        assert_eq!(rooms.history.bytes(), proto::history::SERVER_BYTES);
        assert_eq!(rooms.count(), 300);
        let rss = resident_kib();
        eprintln!("combined resident KiB (everything full once) {rss}");
        assert!(rss <= 188 * 1024, "combined resident KiB too high: {rss}");
        // Rooms on their way to another server are there twice, up to this many bytes, and one of them as it
        // is unpacked.
        let moving: Vec<Vec<u8>> =
            (0..(crate::rooms::HANDOFF_BUDGET_BYTES + crate::MAX_ADOPT_BODY) >> 20)
                .map(|i| vec![i as u8 + 1; 1 << 20])
                .collect();
        let rss = resident_kib();
        eprintln!("with rooms on the move KiB {rss}");
        assert!(
            rss <= 215 * 1024,
            "resident KiB too high in a deploy: {rss}"
        );
        drop(moving);
        drop((snapshots, party, sockets, rooms));
    }
}
