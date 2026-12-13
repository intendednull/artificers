//! [`PartyCore`]: the pure, deterministic global party state machine (`docs/handoff/hub-spec.md` §4).
//!
//! `PartyCore` has no sockets, clocks, randomness, or persistent storage: the host passes `now`
//! (ms) and 16 unpredictable bytes (`fresh`) with every inbound message. The relay hosts one
//! `PartyCore` per active party beside `RoomCore` and reuses the same Crockford routing,
//! `/internal/owns` discovery, `fly-replay` affinity, and drain handoff (`/internal/adopt`).
//!
//! # Security properties (hub-spec §4.5, §4.7)
//!
//! - **Code derived from secret (`blake3`):** a 10-character Crockford base32 [`PartyCode`] (50
//!   bits) is derived from a 16-byte [`PartySecret`] via domain-separated `blake3::derive_key`.
//!   An empty relay with zero storage verifies a reviver holds the secret by recomputing the code
//!   and comparing in constant time.
//! - **Constant-time comparisons (`subtle`):** [`PartySecret`], [`MemberToken`], [`RevivalProof`],
//!   and secret-to-code verification all compare bytes via `subtle::ConstantTimeEq`. Member token
//!   lookups scan every member slot without short-circuiting.
//! - **Redacted `Debug`:** secret and token types never print raw bytes in `Debug` output.
//! - **Kick rotates code & secret:** kicking a member removes their slot (invalidating their
//!   [`MemberToken`]), closes their connection, and rotates both [`PartySecret`] and [`PartyCode`],
//!   distributing the new credentials ONLY to remaining connected members.
//! - **Bounded untrusted input:** every wire frame fits [`PARTY_MAX_MSG`] (4 KiB), names are
//!   bounded in chars and bytes with control and BiDi characters rejected, presence updates are
//!   rate-limited to 2/s per member, and `unsafe_code = "forbid"` applies crate-wide.

use std::fmt;

use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;

use crate::{ConnId, ImportError, MAX_MSG, RateLimit, RoomCode, decode, encode};

/// Party wire protocol version. Checked in [`PartyClientMsg::Hello`] and [`PartyCore::import`].
pub const PARTY_PROTO_VERSION: u16 = 1;
/// Handoff format version carried in [`PartyCore::export`].
pub const PARTY_HANDOFF_VERSION: u16 = 1;
/// Fixed magic prefix of [`PartyCore::export`] payloads.
const PARTY_HANDOFF_MAGIC: [u8; 4] = *b"SPPH";
/// Header length: magic (4) + handoff version (2) + party proto version (2).
const PARTY_HANDOFF_HEADER_LEN: usize = 8;

/// Hard ceiling on members in one party (hub-spec §0, §4.1).
pub const MAX_PARTY_MEMBERS: u8 = 8;
/// Length of a Crockford base32 party code (hub-spec §4.1: 10 characters = 50 bits).
pub const PARTY_CODE_LEN: usize = 10;
/// Length of a Crockford base32 room code (tech §4.5: 6 characters).
const ROOM_CODE_LEN: usize = 6;
/// Maximum party frame size in bytes (hub-spec §4.2: every message fits `MAX_MSG` = 4 KiB).
pub const PARTY_MAX_MSG: u32 = MAX_MSG;
/// Maximum display name length in Unicode scalar values (matches rooms).
pub const PARTY_MAX_NAME_CHARS: usize = 16;
/// Maximum display name length in UTF-8 bytes.
pub const PARTY_MAX_NAME_BYTES: usize = 64;
/// Default silence/leave grace before closing a silent socket or migrating leadership (ms).
pub const PARTY_LEAVE_GRACE_MS: u64 = 10_000;
/// Presence rate limit per member: at most 2 updates/second (hub-spec §4.2).
pub const PARTY_PRESENCE_RATE: RateLimit = RateLimit {
    per_sec: 2,
    burst: 2,
};
/// General per-connection message rate limit.
pub const PARTY_MSG_RATE: RateLimit = RateLimit {
    per_sec: 20,
    burst: 40,
};

/// Crockford base32 alphabet (32 unambiguous ASCII symbols).
const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
/// Domain separation context for deriving a [`PartyCode`] from a [`PartySecret`].
const CODE_DERIVE_CONTEXT: &str = "runebreak party code v1";
/// Domain separation context for keyed [`RevivalProof`] MAC derivation.
const REVIVAL_PROOF_CONTEXT: &str = "runebreak party revival proof v1";

// ---------------------------------------------------------------------------------------------
// Identifiers & cryptographic credentials

/// Ten-character Crockford base32 party code (hub-spec §4.1).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PartyCode(pub String);

/// Monotonic per-party member identifier (`1..=u16::MAX`, never `0` for real members).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct MemberId(pub u16);

/// 16-byte party secret held by party members and used to derive [`PartyCode`] and prove
/// membership on cold revival (hub-spec §4.5).
///
/// Equality is constant-time (`subtle::ConstantTimeEq`); `Debug` is always redacted.
#[derive(Clone, Serialize, Deserialize)]
pub struct PartySecret(pub [u8; 16]);

impl PartySecret {
    /// 32 lowercase hex digits for device-local storage or HTTPS API transport.
    pub fn to_hex(&self) -> String {
        bytes_to_hex(&self.0)
    }

    /// Parses 32 hex digits (either case; surrounding whitespace ignored).
    pub fn from_hex(s: &str) -> Option<PartySecret> {
        hex_to_bytes_16(s).map(PartySecret)
    }
}

impl PartialEq for PartySecret {
    fn eq(&self, other: &Self) -> bool {
        bool::from(self.0.ct_eq(&other.0))
    }
}

impl Eq for PartySecret {}

impl fmt::Debug for PartySecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PartySecret([REDACTED])")
    }
}

/// 16-byte per-member reconnect token, sent ONLY to that member in [`PartyServerMsg::Welcome`].
///
/// Equality is constant-time (`subtle::ConstantTimeEq`); `Debug` is always redacted.
#[derive(Clone, Serialize, Deserialize)]
pub struct MemberToken(pub [u8; 16]);

impl MemberToken {
    /// 32 lowercase hex digits for device-local storage.
    pub fn to_hex(&self) -> String {
        bytes_to_hex(&self.0)
    }

    /// Parses 32 hex digits (either case; surrounding whitespace ignored).
    pub fn from_hex(s: &str) -> Option<MemberToken> {
        hex_to_bytes_16(s).map(MemberToken)
    }
}

impl PartialEq for MemberToken {
    fn eq(&self, other: &Self) -> bool {
        bool::from(self.0.ct_eq(&other.0))
    }
}

impl Eq for MemberToken {}

impl fmt::Debug for MemberToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("MemberToken([REDACTED])")
    }
}

/// 32-byte BLAKE3 keyed revival MAC bound to `(PartySecret, PartyCode)`.
///
/// Equality is constant-time (`subtle::ConstantTimeEq`); `Debug` is always redacted.
#[derive(Clone, Serialize, Deserialize)]
pub struct RevivalProof(pub [u8; 32]);

impl RevivalProof {
    pub fn to_hex(&self) -> String {
        bytes_to_hex(&self.0)
    }

    pub fn from_hex(s: &str) -> Option<RevivalProof> {
        let s = s.trim().as_bytes();
        if s.len() != 64 {
            return None;
        }
        let mut b = [0u8; 32];
        for (i, pair) in s.chunks(2).enumerate() {
            let pair = std::str::from_utf8(pair).ok()?;
            b[i] = u8::from_str_radix(pair, 16).ok()?;
        }
        Some(RevivalProof(b))
    }
}

impl PartialEq for RevivalProof {
    fn eq(&self, other: &Self) -> bool {
        bool::from(self.0.ct_eq(&other.0))
    }
}

impl Eq for RevivalProof {}

impl fmt::Debug for RevivalProof {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RevivalProof([REDACTED])")
    }
}

fn bytes_to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn hex_to_bytes_16(s: &str) -> Option<[u8; 16]> {
    let s = s.trim().as_bytes();
    if s.len() != 32 {
        return None;
    }
    let mut b = [0u8; 16];
    for (i, pair) in s.chunks(2).enumerate() {
        let pair = std::str::from_utf8(pair).ok()?;
        b[i] = u8::from_str_radix(pair, 16).ok()?;
    }
    Some(b)
}

/// Derives the canonical 10-character Crockford base32 [`PartyCode`] from a [`PartySecret`] using
/// domain-separated `blake3::derive_key` (50 uniform bits, zero modulo bias).
pub fn derive_party_code(secret: &PartySecret) -> PartyCode {
    let digest = blake3::derive_key(CODE_DERIVE_CONTEXT, &secret.0);
    let mut code = String::with_capacity(PARTY_CODE_LEN);
    for &b in &digest[..PARTY_CODE_LEN] {
        code.push(CROCKFORD[usize::from(b & 31)] as char);
    }
    PartyCode(code)
}

