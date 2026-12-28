//! Private playtest notes. Public write path only. An operator with a separate
//! scoped key reads the objects outside the relay. Nothing here logs input.
mod store;

use std::collections::VecDeque;
use std::hash::{BuildHasher, RandomState};
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::body::to_bytes;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderMap, StatusCode as Code, header};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;
use tokio::time::timeout;

use super::{App, client_ip};

const ORIGIN: &str = "https://artificers.fly.dev";
const MAX_BODY: usize = 8192;
const MAX_TEXT: usize = 1200;
const MAX_ACTIVE: usize = 4;
const PER_MINUTE: usize = 30;
const PER_SOURCE: usize = 6;
const PER_DAY: usize = 120;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Bug,
    Idea,
    Other,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Area {
    Lab,
    Spellcraft,
    Wardrobe,
    Canvas,
    Lobby,
    Practice,
    Match,
    Results,
    Replay,
    Other,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Layout {
    Desktop,
    Touch,
}

/// How the match beside the form was played. Live Trials by [`proto::LiveRules::key`].
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Play {
    Turns,
    LiveStandard,
    LiveLeader,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Details {
    area: Area,
    layout: Layout,
    #[serde(skip_serializing_if = "Option::is_none")]
    play: Option<Play>,
    #[serde(skip_serializing_if = "Option::is_none")]
    build: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Note {
    kind: Kind,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    details: Option<Details>,
}

#[derive(Serialize)]
struct Record {
    version: u8,
    submitted_at: u64,
    note: Note,
}

fn decode(payload: &[u8]) -> Result<Note, Code> {
    let mut note: Note = serde_json::from_slice(payload).map_err(|_| Code::BAD_REQUEST)?;
    if note.message.chars().count() > MAX_TEXT
        || note.message.chars().any(|c| {
            (c.is_control() && c != '\n')
                || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        || note.details.as_ref().and_then(|d| d.build.as_ref()).is_some_and(|v| {
            !(6..=16).contains(&v.len()) || !v.bytes().all(|b| b.is_ascii_hexdigit())
        })
    {
        return Err(Code::BAD_REQUEST);
    }
    note.message = note.message.trim().to_owned();
    // A pasted party invitation or peer connection description can contain
    // sensitive routing data. Inspect a normalized copy, never store it.
    let lower: String = note
        .message
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if lower.is_empty()
        || ["arp1-invite-", "arp1-answer-", "token=", "secret="]
            .iter()
            .any(|s| lower.contains(s))
        || lower.split(['?', '#', '&']).skip(1).any(|part| {
            ["room=", "party=", "p=", "p2p=", "sync="]
                .iter()
                .any(|s| part.starts_with(s))
        })
    {
        return Err(Code::BAD_REQUEST);
    }
    Ok(note)
}

// Hash the network bucket with a per-process random key. Nothing identifying
// goes in the inbox. The rolling limits are per relay process, not a quota
// across replicas. Invalid attempts can fill only the short window.
struct Limits {
    hash: RandomState,
    recent: VecDeque<(Instant, u64)>,
    writes: VecDeque<Instant>,
}

impl Limits {
    fn new() -> Self {
        Self {
            hash: RandomState::new(),
            recent: VecDeque::new(),
            writes: VecDeque::new(),
        }
    }

    fn admit(&mut self, ip: IpAddr, now: Instant) -> bool {
        let source = match ip.to_canonical() {
            IpAddr::V4(ip) => self.hash.hash_one(ip.octets()),
            IpAddr::V6(ip) => self.hash.hash_one(&ip.octets()[..8]),
        };
        while self.recent.front().is_some_and(|(start, _)| {
            now.saturating_duration_since(*start) >= Duration::from_secs(60)
        }) {
            self.recent.pop_front();
        }
        if self.recent.len() >= PER_MINUTE
            || self.recent.iter().filter(|(_, s)| *s == source).count() >= PER_SOURCE
        {
            return false;
        }
        self.recent.push_back((now, source));
        true
    }

    fn write(&mut self, now: Instant) -> bool {
        while self.writes.front().is_some_and(|start| {
            now.saturating_duration_since(*start) >= Duration::from_secs(86_400)
        }) {
            self.writes.pop_front();
        }
        if self.writes.len() >= PER_DAY {
            return false;
        }
        self.writes.push_back(now);
        true
    }
}

enum Destination {
    Disabled,
    Bucket(store::Bucket),
    #[cfg(test)]
    Capture(Mutex<Vec<Vec<u8>>>),
    #[cfg(test)]
    Failed,
}

pub(super) struct Service {
    to: Destination,
    limits: Mutex<Limits>,
    active: Semaphore,
}

impl Service {
    pub(super) fn from_env() -> Self {
        Self::new(match store::Bucket::from_env() {
            Some(value) => Destination::Bucket(value),
            None => Destination::Disabled,
        })
    }

    fn new(to: Destination) -> Self {
        Self {
            to,
            limits: Mutex::new(Limits::new()),
            active: Semaphore::new(MAX_ACTIVE),
        }
    }

    async fn accept(&self, req: Request, ip: IpAddr) -> Result<(), Code> {
        check_headers(req.headers())?;
        if req.uri().query().is_some() {
            return Err(Code::BAD_REQUEST);
        }
        if matches!(self.to, Destination::Disabled) {
            return Err(Code::SERVICE_UNAVAILABLE);
        }
        let _permit = self
            .active
            .try_acquire()
            .map_err(|_| Code::SERVICE_UNAVAILABLE)?;
        if !self
            .limits
            .lock()
            .map_err(|_| Code::SERVICE_UNAVAILABLE)?
            .admit(ip, Instant::now())
        {
            return Err(Code::TOO_MANY_REQUESTS);
        }
        let bytes = timeout(Duration::from_secs(5), to_bytes(req.into_body(), MAX_BODY))
            .await
            .map_err(|_| Code::REQUEST_TIMEOUT)?
            .map_err(|_| Code::PAYLOAD_TOO_LARGE)?;
        let note = decode(&bytes)?;
        let submitted_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| Code::SERVICE_UNAVAILABLE)?
            .as_secs();
        let body = serde_json::to_vec(&Record {
            version: 1,
            submitted_at,
            note,
        })
        .map_err(|_| Code::SERVICE_UNAVAILABLE)?;
        if !self
            .limits
            .lock()
            .map_err(|_| Code::SERVICE_UNAVAILABLE)?
            .write(Instant::now())
        {
            return Err(Code::TOO_MANY_REQUESTS);
        }
        match &self.to {
            Destination::Bucket(bucket) => bucket
                .put(submitted_at, body)
                .await
                .map_err(|()| Code::SERVICE_UNAVAILABLE),
            #[cfg(test)]
            Destination::Capture(store) => {
                store.lock().unwrap().push(body);
                Ok(())
            }
            #[cfg(test)]
            Destination::Failed => Err(Code::SERVICE_UNAVAILABLE),
            Destination::Disabled => Err(Code::SERVICE_UNAVAILABLE),
        }
    }
}

fn single<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    let first = values.next()?.to_str().ok()?;
    values.next().is_none().then_some(first)
}

fn check_headers(h: &HeaderMap) -> Result<(), Code> {
    if single(h, "origin") != Some(ORIGIN)
        || single(h, "x-artificers-feedback") != Some("1")
        || (h.contains_key("sec-fetch-site") && single(h, "sec-fetch-site") != Some("same-origin"))
        || h.contains_key(header::AUTHORIZATION)
        || h.contains_key(header::COOKIE)
    {
        return Err(Code::FORBIDDEN);
    }
    if single(h, "content-type") != Some("application/json")
        || h.contains_key(header::CONTENT_ENCODING)
    {
        return Err(Code::UNSUPPORTED_MEDIA_TYPE);
    }
    if h.contains_key(header::CONTENT_LENGTH)
        && single(h, "content-length")
            .and_then(|n| n.parse::<usize>().ok())
            .is_none_or(|n| n > MAX_BODY)
    {
        return Err(Code::PAYLOAD_TOO_LARGE);
    }
    Ok(())
}

pub(super) async fn submit(
    State(app): State<Arc<App>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    req: Request,
) -> Response {
    let ip = client_ip(&app, req.headers(), peer);
    let status = app
        .feedback
        .accept(req, ip)
        .await
        .err()
        .unwrap_or(Code::CREATED);
    (status, [(header::CACHE_CONTROL, "no-store")]).into_response()
}

#[cfg(test)]
mod tests;
