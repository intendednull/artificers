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
static OUT_POOL: LazyLock<Arc<Semaphore>> = LazyLock::new(|| Arc::new(Semaphore::new(48 << 20)));
static IN_POOL: LazyLock<Arc<Semaphore>> = LazyLock::new(|| Arc::new(Semaphore::new(16 << 20)));
pub const FIRST_MESSAGE_TIMEOUT: Duration = Duration::from_secs(10);
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
const FINISH: Duration = Duration::from_secs(5);

struct Frame<T> {
    value: T,
    _local: OwnedSemaphorePermit,
    _pool: OwnedSemaphorePermit,
    _address: Vec<OwnedSemaphorePermit>,
}

#[derive(Default)]
struct Queue {
    frames: VecDeque<Frame<Vec<u8>>>,
    closed: bool,
}
struct Output {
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
        let last = q.frames.pop_back().filter(|f| {
            f.value.len() <= 16
                && matches!(
                    proto::decode_server(&f.value),
                    Ok(proto::ServerMsg::Error { .. }
                        | proto::ServerMsg::Desync { .. }
                        | proto::ServerMsg::Draining)
                )
        });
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
pub struct ChanTransport {
    inbound: mpsc::Receiver<Frame<TransportEvent>>,
    out: Arc<Output>,
    done: bool,
    closing: bool,
}
pub struct SocketEnds {
    inbound: mpsc::Sender<Frame<TransportEvent>>,
    in_bytes: Arc<Semaphore>,
    out: Arc<Output>,
    wake: Arc<Notify>,
}
pub fn channel(wake: Arc<Notify>) -> (ChanTransport, SocketEnds) {
    channel_for(wake, Shares::default())
}
pub(crate) fn channel_for(wake: Arc<Notify>, shares: Shares) -> (ChanTransport, SocketEnds) {
    let (tx, rx) = mpsc::channel(QUEUE);
    let out = Arc::new(Output {
        shares,
        state: Mutex::default(),
        ready: Notify::new(),
        finish: Notify::new(),
        bytes: Arc::new(Semaphore::new(SOCKET_BYTES)),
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
            in_bytes: Arc::new(Semaphore::new(IN_BYTES)),
            out,
            wake,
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
        if self.done || q.closed || q.frames.len() >= QUEUE {
            return Err(SendError);
        }
        let len = u32::try_from(bytes.len()).map_err(|_| SendError)?;
        let local = self
            .out
            .bytes
            .clone()
            .try_acquire_many_owned(len)
            .map_err(|_| SendError)?;
        let pool = OUT_POOL
            .clone()
            .try_acquire_many_owned(len)
            .map_err(|_| SendError)?;
        q.frames.push_back(Frame {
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
        QUEUE - self.out.lock().frames.len()
    }
    fn send_spare_bytes(&self) -> usize {
        self.out
            .bytes
            .available_permits()
            .min(self.shared_spare_bytes())
    }
    fn shared_spare_bytes(&self) -> usize {
        OUT_POOL
            .available_permits()
            .saturating_sub(CONTROL_RESERVE)
            .min(self.out.shares.spare())
    }
}
impl SocketEnds {
    async fn deliver(&self, ev: TransportEvent) -> bool {
        let len = match &ev {
            TransportEvent::Message(bytes) => bytes.len(),
            _ => 0,
        };
        if len > IN_BYTES {
            return false;
        }
        let Ok(local) = self.in_bytes.clone().acquire_many_owned(len as u32).await else {
            return false;
        };
        let Ok(pool) = IN_POOL.clone().try_acquire_many_owned(len as u32) else {
            return false;
        };
        let Some(address) = self.out.shares.incoming(len as u32) else {
            return false;
        };
        let ok = self
            .inbound
            .send(Frame {
                _address: address,
                value: ev,
                _local: local,
                _pool: pool,
            })
            .await
            .is_ok();
        self.wake.notify_one();
        ok
    }
    pub async fn run(self, ws: WebSocket) {
        self.run_with_hook(ws, |_| {}).await;
    }
    pub async fn run_with_hook(
        self,
        ws: WebSocket,
        on_first_outcome: impl FnMut(&proto::ServerMsg),
    ) {
        let out = self.out.clone();
        let driver = self.drive(ws, on_first_outcome);
        tokio::pin!(driver);
        tokio::select! {
            ()=&mut driver=>{},
            ()=out.finish.notified()=>{let _=tokio::time::timeout(FINISH,driver).await;}
        }
    }
    async fn drive(
        mut self,
        mut ws: WebSocket,
        mut on_first_outcome: impl FnMut(&proto::ServerMsg),
    ) {
        if !self.deliver(TransportEvent::Open).await {
            return;
        }
        let mut heard = false;
        let mut logged = false;
        let hello_deadline = tokio::time::Instant::now() + FIRST_MESSAGE_TIMEOUT;
        loop {
            tokio::select! {
                ()=tokio::time::sleep_until(hello_deadline),if !heard=>return close_gracefully(ws).await,
                m=ws.recv(), if !self.inbound.is_closed()=>{
                    if matches!(m,Some(Ok(Message::Binary(_)|Message::Text(_)))){heard=true;}
                    if !self.on_recv(m).await{return;}
                }
                frame=self.out.recv()=>match frame{
                    Some(Frame{value,_local,_pool,_address})=>{
                        if !logged && let Ok(msg)=proto::decode_server(&value)
                         && matches!(msg,proto::ServerMsg::Welcome{..}|proto::ServerMsg::Error{..}){
                             logged=true;on_first_outcome(&msg);
                        }
                        let large=value.len()>=4096;
                        let result=tokio::time::timeout(WRITE_TIMEOUT,ws.send(Message::Binary(value.into()))).await;
                        drop((_local,_pool,_address));
                        if !matches!(result,Ok(Ok(()))){return;}
                        if large || self.out.lock().frames.len()==QUEUE/8{self.wake.notify_one();}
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

#[cfg(test)]
mod tests {
    use super::*;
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
    fn room_capacity_many_independent_queues() {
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
        for (t, _) in &mut sockets {
            t.close();
        }
        let (mut other, _peer) = channel(Arc::new(Notify::new()));
        assert!(other.send(&bytes).is_ok());
    }
}