/// Constant-time check that `secret` derives `code` (hub-spec §4.5 storage-free revival check).
pub fn verify_party_secret(code: &PartyCode, secret: &PartySecret) -> bool {
    let expected = derive_party_code(secret);
    let a = expected.0.as_bytes();
    let b = code.0.as_bytes();
    a.len() == b.len() && bool::from(a.ct_eq(b))
}

/// Computes a domain-separated BLAKE3 keyed MAC proving possession of `secret` for `code`.
pub fn compute_revival_proof(secret: &PartySecret, code: &PartyCode) -> RevivalProof {
    let key = blake3::derive_key(REVIVAL_PROOF_CONTEXT, &secret.0);
    let hash = blake3::keyed_hash(&key, code.0.as_bytes());
    RevivalProof(*hash.as_bytes())
}

/// Constant-time verification of a [`RevivalProof`] against `(secret, code)`.
pub fn verify_revival_proof(secret: &PartySecret, code: &PartyCode, proof: &RevivalProof) -> bool {
    let expected = compute_revival_proof(secret, code);
    expected == *proof
}

/// Normalises a user-typed 10-char Crockford party code: trims, uppercases, maps `I`/`L` → `1`
/// and `O` → `0`. Returns `None` unless the result is 10 valid Crockford characters.
pub fn normalize_party_code(raw: &str) -> Option<PartyCode> {
    let code: String = raw
        .trim()
        .chars()
        .map(|c| match c.to_ascii_uppercase() {
            'I' | 'L' => '1',
            'O' => '0',
            c => c,
        })
        .collect();
    (code.len() == PARTY_CODE_LEN && code.bytes().all(|b| CROCKFORD.contains(&b)))
        .then_some(PartyCode(code))
}

/// Normalises a 6-char Crockford room code for [`PartyClientMsg::AnnounceActivity`].
pub fn normalize_activity_room_code(raw: &str) -> Option<RoomCode> {
    let code: String = raw
        .trim()
        .chars()
        .map(|c| match c.to_ascii_uppercase() {
            'I' | 'L' => '1',
            'O' => '0',
            c => c,
        })
        .collect();
    (code.len() == ROOM_CODE_LEN && code.bytes().all(|b| CROCKFORD.contains(&b)))
        .then_some(RoomCode(code))
}

fn is_disallowed_name_char(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
        )
}

/// Validates a party display name: 1–16 Unicode scalar values, ≤ 64 UTF-8 bytes, not whitespace-only,
/// and free of control or Unicode BiDi override characters.
pub fn valid_party_name(name: &str) -> bool {
    let chars = name.chars().count();
    name.len() <= PARTY_MAX_NAME_BYTES
        && (1..=PARTY_MAX_NAME_CHARS).contains(&chars)
        && !name.trim().is_empty()
        && !name.chars().any(is_disallowed_name_char)
}

// ---------------------------------------------------------------------------------------------
// Party state & wire messages

/// Where a party member currently is (hub-spec §4.1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Presence {
    /// Walking around the Artificer Lab hub.
    #[default]
    InLab,
    /// Using an in-Lab station (`0` Simulator, `1` Crafting/Anvil, `2` Customize/Mirror, `3` Worlds).
    AtStation(u8),
    /// Inside drop-in Practice.
    InPractice,
    /// Inside a live match.
    InMatch,
    /// Disconnected / hidden-tab idle. Strictly connection-derived; clients cannot set this.
    Away,
}

impl Presence {
    pub const STATION_SIMULATOR: u8 = 0;
    pub const STATION_CRAFTING: u8 = 1;
    pub const STATION_CUSTOMIZE: u8 = 2;
    pub const STATION_WORLDS: u8 = 3;
    pub const MAX_STATION_ID: u8 = 3;

    /// `true` if a client is allowed to report this presence value.
    pub fn is_client_settable(self) -> bool {
        match self {
            Presence::InLab | Presence::InPractice | Presence::InMatch => true,
            Presence::AtStation(id) => id <= Self::MAX_STATION_ID,
            Presence::Away => false,
        }
    }
}

/// Which activity room slot a party announcement targets (hub-spec §4.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActivityKind {
    Lab,
    Practice,
    Game,
}

/// One member's public view inside [`PartyState`]. Never contains tokens or secrets.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartyMember {
    pub id: MemberId,
    pub name: String,
    pub presence: Presence,
    pub online: bool,
}

/// The party state as every connected member sees it (hub-spec §4.1).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartyState {
    pub code: PartyCode,
    pub leader: MemberId,
    /// Members in join order (at most [`MAX_PARTY_MEMBERS`]).
    pub members: Vec<PartyMember>,
    /// `false`: only existing token holders (or secret-holding returners on revival) may join.
    pub open: bool,
    /// Whether non-leader members may announce [`ActivityKind::Game`] rooms (hub-spec §4.2).
    pub members_can_launch: bool,
    /// Active shared Lab room code, if any.
    pub lab: Option<RoomCode>,
    /// Active shared Practice room code, if any.
    pub practice: Option<RoomCode>,
    /// Active match room code (Match Setup or playing), if any.
    pub game: Option<RoomCode>,
}

/// Client → party host (hub-spec §4). **Variant order is the wire tag.**
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PartyClientMsg {
    /// First message on every party socket.
    Hello {
        proto: u16,
        code: PartyCode,
        /// Present when reconnecting to an existing member slot.
        token: Option<MemberToken>,
        /// Present when reviving an expired party or returning to a revived party.
        secret: Option<PartySecret>,
        /// Display name (validated by [`valid_party_name`]).
        name: String,
    },
    /// Voluntary leave: removes the member slot immediately and closes the socket.
    Leave,
    /// Update this member's display name.
    SetName(String),
    /// Cosmetic presence update (rate-limited to 2/s per member; `Away` is rejected).
    SetPresence(Presence),
    /// Announce a room code for Lab, Practice, or Game (compare-and-swap via `replacing`).
    AnnounceActivity {
        kind: ActivityKind,
        room: RoomCode,
        /// If replacing an expired/gone room code observed by the client, pass that stale code
        /// here so concurrent creators still converge on the first replacement.
        replacing: Option<RoomCode>,
    },
    /// Clear an activity slot if its stored code still equals `room`.
    ClearActivity { kind: ActivityKind, room: RoomCode },
    /// Leader only: remove a member, invalidate their token, and rotate the party code & secret.
    Kick(MemberId),
    /// Leader only: open or close the party to new invite-link joiners.
    SetOpen(bool),
    /// Leader only: allow or forbid non-leader members from launching `Game` rooms.
    SetMembersCanLaunch(bool),
    /// Leader only: transfer leadership to another online member.
    TransferLeader(MemberId),
    /// Keepalive / RTT probe.
    Ping,
}

/// Party host → client (hub-spec §4). **Variant order is the wire tag.**
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PartyServerMsg {
    /// Reply to `Hello`. `token` and `secret` go ONLY to this member and are never logged.
    Welcome {
        conn: ConnId,
        member_id: MemberId,
        token: MemberToken,
        secret: PartySecret,
        state: PartyState,
    },
    /// Updated party snapshot broadcast to connected members.
    State(PartyState),
    /// Reply to [`PartyClientMsg::AnnounceActivity`]: `room` is the canonical stored code
    /// (`accepted == true` when the sender's room won; `false` when another room was already set).
    ActivityResolved {
        kind: ActivityKind,
        room: RoomCode,
        accepted: bool,
    },
    /// Sent ONLY to remaining connected members after a `Kick` rotates the party code & secret.
    CodeRotated {
        code: PartyCode,
        secret: PartySecret,
    },
    /// Sent to a kicked member immediately before closing their connection.
    Kicked,
    /// Relay is draining / handing off; clients reconnect transparently.
    Draining,
    /// Non-fatal or fatal refusal.
    Error { code: PartyErrorCode },
    /// Reply to [`PartyClientMsg::Ping`].
    Pong,
}

/// Error codes emitted by [`PartyCore`] and the relay party endpoints.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PartyErrorCode {
    VersionMismatch,
    PartyNotFound,
    PartyFull,
    PartyClosed,
    NotLeader,
    BadToken,
    BadRevivalProof,
    TooLarge,
    RateLimited,
    Malformed,
    CannotKickSelf,
}

/// Checks a party frame against [`PARTY_MAX_MSG`] (4 KiB) before decoding.
pub fn check_party_size(bytes: &[u8]) -> Result<(), PartyErrorCode> {
    if bytes.len() > PARTY_MAX_MSG as usize {
        return Err(PartyErrorCode::TooLarge);
    }
    Ok(())
}

/// Decodes a client party frame with the 4 KiB cap applied. Never panics.
pub fn decode_party_client(bytes: &[u8]) -> Result<PartyClientMsg, PartyErrorCode> {
    check_party_size(bytes)?;
    decode(bytes).map_err(|_| PartyErrorCode::Malformed)
}

/// Decodes a server party frame with the 4 KiB cap applied. Never panics.
pub fn decode_party_server(bytes: &[u8]) -> Result<PartyServerMsg, PartyErrorCode> {
    check_party_size(bytes)?;
    decode(bytes).map_err(|_| PartyErrorCode::Malformed)
}

// ---------------------------------------------------------------------------------------------
// PartyCore

/// Host configuration for a [`PartyCore`].
#[derive(Clone, Debug)]
pub struct PartyConfig {
    pub code: PartyCode,
    pub secret: PartySecret,
    /// Maximum members allowed (`1..=MAX_PARTY_MEMBERS`, clamped at construction).
    pub max_members: u8,
    /// Silence before closing a connection and offline duration before leader migration (ms).
    pub leave_grace_ms: u64,
    /// Per-connection general message rate limit.
    pub rate: RateLimit,
    /// Per-connection cosmetic presence rate limit (hub-spec §4.2: 2/s).
    pub presence_rate: RateLimit,
}

impl PartyConfig {
    /// Creates a config with [`PartyCode`] derived automatically from `secret`.
    pub fn from_secret(secret: PartySecret) -> PartyConfig {
        let code = derive_party_code(&secret);
        PartyConfig {
            code,
            secret,
            max_members: MAX_PARTY_MEMBERS,
            leave_grace_ms: PARTY_LEAVE_GRACE_MS,
            rate: PARTY_MSG_RATE,
            presence_rate: PARTY_PRESENCE_RATE,
        }
    }

    /// Creates a config with an explicit code and secret (caller guarantees `verify_party_secret`).
    pub fn new(code: PartyCode, secret: PartySecret) -> PartyConfig {
        PartyConfig {
            code,
            secret,
            max_members: MAX_PARTY_MEMBERS,
            leave_grace_ms: PARTY_LEAVE_GRACE_MS,
            rate: PARTY_MSG_RATE,
            presence_rate: PARTY_PRESENCE_RATE,
        }
    }
}

/// One instruction emitted by [`PartyCore`] for its host (`PartyHost` / relay).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PartyOut {
    Send(ConnId, PartyServerMsg),
    /// Close this connection (after flushing messages queued before it).
    Close(ConnId),
    /// A `Kick` rotated the party code; the host must re-key its routing table atomically.
    CodeRotated {
        old_code: PartyCode,
        new_code: PartyCode,
    },
}

#[derive(Clone, Debug)]
struct Bucket {
    /// Thousandths of a token.
    tokens: u64,
    refilled: u64,
    limited: bool,
}

impl Bucket {
    fn new(rate: RateLimit, now: u64) -> Bucket {
        Bucket {
            tokens: u64::from(rate.burst) * 1000,
            refilled: now,
            limited: false,
        }
    }

    fn take(&mut self, rate: RateLimit, now: u64) -> bool {
        let cap = u64::from(rate.burst) * 1000;
        let dt = now.saturating_sub(self.refilled);
        self.tokens = self
            .tokens
            .saturating_add(dt.saturating_mul(u64::from(rate.per_sec)))
            .min(cap);
        self.refilled = now.max(self.refilled);
        if self.tokens >= 1000 {
            self.tokens -= 1000;
            self.limited = false;
            true
        } else {
            false
        }
    }
}

#[derive(Clone, Debug)]
struct Conn {
    id: ConnId,
    member_id: MemberId,
    last_heard: u64,
    msg_bucket: Bucket,
    presence_bucket: Bucket,
}

#[derive(Clone, Debug)]
struct MemberSlot {
    id: MemberId,
    name: String,
    token: MemberToken,
    presence: Presence,
    conn: Option<ConnId>,
    gone_since: Option<u64>,
}

/// Serialised party handoff payload (private 6PN `/internal/adopt` ONLY — contains secrets).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PartyHandoff {
    pub code: PartyCode,
    pub secret: PartySecret,
    pub leader: MemberId,
    pub next_member_id: u16,
    pub open: bool,
    pub members_can_launch: bool,
    pub lab: Option<RoomCode>,
    pub practice: Option<RoomCode>,
    pub game: Option<RoomCode>,
    pub members: Vec<HandoffMember>,
}

/// One member inside [`PartyHandoff`].
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HandoffMember {
    pub id: MemberId,
    pub name: String,
    pub token: MemberToken,
    /// Milliseconds the member had already been offline before export (0 if online at export).
    pub gone_elapsed_ms: u64,
}

/// Pure, deterministic state machine for one party (hub-spec §4).
#[derive(Clone, Debug)]
pub struct PartyCore {
    cfg: PartyConfig,
    /// Helloed connections, ascending by [`ConnId`].
    conns: Vec<Conn>,
    /// Members in join order (ascending [`MemberId`]).
    members: Vec<MemberSlot>,
    leader: MemberId,
    next_member_id: u16,
    open: bool,
    members_can_launch: bool,
    lab: Option<RoomCode>,
    practice: Option<RoomCode>,
    game: Option<RoomCode>,
}

impl PartyCore {
    /// Creates an empty party from `cfg`. Clamps `max_members` to `1..=MAX_PARTY_MEMBERS`.
    pub fn new(mut cfg: PartyConfig) -> PartyCore {
        cfg.max_members = cfg.max_members.clamp(1, MAX_PARTY_MEMBERS);
        PartyCore {
            cfg,
            conns: Vec::new(),
            members: Vec::new(),
            leader: MemberId(0),
            next_member_id: 1,
            open: true,
            members_can_launch: true,
            lab: None,
            practice: None,
            game: None,
        }
    }

    // -----------------------------------------------------------------------------------------
    // Queries

    pub fn code(&self) -> &PartyCode {
        &self.cfg.code
    }

    pub fn secret(&self) -> &PartySecret {
        &self.cfg.secret
    }

    pub fn state(&self) -> PartyState {
        PartyState {
            code: self.cfg.code.clone(),
            leader: self.leader,
            members: self
                .members
                .iter()
                .map(|m| PartyMember {
                    id: m.id,
                    name: m.name.clone(),
                    presence: if m.conn.is_some() {
                        m.presence
                    } else {
                        Presence::Away
                    },
                    online: m.conn.is_some(),
                })
                .collect(),
            open: self.open,
            members_can_launch: self.members_can_launch,
            lab: self.lab.clone(),
            practice: self.practice.clone(),
            game: self.game.clone(),
        }
    }

    /// `true` when zero connections are currently attached.
    pub fn is_empty(&self) -> bool {
        self.conns.is_empty()
    }

    /// Number of currently connected sockets.
    pub fn online_count(&self) -> usize {
        self.conns.len()
    }

    /// Number of member slots (online + away).
    pub fn member_count(&self) -> usize {
        self.members.len()
    }

    // -----------------------------------------------------------------------------------------
    // Drain handoff (hub-spec §4.1, §4.7)

    /// Exports the full party state for private sibling transfer (`POST /internal/adopt?party=`).
    ///
    /// **Security:** the returned bytes contain member tokens and the party secret. Never log them
    /// and never transmit them outside the private relay network.
    pub fn export(&self, now: u64) -> Vec<u8> {
        let members = self
            .members
            .iter()
            .map(|m| HandoffMember {
                id: m.id,
                name: m.name.clone(),
                token: m.token.clone(),
                gone_elapsed_ms: match (m.conn, m.gone_since) {
                    (Some(_), _) => 0,
                    (None, Some(since)) => now.saturating_sub(since),
                    (None, None) => 0,
                },
            })
            .collect();
        let body = PartyHandoff {
            code: self.cfg.code.clone(),
            secret: self.cfg.secret.clone(),
            leader: self.leader,
            next_member_id: self.next_member_id,
            open: self.open,
            members_can_launch: self.members_can_launch,
            lab: self.lab.clone(),
            practice: self.practice.clone(),
            game: self.game.clone(),
            members,
        };
        let encoded = encode(&body);
        let mut out = Vec::with_capacity(PARTY_HANDOFF_HEADER_LEN + encoded.len());
        out.extend_from_slice(&PARTY_HANDOFF_MAGIC);
        out.extend_from_slice(&PARTY_HANDOFF_VERSION.to_le_bytes());
        out.extend_from_slice(&PARTY_PROTO_VERSION.to_le_bytes());
        out.extend_from_slice(&encoded);
        out
    }

    /// Rebuilds a [`PartyCore`] from [`PartyCore::export`] bytes at `now`.
    ///
    /// Validates versions, secret-to-code derivation in constant time, member caps, unique ids,
    /// display names, and room codes. Never panics.
    pub fn import(mut cfg: PartyConfig, bytes: &[u8], now: u64) -> Result<PartyCore, ImportError> {
        if bytes.len() < PARTY_HANDOFF_HEADER_LEN || bytes[..4] != PARTY_HANDOFF_MAGIC {
            return Err(ImportError::Malformed);
        }
        let handoff_ver = u16::from_le_bytes([bytes[4], bytes[5]]);
        let proto_ver = u16::from_le_bytes([bytes[6], bytes[7]]);
        if handoff_ver != PARTY_HANDOFF_VERSION || proto_ver != PARTY_PROTO_VERSION {
            return Err(ImportError::VersionMismatch);
        }
        let body: PartyHandoff =
            decode(&bytes[PARTY_HANDOFF_HEADER_LEN..]).map_err(|_| ImportError::Malformed)?;

        cfg.max_members = cfg.max_members.clamp(1, MAX_PARTY_MEMBERS);

        // Verify code format and secret -> code derivation in constant time.
        let Some(norm_code) = normalize_party_code(&body.code.0) else {
            return Err(ImportError::Malformed);
        };
        if norm_code != body.code || body.code != cfg.code {
            return Err(ImportError::Malformed);
        }
        if !verify_party_secret(&body.code, &body.secret) {
            return Err(ImportError::Malformed);
        }

        if body.members.len() > usize::from(cfg.max_members) {
            return Err(ImportError::Malformed);
        }

        let mut max_id = 0u16;
        for (i, m) in body.members.iter().enumerate() {
            if m.id.0 == 0 || !valid_party_name(&m.name) {
                return Err(ImportError::Malformed);
            }
            if i > 0 && body.members[i - 1].id >= m.id {
                return Err(ImportError::Malformed);
            }
            max_id = max_id.max(m.id.0);
        }
        if body.next_member_id <= max_id {
            return Err(ImportError::Malformed);
        }
        if body.members.is_empty() {
            if body.leader != MemberId(0) {
                return Err(ImportError::Malformed);
            }
        } else if !body.members.iter().any(|m| m.id == body.leader) {
            return Err(ImportError::Malformed);
        }

        for room in [&body.lab, &body.practice, &body.game]
            .into_iter()
            .flatten()
        {
            if normalize_activity_room_code(&room.0).as_ref() != Some(room) {
                return Err(ImportError::Malformed);
            }
        }

        cfg.secret = body.secret;
        let members = body
            .members
            .into_iter()
            .map(|m| MemberSlot {
                id: m.id,
                name: m.name,
                token: m.token,
                presence: Presence::Away,
                conn: None,
                gone_since: Some(now.saturating_sub(m.gone_elapsed_ms)),
            })
            .collect();

        Ok(PartyCore {
            cfg,
            conns: Vec::new(),
            members,
            leader: body.leader,
            next_member_id: body.next_member_id,
            open: body.open,
            members_can_launch: body.members_can_launch,
            lab: body.lab,
            practice: body.practice,
            game: body.game,
        })
    }

    // -----------------------------------------------------------------------------------------
    // Inputs

    /// Handles one raw binary frame from `from`. Oversized or malformed frames close the
    /// connection. Never panics.
    pub fn handle_bytes(
        &mut self,
        now: u64,
        from: ConnId,
        bytes: &[u8],
        fresh: [u8; 16],
    ) -> Vec<PartyOut> {
        match decode_party_client(bytes) {
            Ok(msg) => self.handle(now, from, msg, fresh),
            Err(code) => {
                let mut out = vec![
                    PartyOut::Send(from, PartyServerMsg::Error { code }),
                    PartyOut::Close(from),
                ];
                self.drop_conn(now, from, &mut out);
                out
            }
        }
    }

    /// Handles one decoded [`PartyClientMsg`] from `from`. Never panics.
    ///
    /// `fresh` must come from unpredictable host entropy; it is used for new [`MemberToken`]s and
    /// rotated [`PartySecret`]s on `Kick`.
    pub fn handle(
        &mut self,
        now: u64,
        from: ConnId,
        msg: PartyClientMsg,
        fresh: [u8; 16],
    ) -> Vec<PartyOut> {
        let mut out = Vec::new();
        let Some(ci) = self.conn_index(from) else {
            if let PartyClientMsg::Hello { .. } = msg {
                self.hello(now, from, msg, fresh, &mut out);
            } else {
                send_err(&mut out, from, PartyErrorCode::Malformed);
                out.push(PartyOut::Close(from));
            }
            return out;
        };

        self.conns[ci].last_heard = now;
        if !self.conns[ci].msg_bucket.take(self.cfg.rate, now) {
            if !self.conns[ci].msg_bucket.limited {
                self.conns[ci].msg_bucket.limited = true;
                send_err(&mut out, from, PartyErrorCode::RateLimited);
            }
            return out;
        }

        let member_id = self.conns[ci].member_id;
        match msg {
            PartyClientMsg::Hello { .. } => {
                send_err(&mut out, from, PartyErrorCode::Malformed);
            }
            PartyClientMsg::Leave => {
                self.leave(from, member_id, &mut out);
            }
            PartyClientMsg::SetName(name) => {
                if !valid_party_name(&name) {
                    send_err(&mut out, from, PartyErrorCode::Malformed);
                } else if let Some(m) = self.member_mut(member_id) {
                    m.name = name;
                    self.broadcast_state(&mut out);
                }
            }
            PartyClientMsg::SetPresence(presence) => {
                if !presence.is_client_settable() {
                    send_err(&mut out, from, PartyErrorCode::Malformed);
                } else if !self.conns[ci]
                    .presence_bucket
                    .take(self.cfg.presence_rate, now)
                {
                    if !self.conns[ci].presence_bucket.limited {
                        self.conns[ci].presence_bucket.limited = true;
                        send_err(&mut out, from, PartyErrorCode::RateLimited);
                    }
                } else if let Some(m) = self.member_mut(member_id)
                    && m.presence != presence
                {
                    m.presence = presence;
                    self.broadcast_state(&mut out);
                }
            }
            PartyClientMsg::AnnounceActivity {
                kind,
                room,
                replacing,
            } => {
                self.announce_activity(from, member_id, kind, room, replacing, &mut out);
            }
            PartyClientMsg::ClearActivity { kind, room } => {
                self.clear_activity(from, member_id, kind, room, &mut out);
            }
            PartyClientMsg::Kick(target) => {
                self.kick(from, member_id, target, fresh, &mut out);
            }
            PartyClientMsg::SetOpen(open) => {
                if self.leader != member_id {
                    send_err(&mut out, from, PartyErrorCode::NotLeader);
                } else if self.open != open {
                    self.open = open;
                    self.broadcast_state(&mut out);
                }
            }
            PartyClientMsg::SetMembersCanLaunch(allow) => {
                if self.leader != member_id {
                    send_err(&mut out, from, PartyErrorCode::NotLeader);
                } else if self.members_can_launch != allow {
                    self.members_can_launch = allow;
                    self.broadcast_state(&mut out);
                }
            }
            PartyClientMsg::TransferLeader(target) => {
                if self.leader != member_id {
                    send_err(&mut out, from, PartyErrorCode::NotLeader);
                } else if self
                    .members
                    .iter()
                    .any(|m| m.id == target && m.conn.is_some())
                {
                    if self.leader != target {
                        self.leader = target;
                        self.broadcast_state(&mut out);
                    }
                } else {
                    send_err(&mut out, from, PartyErrorCode::Malformed);
                }
            }
            PartyClientMsg::Ping => {
                out.push(PartyOut::Send(from, PartyServerMsg::Pong));
            }
        }
        out
    }

    /// Called when `conn`'s transport closes.
    pub fn closed(&mut self, now: u64, conn: ConnId) -> Vec<PartyOut> {
        let mut out = Vec::new();
        self.drop_conn(now, conn, &mut out);
        out
    }

    /// Time passes: closes silent connections and migrates leadership after `leave_grace_ms`.
    pub fn tick(&mut self, now: u64) -> Vec<PartyOut> {
        let mut out = Vec::new();
        let silent: Vec<(ConnId, u64)> = self
            .conns
            .iter()
            .filter(|c| now.saturating_sub(c.last_heard) >= self.cfg.leave_grace_ms)
            .map(|c| (c.id, c.last_heard))
            .collect();
        for (id, last_heard) in silent {
            out.push(PartyOut::Close(id));
            self.drop_conn(last_heard, id, &mut out);
        }
        if self.maybe_migrate_leader(now) {
            self.broadcast_state(&mut out);
        }
        out
    }

    // -----------------------------------------------------------------------------------------
    // Internal helpers

    fn conn_index(&self, id: ConnId) -> Option<usize> {
        self.conns.binary_search_by_key(&id, |c| c.id).ok()
    }

    fn member_mut(&mut self, id: MemberId) -> Option<&mut MemberSlot> {
        self.members.iter_mut().find(|m| m.id == id)
    }

    /// Constant-time scan across all member slots (never short-circuits on a match).
    fn find_member_by_token(&self, token: &MemberToken) -> Option<usize> {
        let mut found = None;
        for (i, m) in self.members.iter().enumerate() {
            if bool::from(m.token.0.ct_eq(&token.0)) {
                found = Some(i);
            }
        }
        found
    }

    fn hello(
        &mut self,
        now: u64,
        from: ConnId,
        msg: PartyClientMsg,
        fresh: [u8; 16],
        out: &mut Vec<PartyOut>,
    ) {
        let PartyClientMsg::Hello {
            proto,
            code,
            token,
            secret,
            name,
        } = msg
        else {
            return;
        };
        let refuse = |out: &mut Vec<PartyOut>, err_code| {
            send_err(out, from, err_code);
            out.push(PartyOut::Close(from));
        };

        if proto != PARTY_PROTO_VERSION {
            return refuse(out, PartyErrorCode::VersionMismatch);
        }
        let Some(norm_code) = normalize_party_code(&code.0) else {
            return refuse(out, PartyErrorCode::PartyNotFound);
        };
        if norm_code != self.cfg.code {
            return refuse(out, PartyErrorCode::PartyNotFound);
        }
        if !valid_party_name(&name) {
            return refuse(out, PartyErrorCode::Malformed);
        }

        // If a secret was presented, verify it in constant time against this party's secret.
        let secret_valid = match &secret {
            Some(sec) => {
                if *sec != self.cfg.secret {
                    return refuse(out, PartyErrorCode::BadRevivalProof);
                }
                true
            }
            None => false,
        };

        // 1. Existing member token reclaim (constant-time scan across all slots).
        let member_id = if let Some(tok) = token {
            if let Some(idx) = self.find_member_by_token(&tok) {
                let old_conn = self.members[idx].conn;
                let id = self.members[idx].id;
                self.members[idx].conn = Some(from);
                self.members[idx].gone_since = None;
                self.members[idx].presence = Presence::InLab;
                self.members[idx].name = name;
                if let Some(old) = old_conn
                    && old != from
                    && let Some(ci) = self.conn_index(old)
                {
                    self.conns.remove(ci);
                    out.push(PartyOut::Close(old));
                }
                id
            } else if secret_valid {
                // Returning member after cold revival (old token invalidated, secret proves
                // membership; hub-spec §4.5).
                match self.allocate_member(from, name, fresh) {
                    Ok(id) => id,
                    Err(e) => return refuse(out, e),
                }
            } else {
                return refuse(out, PartyErrorCode::BadToken);
            }
        } else {
            // 2. Tokenless join: either secret-holding returner/reviver or open invite joiner.
            if !secret_valid && !self.open {
                return refuse(out, PartyErrorCode::PartyClosed);
            }
            match self.allocate_member(from, name, fresh) {
                Ok(id) => id,
                Err(e) => return refuse(out, e),
            }
        };

        let conn = Conn {
            id: from,
            member_id,
            last_heard: now,
            msg_bucket: Bucket::new(self.cfg.rate, now),
            presence_bucket: Bucket::new(self.cfg.presence_rate, now),
        };
        let pos = self.conns.partition_point(|c| c.id < from);
        self.conns.insert(pos, conn);

        if self.leader == MemberId(0) {
            self.leader = member_id;
        } else {
            self.maybe_migrate_leader(now);
        }

        let token = self
            .members
            .iter()
            .find(|m| m.id == member_id)
            .map(|m| m.token.clone())
            .expect("member was just inserted or reclaimed");

        out.push(PartyOut::Send(
            from,
            PartyServerMsg::Welcome {
                conn: from,
                member_id,
                token,
                secret: self.cfg.secret.clone(),
                state: self.state(),
            },
        ));
        self.broadcast_state_except(from, out);
    }

    fn allocate_member(
        &mut self,
        conn: ConnId,
        name: String,
        fresh: [u8; 16],
    ) -> Result<MemberId, PartyErrorCode> {
        if self.members.len() >= usize::from(self.cfg.max_members) {
            return Err(PartyErrorCode::PartyFull);
        }
        let id = MemberId(self.next_member_id);
        let Some(next) = self.next_member_id.checked_add(1) else {
            return Err(PartyErrorCode::PartyFull);
        };
        self.next_member_id = next;
        self.members.push(MemberSlot {
            id,
            name,
            token: MemberToken(fresh),
            presence: Presence::InLab,
            conn: Some(conn),
            gone_since: None,
        });
        Ok(id)
    }

    fn leave(&mut self, from: ConnId, member_id: MemberId, out: &mut Vec<PartyOut>) {
        if let Some(ci) = self.conn_index(from) {
            self.conns.remove(ci);
        }
        out.push(PartyOut::Close(from));
        self.members.retain(|m| m.id != member_id);
        if self.leader == member_id {
            self.leader = self.pick_next_leader();
        }
        self.broadcast_state(out);
    }

    fn drop_conn(&mut self, gone_at: u64, id: ConnId, out: &mut Vec<PartyOut>) {
        let Some(ci) = self.conn_index(id) else {
            return;
        };
        let member_id = self.conns.remove(ci).member_id;
        if let Some(m) = self.member_mut(member_id)
            && m.conn == Some(id)
        {
            m.conn = None;
            m.presence = Presence::Away;
            m.gone_since = Some(gone_at);
            self.broadcast_state(out);
        }
    }

    /// Migrates leadership to the longest-present online member once the current leader has been
    /// offline for at least `leave_grace_ms` (hub-spec §4.2).
    fn maybe_migrate_leader(&mut self, now: u64) -> bool {
        let leader_gone = match self.members.iter().find(|m| m.id == self.leader) {
            None => !self.members.is_empty(),
            Some(m) => {
                m.conn.is_none()
                    && m.gone_since
                        .is_some_and(|t| now.saturating_sub(t) >= self.cfg.leave_grace_ms)
            }
        };
        if !leader_gone {
            return false;
        }
        // Only migrate to an online member; if nobody is online yet, keep waiting.
        let Some(next) = self.members.iter().find(|m| m.conn.is_some()).map(|m| m.id) else {
            return false;
        };
        if next != self.leader {
            self.leader = next;
            true
        } else {
            false
        }
    }

    fn pick_next_leader(&self) -> MemberId {
        self.members
            .iter()
            .find(|m| m.conn.is_some())
            .or_else(|| self.members.first())
            .map_or(MemberId(0), |m| m.id)
    }

    fn kick(
        &mut self,
        from: ConnId,
        sender_id: MemberId,
        target: MemberId,
        fresh: [u8; 16],
        out: &mut Vec<PartyOut>,
    ) {
        if self.leader != sender_id {
            return send_err(out, from, PartyErrorCode::NotLeader);
        }
        if target == sender_id {
            return send_err(out, from, PartyErrorCode::CannotKickSelf);
        }
        let Some(idx) = self.members.iter().position(|m| m.id == target) else {
            return send_err(out, from, PartyErrorCode::Malformed);
        };
        let removed = self.members.remove(idx);
        if let Some(target_conn) = removed.conn {
            if let Some(ci) = self.conn_index(target_conn) {
                self.conns.remove(ci);
            }
            out.push(PartyOut::Send(target_conn, PartyServerMsg::Kicked));
            out.push(PartyOut::Close(target_conn));
        }

        // Rotate secret and party code so the kicked member cannot rejoin via old invite or revive
        // into the live party (hub-spec §4.2, §4.7).
        let old_code = self.cfg.code.clone();
        let new_secret = PartySecret(fresh);
        let new_code = derive_party_code(&new_secret);
        self.cfg.secret = new_secret.clone();
        self.cfg.code = new_code.clone();

        out.push(PartyOut::CodeRotated {
            old_code,
            new_code: new_code.clone(),
        });
        let rotated = PartyServerMsg::CodeRotated {
            code: new_code,
            secret: new_secret,
        };
        for c in &self.conns {
            out.push(PartyOut::Send(c.id, rotated.clone()));
        }
        self.broadcast_state(out);
    }

    fn announce_activity(
        &mut self,
        from: ConnId,
        member_id: MemberId,
        kind: ActivityKind,
        room: RoomCode,
        replacing: Option<RoomCode>,
        out: &mut Vec<PartyOut>,
    ) {
        if kind == ActivityKind::Game && !self.members_can_launch && self.leader != member_id {
            return send_err(out, from, PartyErrorCode::NotLeader);
        }
        let Some(room) = normalize_activity_room_code(&room.0) else {
            return send_err(out, from, PartyErrorCode::Malformed);
        };
        let replacing = match replacing {
            Some(raw) => match normalize_activity_room_code(&raw.0) {
                Some(norm) => Some(norm),
                None => return send_err(out, from, PartyErrorCode::Malformed),
            },
            None => None,
        };

        let slot = match kind {
            ActivityKind::Lab => &mut self.lab,
            ActivityKind::Practice => &mut self.practice,
            ActivityKind::Game => &mut self.game,
        };

        let accepted = match slot {
            None => {
                *slot = Some(room.clone());
                true
            }
            Some(existing) if replacing.as_ref() == Some(existing) => {
                *slot = Some(room.clone());
                true
            }
            Some(existing) if *existing == room => true,
            Some(_) => false,
        };
        let canonical = slot.clone().expect("activity slot set");
        out.push(PartyOut::Send(
            from,
            PartyServerMsg::ActivityResolved {
                kind,
                room: canonical,
                accepted,
            },
        ));
        if accepted {
            self.broadcast_state(out);
        }
    }

    fn clear_activity(
        &mut self,
        from: ConnId,
        member_id: MemberId,
        kind: ActivityKind,
        room: RoomCode,
        out: &mut Vec<PartyOut>,
    ) {
        if kind == ActivityKind::Game && !self.members_can_launch && self.leader != member_id {
            return send_err(out, from, PartyErrorCode::NotLeader);
        }
        let Some(room) = normalize_activity_room_code(&room.0) else {
            return send_err(out, from, PartyErrorCode::Malformed);
        };
        let slot = match kind {
            ActivityKind::Lab => &mut self.lab,
            ActivityKind::Practice => &mut self.practice,
            ActivityKind::Game => &mut self.game,
        };
        if slot.as_ref() == Some(&room) {
            *slot = None;
            self.broadcast_state(out);
        }
    }

    fn broadcast_state(&self, out: &mut Vec<PartyOut>) {
        let msg = PartyServerMsg::State(self.state());
        for c in &self.conns {
            out.push(PartyOut::Send(c.id, msg.clone()));
        }
    }

    fn broadcast_state_except(&self, except: ConnId, out: &mut Vec<PartyOut>) {
        let msg = PartyServerMsg::State(self.state());
        for c in &self.conns {
            if c.id != except {
                out.push(PartyOut::Send(c.id, msg.clone()));
            }
        }
    }
}

fn send_err(out: &mut Vec<PartyOut>, to: ConnId, code: PartyErrorCode) {
    out.push(PartyOut::Send(to, PartyServerMsg::Error { code }));
}

// ---------------------------------------------------------------------------------------------
// Unit & security tests

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh(n: u8) -> [u8; 16] {
        let mut b = [0u8; 16];
        for (i, slot) in b.iter_mut().enumerate() {
            *slot = n.wrapping_mul(31).wrapping_add(i as u8);
        }
        b
    }

    fn new_party(seed: u8) -> PartyCore {
        PartyCore::new(PartyConfig::from_secret(PartySecret(fresh(seed))))
    }

    fn hello(code: &PartyCode, name: &str) -> PartyClientMsg {
        PartyClientMsg::Hello {
            proto: PARTY_PROTO_VERSION,
            code: code.clone(),
            token: None,
            secret: None,
            name: name.into(),
        }
    }

    fn extract_welcome(
        outs: &[PartyOut],
        conn: ConnId,
    ) -> (MemberId, MemberToken, PartySecret, PartyState) {
        outs.iter()
            .find_map(|o| match o {
                PartyOut::Send(
                    c,
                    PartyServerMsg::Welcome {
                        member_id,
                        token,
                        secret,
                        state,
                        ..
                    },
                ) if *c == conn => Some((*member_id, token.clone(), secret.clone(), state.clone())),
                _ => None,
            })
            .expect("expected Welcome")
    }

    #[test]
    fn secret_derives_deterministic_crockford_code_and_verifies() {
        let sec = PartySecret(fresh(1));
        let code = derive_party_code(&sec);
        assert_eq!(code.0.len(), PARTY_CODE_LEN);
        assert_eq!(normalize_party_code(&code.0), Some(code.clone()));
        assert!(verify_party_secret(&code, &sec));

        // Wrong secret fails verification.
        let wrong = PartySecret(fresh(2));
        assert!(!verify_party_secret(&code, &wrong));

        // Revival MAC verifies only for matching secret + code.
        let proof = compute_revival_proof(&sec, &code);
        assert!(verify_revival_proof(&sec, &code, &proof));
        assert!(!verify_revival_proof(&wrong, &code, &proof));
        let other_code = derive_party_code(&wrong);
        assert!(!verify_revival_proof(&sec, &other_code, &proof));

        // Debug redaction: raw secret/token/proof bytes never appear in debug output.
        let sec_hex = sec.to_hex();
        assert!(!format!("{sec:?}").contains(&sec_hex[..8]));
        assert!(format!("{sec:?}").contains("REDACTED"));
        let tok = MemberToken(fresh(3));
        assert!(format!("{tok:?}").contains("REDACTED"));
        assert!(format!("{proof:?}").contains("REDACTED"));
    }

    #[test]
    fn hex_round_trips_for_secret_token_and_proof() {
        let s = PartySecret(fresh(9));
        assert_eq!(PartySecret::from_hex(&s.to_hex()), Some(s.clone()));
        assert_eq!(
            PartySecret::from_hex(&format!(" {} ", s.to_hex().to_uppercase())),
            Some(s)
        );
        assert_eq!(PartySecret::from_hex("short"), None);

        let t = MemberToken(fresh(10));
        assert_eq!(MemberToken::from_hex(&t.to_hex()), Some(t));
        assert_eq!(MemberToken::from_hex(&"z".repeat(32)), None);

        let p = compute_revival_proof(
            &PartySecret(fresh(1)),
            &derive_party_code(&PartySecret(fresh(1))),
        );
        assert_eq!(RevivalProof::from_hex(&p.to_hex()), Some(p));
        assert_eq!(RevivalProof::from_hex("00"), None);
    }

    #[test]
    fn name_and_code_validation_blocks_control_bidi_and_oversized_inputs() {
        assert!(valid_party_name("Ada"));
        assert!(valid_party_name("Artificer 42"));
        assert!(valid_party_name("🔥✨"));
        assert!(!valid_party_name(""));
        assert!(!valid_party_name("   "));
        assert!(!valid_party_name("12345678901234567")); // 17 chars
        assert!(!valid_party_name("bad\nname"));
        assert!(!valid_party_name("bad\0name"));
        assert!(!valid_party_name("spoof\u{202E}txt")); // BiDi RLO

        assert_eq!(
            normalize_party_code(" abciol2345 "),
            Some(PartyCode("ABC1012345".into()))
        );
        assert_eq!(normalize_party_code("SHORT"), None);
        assert_eq!(normalize_party_code("123456789U"), None); // U not Crockford
    }

    #[test]
    fn join_rejoin_and_member_cap_eight() {
        let mut p = new_party(1);
        let code = p.code().clone();
        let mut tokens = Vec::new();
        for i in 1..=8u8 {
            let outs = p.handle(
                100,
                ConnId(u16::from(i)),
                hello(&code, &format!("P{i}")),
                fresh(i + 10),
            );
            let (id, tok, sec, st) = extract_welcome(&outs, ConnId(u16::from(i)));
            assert_eq!(id, MemberId(u16::from(i)));
            assert_eq!(&sec, p.secret());
            assert_eq!(st.members.len(), usize::from(i));
            tokens.push(tok);
        }
        assert_eq!(p.state().leader, MemberId(1));

        // 9th member refused with PartyFull and closed.
        let outs = p.handle(200, ConnId(9), hello(&code, "P9"), fresh(99));
        assert!(outs.contains(&PartyOut::Send(
            ConnId(9),
            PartyServerMsg::Error {
                code: PartyErrorCode::PartyFull,
            }
        )));
        assert!(outs.contains(&PartyOut::Close(ConnId(9))));

        // Existing member reconnects with their token on a new ConnId -> old conn closed, slot kept.
        let outs = p.handle(
            300,
            ConnId(20),
            PartyClientMsg::Hello {
                proto: PARTY_PROTO_VERSION,
                code: code.clone(),
                token: Some(tokens[1].clone()),
                secret: None,
                name: "P2-renamed".into(),
            },
            fresh(50),
        );
        let (id, tok, _, st) = extract_welcome(&outs, ConnId(20));
        assert_eq!(id, MemberId(2));
        assert_eq!(tok, tokens[1]);
        assert!(outs.contains(&PartyOut::Close(ConnId(2))));
        assert_eq!(st.members[1].name, "P2-renamed");
        assert_eq!(st.members.len(), 8);
    }

    #[test]
    fn kick_invalidates_token_and_rotates_code_and_secret() {
        let mut p = new_party(1);
        let old_code = p.code().clone();
        let old_secret = p.secret().clone();

        let o1 = p.handle(0, ConnId(1), hello(&old_code, "Leader"), fresh(11));
        let (m1, _t1, _, _) = extract_welcome(&o1, ConnId(1));
        let o2 = p.handle(10, ConnId(2), hello(&old_code, "Target"), fresh(12));
        let (m2, t2, _, _) = extract_welcome(&o2, ConnId(2));
        let o3 = p.handle(20, ConnId(3), hello(&old_code, "Friend"), fresh(13));
        let (_m3, _t3, _, _) = extract_welcome(&o3, ConnId(3));

        // Non-leader cannot kick.
        let denied = p.handle(30, ConnId(3), PartyClientMsg::Kick(m2), fresh(40));
        assert_eq!(
            denied,
            vec![PartyOut::Send(
                ConnId(3),
                PartyServerMsg::Error {
                    code: PartyErrorCode::NotLeader,
                }
            )]
        );
        // Leader cannot kick self.
        let self_kick = p.handle(35, ConnId(1), PartyClientMsg::Kick(m1), fresh(41));
        assert_eq!(
            self_kick,
            vec![PartyOut::Send(
                ConnId(1),
                PartyServerMsg::Error {
                    code: PartyErrorCode::CannotKickSelf,
                }
            )]
        );

        // Leader kicks Target.
        let outs = p.handle(50, ConnId(1), PartyClientMsg::Kick(m2), fresh(77));
        let new_code = p.code().clone();
        let new_secret = p.secret().clone();
        assert_ne!(new_code, old_code);
        assert_ne!(new_secret, old_secret);
        assert!(verify_party_secret(&new_code, &new_secret));

        // Target got Kicked + Close, and NEVER received CodeRotated!
        assert!(outs.contains(&PartyOut::Send(ConnId(2), PartyServerMsg::Kicked)));
        assert!(outs.contains(&PartyOut::Close(ConnId(2))));
        assert!(!outs.iter().any(|o| matches!(
            o,
            PartyOut::Send(ConnId(2), PartyServerMsg::CodeRotated { .. })
        )));

        // Remaining members (1 and 3) got CodeRotated with new credentials.
        for c in [ConnId(1), ConnId(3)] {
            assert!(outs.contains(&PartyOut::Send(
                c,
                PartyServerMsg::CodeRotated {
                    code: new_code.clone(),
                    secret: new_secret.clone(),
                }
            )));
        }
        assert!(outs.contains(&PartyOut::CodeRotated {
            old_code: old_code.clone(),
            new_code: new_code.clone(),
        }));

        // Kicked member cannot rejoin with old code.
        let retry_old = p.handle(60, ConnId(4), hello(&old_code, "Target"), fresh(80));
        assert!(retry_old.contains(&PartyOut::Send(
            ConnId(4),
            PartyServerMsg::Error {
                code: PartyErrorCode::PartyNotFound,
            }
        )));

        // Kicked member cannot rejoin even with new code + old token or old secret.
        let retry_tok = p.handle(
            70,
            ConnId(5),
            PartyClientMsg::Hello {
                proto: PARTY_PROTO_VERSION,
                code: new_code.clone(),
                token: Some(t2),
                secret: None,
                name: "Target".into(),
            },
            fresh(81),
        );
        assert!(retry_tok.contains(&PartyOut::Send(
            ConnId(5),
            PartyServerMsg::Error {
                code: PartyErrorCode::BadToken,
            }
        )));
        let retry_sec = p.handle(
            80,
            ConnId(6),
            PartyClientMsg::Hello {
                proto: PARTY_PROTO_VERSION,
                code: new_code,
                token: None,
                secret: Some(old_secret),
                name: "Target".into(),
            },
            fresh(82),
        );
        assert!(retry_sec.contains(&PartyOut::Send(
            ConnId(6),
            PartyServerMsg::Error {
                code: PartyErrorCode::BadRevivalProof,
            }
        )));
    }

    #[test]
    fn leader_migrates_after_leave_grace_or_voluntary_leave() {
        let mut p = new_party(2);
        let code = p.code().clone();
        p.handle(0, ConnId(1), hello(&code, "A"), fresh(1));
        p.handle(10, ConnId(2), hello(&code, "B"), fresh(2));
        p.handle(20, ConnId(3), hello(&code, "C"), fresh(3));
        assert_eq!(p.state().leader, MemberId(1));

        // Leader socket closes at t=100 -> Away, still leader during grace.
        p.closed(100, ConnId(1));
        assert!(!p.state().members[0].online);
        assert_eq!(p.state().members[0].presence, Presence::Away);
        assert_eq!(p.state().leader, MemberId(1));

        // Keep B and C alive while grace ticks.
        p.handle(5_000, ConnId(2), PartyClientMsg::Ping, fresh(4));
        p.handle(5_000, ConnId(3), PartyClientMsg::Ping, fresh(5));
        p.tick(9_999);
        assert_eq!(p.state().leader, MemberId(1));

        // At t=10_100 (10_000 ms elapsed since close), B (longest-present online) becomes leader.
        p.handle(10_000, ConnId(2), PartyClientMsg::Ping, fresh(6));
        p.handle(10_000, ConnId(3), PartyClientMsg::Ping, fresh(7));
        let outs = p.tick(10_100);
        assert_eq!(p.state().leader, MemberId(2));
        assert!(
            outs.iter()
                .any(|o| matches!(o, PartyOut::Send(_, PartyServerMsg::State(_))))
        );

        // Voluntary leave by B immediately promotes C.
        p.handle(10_200, ConnId(2), PartyClientMsg::Leave, fresh(8));
        assert_eq!(p.state().leader, MemberId(3));
    }

    #[test]
    fn closed_party_blocks_new_joiners_but_admits_token_or_secret_holders() {
        let mut p = new_party(3);
        let code = p.code().clone();
        let secret = p.secret().clone();
        p.handle(0, ConnId(1), hello(&code, "Host"), fresh(1));
        p.handle(10, ConnId(1), PartyClientMsg::SetOpen(false), fresh(2));
        assert!(!p.state().open);

        // Stranger without token/secret refused with PartyClosed.
        let outs = p.handle(20, ConnId(2), hello(&code, "Stranger"), fresh(3));
        assert!(outs.contains(&PartyOut::Send(
            ConnId(2),
            PartyServerMsg::Error {
                code: PartyErrorCode::PartyClosed,
            }
        )));

        // Returning member with stale token + valid PartySecret (revival scenario) is admitted.
        let outs = p.handle(
            30,
            ConnId(3),
            PartyClientMsg::Hello {
                proto: PARTY_PROTO_VERSION,
                code: code.clone(),
                token: Some(MemberToken(fresh(99))),
                secret: Some(secret),
                name: "Returner".into(),
            },
            fresh(4),
        );
        let (id, _, _, st) = extract_welcome(&outs, ConnId(3));
        assert_eq!(id, MemberId(2));
        assert_eq!(st.members.len(), 2);
    }

    #[test]
    fn presence_is_rate_limited_and_rejects_client_away() {
        let mut p = new_party(4);
        let code = p.code().clone();
        p.handle(0, ConnId(1), hello(&code, "Ada"), fresh(1));

        // Client cannot spoof Away.
        let bad = p.handle(
            10,
            ConnId(1),
            PartyClientMsg::SetPresence(Presence::Away),
            fresh(2),
        );
        assert_eq!(
            bad,
            vec![PartyOut::Send(
                ConnId(1),
                PartyServerMsg::Error {
                    code: PartyErrorCode::Malformed,
                }
            )]
        );
        // Invalid station id rejected.
        let bad_st = p.handle(
            15,
            ConnId(1),
            PartyClientMsg::SetPresence(Presence::AtStation(9)),
            fresh(2),
        );
        assert_eq!(
            bad_st,
            vec![PartyOut::Send(
                ConnId(1),
                PartyServerMsg::Error {
                    code: PartyErrorCode::Malformed,
                }
            )]
        );

        // Burst of 2 succeeds at t=100, 3rd immediately rate-limited.
        let o1 = p.handle(
            100,
            ConnId(1),
            PartyClientMsg::SetPresence(Presence::InPractice),
            fresh(3),
        );
        assert!(
            o1.iter()
                .any(|o| matches!(o, PartyOut::Send(_, PartyServerMsg::State(_))))
        );
        let o2 = p.handle(
            100,
            ConnId(1),
            PartyClientMsg::SetPresence(Presence::AtStation(1)),
            fresh(4),
        );
        assert!(
            o2.iter()
                .any(|o| matches!(o, PartyOut::Send(_, PartyServerMsg::State(_))))
        );
        let o3 = p.handle(
            100,
            ConnId(1),
            PartyClientMsg::SetPresence(Presence::InMatch),
            fresh(5),
        );
        assert_eq!(
            o3,
            vec![PartyOut::Send(
                ConnId(1),
                PartyServerMsg::Error {
                    code: PartyErrorCode::RateLimited,
                }
            )]
        );
        // State stayed at AtStation(1).
        assert_eq!(p.state().members[0].presence, Presence::AtStation(1));

        // 500 ms later (2/sec refill = 1 token), next update succeeds.
        let o4 = p.handle(
            600,
            ConnId(1),
            PartyClientMsg::SetPresence(Presence::InMatch),
            fresh(6),
        );
        assert!(
            o4.iter()
                .any(|o| matches!(o, PartyOut::Send(_, PartyServerMsg::State(_))))
        );
        assert_eq!(p.state().members[0].presence, Presence::InMatch);
    }

    #[test]
    fn activity_announcements_resolve_races_and_respect_launch_permission() {
        let mut p = new_party(5);
        let code = p.code().clone();
        p.handle(0, ConnId(1), hello(&code, "Leader"), fresh(1));
        p.handle(10, ConnId(2), hello(&code, "Guest"), fresh(2));

        // Race: Leader and Guest both announce a Lab room. First wins; second gets the stored code.
        let o1 = p.handle(
            20,
            ConnId(1),
            PartyClientMsg::AnnounceActivity {
                kind: ActivityKind::Lab,
                room: RoomCode("aaa234".into()),
                replacing: None,
            },
            fresh(3),
        );
        assert!(o1.contains(&PartyOut::Send(
            ConnId(1),
            PartyServerMsg::ActivityResolved {
                kind: ActivityKind::Lab,
                room: RoomCode("AAA234".into()),
                accepted: true,
            }
        )));
        let o2 = p.handle(
            25,
            ConnId(2),
            PartyClientMsg::AnnounceActivity {
                kind: ActivityKind::Lab,
                room: RoomCode("BBB345".into()),
                replacing: None,
            },
            fresh(4),
        );
        assert!(o2.contains(&PartyOut::Send(
            ConnId(2),
            PartyServerMsg::ActivityResolved {
                kind: ActivityKind::Lab,
                room: RoomCode("AAA234".into()),
                accepted: false,
            }
        )));

        // CAS replacement of stale AAA234 -> CCC456 succeeds once; second racing replacer loses.
        let o3 = p.handle(
            30,
            ConnId(2),
            PartyClientMsg::AnnounceActivity {
                kind: ActivityKind::Lab,
                room: RoomCode("CCC456".into()),
                replacing: Some(RoomCode("AAA234".into())),
            },
            fresh(5),
        );
        assert!(o3.contains(&PartyOut::Send(
            ConnId(2),
            PartyServerMsg::ActivityResolved {
                kind: ActivityKind::Lab,
                room: RoomCode("CCC456".into()),
                accepted: true,
            }
        )));
        let o4 = p.handle(
            35,
            ConnId(1),
            PartyClientMsg::AnnounceActivity {
                kind: ActivityKind::Lab,
                room: RoomCode("DDD567".into()),
                replacing: Some(RoomCode("AAA234".into())),
            },
            fresh(6),
        );
        assert!(o4.contains(&PartyOut::Send(
            ConnId(1),
            PartyServerMsg::ActivityResolved {
                kind: ActivityKind::Lab,
                room: RoomCode("CCC456".into()),
                accepted: false,
            }
        )));

        // Leader forbids non-leaders from launching Games.
        p.handle(
            40,
            ConnId(1),
            PartyClientMsg::SetMembersCanLaunch(false),
            fresh(7),
        );
        let denied = p.handle(
            50,
            ConnId(2),
            PartyClientMsg::AnnounceActivity {
                kind: ActivityKind::Game,
                room: RoomCode("EEE678".into()),
                replacing: None,
            },
            fresh(8),
        );
        assert_eq!(
            denied,
            vec![PartyOut::Send(
                ConnId(2),
                PartyServerMsg::Error {
                    code: PartyErrorCode::NotLeader,
                }
            )]
        );
        // Leader can still announce Game.
        let ok = p.handle(
            55,
            ConnId(1),
            PartyClientMsg::AnnounceActivity {
                kind: ActivityKind::Game,
                room: RoomCode("EEE678".into()),
                replacing: None,
            },
            fresh(9),
        );
        assert!(ok.contains(&PartyOut::Send(
            ConnId(1),
            PartyServerMsg::ActivityResolved {
                kind: ActivityKind::Game,
                room: RoomCode("EEE678".into()),
                accepted: true,
            }
        )));
    }

    #[test]
    fn handoff_export_import_round_trip_and_rejects_tampering() {
        let mut p = new_party(6);
        let code = p.code().clone();
        let o1 = p.handle(0, ConnId(1), hello(&code, "Ada"), fresh(1));
        let (_, t1, sec, _) = extract_welcome(&o1, ConnId(1));
        let o2 = p.handle(10, ConnId(2), hello(&code, "Bo"), fresh(2));
        let (_, t2, _, _) = extract_welcome(&o2, ConnId(2));
        p.handle(
            20,
            ConnId(1),
            PartyClientMsg::AnnounceActivity {
                kind: ActivityKind::Practice,
                room: RoomCode("PRC234".into()),
                replacing: None,
            },
            fresh(3),
        );
        p.handle(25, ConnId(1), PartyClientMsg::SetOpen(false), fresh(4));

        let bytes = p.export(100);
        let mut imported = PartyCore::import(
            PartyConfig::new(code.clone(), PartySecret([0; 16])),
            &bytes,
            500,
        )
        .expect("import succeeds");
        assert_eq!(imported.code(), &code);
        assert_eq!(imported.secret(), &sec);
        assert_eq!(imported.state().practice, Some(RoomCode("PRC234".into())));
        assert!(!imported.state().open);
        assert_eq!(imported.online_count(), 0);
        assert_eq!(imported.member_count(), 2);

        // Both members reclaim their exact slots using their original tokens.
        let r1 = imported.handle(
            510,
            ConnId(10),
            PartyClientMsg::Hello {
                proto: PARTY_PROTO_VERSION,
                code: code.clone(),
                token: Some(t1),
                secret: None,
                name: "Ada".into(),
            },
            fresh(5),
        );
        assert_eq!(extract_welcome(&r1, ConnId(10)).0, MemberId(1));
        let r2 = imported.handle(
            520,
            ConnId(11),
            PartyClientMsg::Hello {
                proto: PARTY_PROTO_VERSION,
                code: code.clone(),
                token: Some(t2),
                secret: None,
                name: "Bo".into(),
            },
            fresh(6),
        );
        assert_eq!(extract_welcome(&r2, ConnId(11)).0, MemberId(2));

        // Version mismatch rejected.
        let mut bad_ver = bytes.clone();
        bad_ver[6..8].copy_from_slice(&(PARTY_PROTO_VERSION + 1).to_le_bytes());
        assert_eq!(
            PartyCore::import(PartyConfig::new(code.clone(), sec.clone()), &bad_ver, 500)
                .unwrap_err(),
            ImportError::VersionMismatch
        );
        // Wrong code rejected.
        let other = derive_party_code(&PartySecret(fresh(99)));
        assert_eq!(
            PartyCore::import(PartyConfig::new(other, sec), &bytes, 500).unwrap_err(),
            ImportError::Malformed
        );
        // Truncated/corrupt bytes never panic.
        for len in 0..bytes.len() {
            let _ = PartyCore::import(
                PartyConfig::new(code.clone(), PartySecret([0; 16])),
                &bytes[..len],
                500,
            );
        }
    }

    #[test]
    fn max_size_welcome_fits_well_under_4kib_cap() {
        let mut p = new_party(7);
        let code = p.code().clone();
        // 16 4-byte emoji chars = 64 bytes (maximum allowed name size) × 8 members.
        let max_name = "🔥".repeat(16);
        assert_eq!(max_name.len(), PARTY_MAX_NAME_BYTES);
        assert!(valid_party_name(&max_name));
        for i in 1..=8u8 {
            p.handle(0, ConnId(u16::from(i)), hello(&code, &max_name), fresh(i));
        }
        for (kind, r) in [
            (ActivityKind::Lab, "AAA234"),
            (ActivityKind::Practice, "BBB345"),
            (ActivityKind::Game, "CCC456"),
        ] {
            p.handle(
                10,
                ConnId(1),
                PartyClientMsg::AnnounceActivity {
                    kind,
                    room: RoomCode(r.into()),
                    replacing: None,
                },
                fresh(20),
            );
        }
        let welcome = PartyServerMsg::Welcome {
            conn: ConnId(8),
            member_id: MemberId(8),
            token: MemberToken(fresh(99)),
            secret: p.secret().clone(),
            state: p.state(),
        };
        let encoded = encode(&welcome);
        assert!(
            encoded.len() < PARTY_MAX_MSG as usize / 2,
            "Welcome size {} too close to cap",
            encoded.len()
        );
    }

    #[test]
    fn fuzz_arbitrary_and_oversized_frames_never_panic() {
        let mut p = new_party(8);
        let code = p.code().clone();
        p.handle(0, ConnId(1), hello(&code, "Host"), fresh(1));

        // Oversized frame -> TooLarge + Close.
        let big = vec![0u8; PARTY_MAX_MSG as usize + 1];
        let outs = p.handle_bytes(10, ConnId(2), &big, fresh(2));
        assert!(outs.contains(&PartyOut::Send(
            ConnId(2),
            PartyServerMsg::Error {
                code: PartyErrorCode::TooLarge,
            }
        )));
        assert!(outs.contains(&PartyOut::Close(ConnId(2))));

        // Deterministic pseudo-random frame fuzz (2000 inputs across valid & invalid tags).
        let mut rng = 0x9e37_79b9_7f4a_7c15u64;
        let mut next_u64 = || {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng
        };
        for i in 0..2000u64 {
            let len = (next_u64() % 128) as usize;
            let mut buf = Vec::with_capacity(len);
            for _ in 0..len {
                buf.push((next_u64() & 0xff) as u8);
            }
            let cid = ConnId(((i % 16) + 10) as u16);
            let _ = p.handle_bytes(100 + i, cid, &buf, fresh((i & 0xff) as u8));
        }
        // Party remains completely intact for the legitimate host.
        let pong = p.handle(5000, ConnId(1), PartyClientMsg::Ping, fresh(9));
        assert_eq!(pong, vec![PartyOut::Send(ConnId(1), PartyServerMsg::Pong)]);
    }
}
