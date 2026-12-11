//! Copy-paste WebRTC signaling codes (tech §4.6): one invite per guest (the host's SDP offer)
//! and one answer back, each a single paste-friendly line.
//!
//! ICE is gathered fully before a code is made (non-trickle), so one code carries everything.
//! Instead of deflating the whole SDP, a code keeps only what a data-channel-only session needs
//! (ICE credentials, DTLS fingerprint and role, SCTP parameters, UDP candidates) packed as
//! bytes, and [`SdpCore::to_sdp`] rebuilds a minimal SDP from it. That is smaller than deflated
//! SDP (a LAN invite is about 170 characters) and needs no compression dependency.
//!
//! Text form: `bsp1-invite-<base64url>` or `bsp1-answer-<base64url>`. Decoding ignores
//! whitespace and anything before `bsp1-` (a code pasted inside a link or a chat line), and a
//! checksum catches truncated pastes. Pure and target-independent, so it is tested natively.

use std::fmt::Write as _;
use std::net::{Ipv4Addr, Ipv6Addr};

const VERSION: u8 = 1;
const INVITE_PREFIX: &str = "bsp1-invite-";
const ANSWER_PREFIX: &str = "bsp1-answer-";
/// Candidates kept per code (bounds the code and the parse).
pub const MAX_CANDIDATES: usize = 12;
/// Longest code text accepted by [`Signal::decode`].
const MAX_CODE_LEN: usize = 4096;
/// Longest string field (ICE credentials are at most 256 characters, RFC 8839).
const MAX_STR: usize = 255;

/// Which half of the handshake a code is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignalKind {
    /// Host → guest: the SDP offer (`modal.p2p_host` `readout.p2p.invite_link`).
    Invite,
    /// Guest → host: the SDP answer (`modal.p2p_join` `readout.p2p.answer_code`).
    Answer,
}

/// Why a code was rejected. Maps to `err.p2p.invalid_invite` / `err.p2p.invalid_answer`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CodeError {
    /// Not a code of the expected kind (wrong prefix, bad base64, truncated, bad checksum).
    Malformed,
    /// A well-formed code this build cannot use (newer version, unknown field values).
    Unsupported,
    /// The browser's SDP lacks something a data channel needs (text for logs).
    Sdp(&'static str),
}

/// DTLS role (`a=setup`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setup {
    ActPass,
    Active,
    Passive,
}

/// ICE candidate type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CandKind {
    Host,
    Srflx,
    Prflx,
    Relay,
}

/// A candidate address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Addr {
    V4(Ipv4Addr),
    V6(Ipv6Addr),
    /// Chrome's obfuscated host address `<uuid>.local`, packed as the UUID's 16 bytes.
    Mdns([u8; 16]),
    /// Any other host name.
    Name(String),
}

/// One UDP, component-1 ICE candidate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub kind: CandKind,
    pub addr: Addr,
    pub port: u16,
}

/// The parts of a data-channel SDP that are not boilerplate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SdpCore {
    pub mid: String,
    pub ufrag: String,
    pub pwd: String,
    /// `sha-256` DTLS certificate fingerprint.
    pub fingerprint: [u8; 32],
    pub setup: Setup,
    pub sctp_port: u16,
    /// `a=max-message-size`; 0 when absent.
    pub max_message_size: u32,
    pub candidates: Vec<Candidate>,
}

/// A whole code: kind, the invite number it belongs to, the room (invites only), the SDP.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signal {
    pub kind: SignalKind,
    /// The host's invite number; an answer echoes it so the host finds the pending connection.
    pub id: u16,
    /// The P2P room's code (invites; empty in answers): the guest's `Hello` must name it.
    pub room: String,
    pub sdp: SdpCore,
}

// ---------------------------------------------------------------------------------------------
// SDP

impl SdpCore {
    /// Extracts the essentials from a browser's local description (gathering complete).
    pub fn from_sdp(sdp: &str) -> Result<SdpCore, CodeError> {
        let mut mid = None;
        let mut ufrag = None;
        let mut pwd = None;
        let mut fingerprint = None;
        let mut setup = None;
        let mut sctp_port = None;
        let mut max_message_size = 0;
        let mut candidates = Vec::new();
        let mut application = false;
        for line in sdp.lines().map(str::trim) {
            if line.starts_with("m=") {
                // One data-channel m-section is all we make; anything else is not ours.
                if application || !line.starts_with("m=application ") {
                    return Err(CodeError::Sdp("unexpected m-section"));
                }
                application = true;
                continue;
            }
            let Some(attr) = line.strip_prefix("a=") else {
                continue;
            };
            let (name, value) = attr.split_once(':').unwrap_or((attr, ""));
            match name {
                "mid" => mid = Some(value.to_string()),
                "ice-ufrag" => ufrag = Some(value.to_string()),
                "ice-pwd" => pwd = Some(value.to_string()),
                "fingerprint" => {
                    let Some(hex) = value.strip_prefix("sha-256 ") else {
                        continue;
                    };
                    fingerprint = Some(parse_fingerprint(hex)?);
                }
                "setup" => {
                    setup = Some(match value {
                        "actpass" => Setup::ActPass,
                        "active" => Setup::Active,
                        "passive" => Setup::Passive,
                        _ => return Err(CodeError::Sdp("bad a=setup")),
                    })
                }
                "sctp-port" => {
                    sctp_port = Some(value.parse().map_err(|_| CodeError::Sdp("bad sctp-port"))?)
                }
                "max-message-size" => max_message_size = value.parse().unwrap_or(0),
                "candidate" => {
                    if candidates.len() < MAX_CANDIDATES
                        && let Some(c) = parse_candidate(value)
                    {
                        candidates.push(c);
                    }
                }
                _ => {}
            }
        }
        let core = SdpCore {
            mid: mid.ok_or(CodeError::Sdp("no a=mid"))?,
            ufrag: ufrag.ok_or(CodeError::Sdp("no ice-ufrag"))?,
            pwd: pwd.ok_or(CodeError::Sdp("no ice-pwd"))?,
            fingerprint: fingerprint.ok_or(CodeError::Sdp("no sha-256 fingerprint"))?,
            setup: setup.ok_or(CodeError::Sdp("no a=setup"))?,
            sctp_port: sctp_port.ok_or(CodeError::Sdp("no sctp-port"))?,
            max_message_size,
            candidates,
        };
        if [&core.mid, &core.ufrag, &core.pwd]
            .iter()
            .any(|s| s.len() > MAX_STR || !is_token(s))
        {
            return Err(CodeError::Sdp("bad ICE credentials or mid"));
        }
        Ok(core)
    }

    /// A minimal SDP for `setRemoteDescription`.
    pub fn to_sdp(&self, session_id: u64) -> String {
        let mut s = String::new();
        let _ = write!(
            s,
            "v=0\r\no=- {session_id} 2 IN IP4 127.0.0.1\r\ns=-\r\nt=0 0\r\n\
             a=group:BUNDLE {mid}\r\n\
             m=application 9 UDP/DTLS/SCTP webrtc-datachannel\r\nc=IN IP4 0.0.0.0\r\n",
            mid = self.mid
        );
        for (i, c) in self.candidates.iter().enumerate() {
            let (typ, pref) = match c.kind {
                CandKind::Host => ("host", 126u32),
                CandKind::Prflx => ("prflx", 110),
                CandKind::Srflx => ("srflx", 100),
                CandKind::Relay => ("relay", 0),
            };
            // RFC 8445 §5.1.2.1, local preference falling with the original order.
            let local = 65_535 - u32::try_from(i).unwrap_or(0);
            let priority = (pref << 24) | (local << 8) | 255;
            let addr = match &c.addr {
                Addr::V4(a) => a.to_string(),
                Addr::V6(a) => a.to_string(),
                Addr::Mdns(u) => format!("{}.local", format_uuid(u)),
                Addr::Name(n) => n.clone(),
            };
            let _ = write!(
                s,
                "a=candidate:{f} 1 udp {priority} {addr} {port} typ {typ}",
                f = i + 1,
                port = c.port
            );
            if c.kind != CandKind::Host {
                s.push_str(" raddr 0.0.0.0 rport 0");
            }
            s.push_str("\r\n");
        }
        s.push_str("a=end-of-candidates\r\n");
        let fp: Vec<String> = self
            .fingerprint
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect();
        let setup = match self.setup {
            Setup::ActPass => "actpass",
            Setup::Active => "active",
            Setup::Passive => "passive",
        };
        let _ = write!(
            s,
            "a=ice-ufrag:{}\r\na=ice-pwd:{}\r\na=fingerprint:sha-256 {}\r\na=setup:{setup}\r\n\
             a=mid:{}\r\na=sctp-port:{}\r\n",
            self.ufrag,
            self.pwd,
            fp.join(":"),
            self.mid,
            self.sctp_port
        );
        if self.max_message_size != 0 {
            let _ = write!(s, "a=max-message-size:{}\r\n", self.max_message_size);
        }
        s
    }
}

/// ICE-char / token characters only, so a rebuilt SDP line cannot be split or extended.
fn is_token(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+/-_.=#$%&'*!~^`{|}".contains(&b))
}

fn parse_fingerprint(hex: &str) -> Result<[u8; 32], CodeError> {
    let mut out = [0u8; 32];
    let mut n = 0;
    for part in hex.trim().split(':') {
        let b = u8::from_str_radix(part, 16).map_err(|_| CodeError::Sdp("bad fingerprint"))?;
        *out.get_mut(n).ok_or(CodeError::Sdp("bad fingerprint"))? = b;
        n += 1;
    }
    if n != 32 {
        return Err(CodeError::Sdp("bad fingerprint"));
    }
    Ok(out)
}

/// `<foundation> <component> <transport> <priority> <address> <port> typ <type> …`; `None`
/// for candidates a code does not carry (TCP, RTCP component, unknown types).
fn parse_candidate(v: &str) -> Option<Candidate> {
    let f: Vec<&str> = v.split_ascii_whitespace().collect();
    if f.len() < 8 || f[1] != "1" || !f[2].eq_ignore_ascii_case("udp") || f[6] != "typ" {
        return None;
    }
    let kind = match f[7] {
        "host" => CandKind::Host,
        "srflx" => CandKind::Srflx,
        "prflx" => CandKind::Prflx,
        "relay" => CandKind::Relay,
        _ => return None,
    };
    let port = f[5].parse().ok()?;
    Some(Candidate {
        kind,
        addr: parse_addr(f[4])?,
        port,
    })
}

fn parse_addr(a: &str) -> Option<Addr> {
    if let Ok(v4) = a.parse::<Ipv4Addr>() {
        return Some(Addr::V4(v4));
    }
    if let Ok(v6) = a.parse::<Ipv6Addr>() {
        return Some(Addr::V6(v6));
    }
    if let Some(u) = a.strip_suffix(".local").and_then(parse_uuid) {
        return Some(Addr::Mdns(u));
    }
    (a.len() <= MAX_STR
        && a.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-'))
    .then(|| Addr::Name(a.to_string()))
}

fn parse_uuid(s: &str) -> Option<[u8; 16]> {
    let b = s.as_bytes();
    if b.len() != 36 || [8, 13, 18, 23].iter().any(|&i| b[i] != b'-') {
        return None;
    }
    // Lowercase only, so formatting it back gives the same name.
    let hex: Vec<u8> = b.iter().copied().filter(|&c| c != b'-').collect();
    if hex.iter().any(|c| !matches!(c, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    let mut out = [0u8; 16];
    for (o, pair) in out.iter_mut().zip(hex.chunks(2)) {
        *o = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(out)
}

fn format_uuid(u: &[u8; 16]) -> String {
    let mut s = String::with_capacity(36);
    for (i, b) in u.iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            s.push('-');
        }
        let _ = write!(s, "{b:02x}");
    }
    s
}

// ---------------------------------------------------------------------------------------------
// Codes

impl Signal {
    /// The paste-friendly text.
    pub fn encode(&self) -> String {
        let mut b = vec![VERSION];
        b.extend(self.id.to_le_bytes());
        put_str(&mut b, &self.room);
        let s = &self.sdp;
        put_str(&mut b, &s.mid);
        put_str(&mut b, &s.ufrag);
        put_str(&mut b, &s.pwd);
        b.extend(s.fingerprint);
        b.push(match s.setup {
            Setup::ActPass => 0,
            Setup::Active => 1,
            Setup::Passive => 2,
        });
        b.extend(s.sctp_port.to_le_bytes());
        b.extend(s.max_message_size.to_le_bytes());
        let cands = &s.candidates[..s.candidates.len().min(MAX_CANDIDATES)];
        b.push(cands.len() as u8);
        for c in cands {
            let kind = match c.kind {
                CandKind::Host => 0u8,
                CandKind::Srflx => 1,
                CandKind::Prflx => 2,
                CandKind::Relay => 3,
            };
            let (tag, bytes): (u8, Vec<u8>) = match &c.addr {
                Addr::V4(a) => (0, a.octets().to_vec()),
                Addr::V6(a) => (1, a.octets().to_vec()),
                Addr::Mdns(u) => (2, u.to_vec()),
                Addr::Name(n) => {
                    let mut v = Vec::new();
                    put_str(&mut v, n);
                    (3, v)
                }
            };
            b.push(kind << 2 | tag);
            b.extend(bytes);
            b.extend(c.port.to_le_bytes());
        }
        b.extend(fletcher16(&b).to_le_bytes());
        let prefix = match self.kind {
            SignalKind::Invite => INVITE_PREFIX,
            SignalKind::Answer => ANSWER_PREFIX,
        };
        format!("{prefix}{}", b64_encode(&b))
    }

    /// Parses a code of the `expected` kind. Never panics.
    pub fn decode(text: &str, expected: SignalKind) -> Result<Signal, CodeError> {
        if text.len() > MAX_CODE_LEN {
            return Err(CodeError::Malformed);
        }
        let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        let at = compact.find("bsp1-").ok_or(CodeError::Malformed)?;
        let rest = &compact[at..];
        let prefix = match expected {
            SignalKind::Invite => INVITE_PREFIX,
            SignalKind::Answer => ANSWER_PREFIX,
        };
        let body = rest.strip_prefix(prefix).ok_or(CodeError::Malformed)?;
        // A link may carry more after the code (`&…`).
        let body = body
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
            .next()
            .unwrap_or("");
        let bytes = b64_decode(body).ok_or(CodeError::Malformed)?;
        let (payload, sum) = bytes.split_last_chunk::<2>().ok_or(CodeError::Malformed)?;
        if fletcher16(payload) != u16::from_le_bytes(*sum) {
            return Err(CodeError::Malformed);
        }
        let mut r = Reader(payload);
        if r.u8()? != VERSION {
            return Err(CodeError::Unsupported);
        }
        let id = r.u16()?;
        let room = r.str()?;
        let mid = r.str()?;
        let ufrag = r.str()?;
        let pwd = r.str()?;
        let fingerprint: [u8; 32] = r.take(32)?.try_into().map_err(|_| CodeError::Malformed)?;
        let setup = match r.u8()? {
            0 => Setup::ActPass,
            1 => Setup::Active,
            2 => Setup::Passive,
            _ => return Err(CodeError::Unsupported),
        };
        let sctp_port = r.u16()?;
        let max_message_size =
            u32::from_le_bytes(r.take(4)?.try_into().map_err(|_| CodeError::Malformed)?);
        let n = r.u8()?;
        if usize::from(n) > MAX_CANDIDATES {
            return Err(CodeError::Unsupported);
        }
        let mut candidates = Vec::new();
        for _ in 0..n {
            let t = r.u8()?;
            let kind = match t >> 2 {
                0 => CandKind::Host,
                1 => CandKind::Srflx,
                2 => CandKind::Prflx,
                3 => CandKind::Relay,
                _ => return Err(CodeError::Unsupported),
            };
            let addr = match t & 3 {
                0 => Addr::V4(
                    <[u8; 4]>::try_from(r.take(4)?)
                        .map_err(|_| CodeError::Malformed)?
                        .into(),
                ),
                1 => Addr::V6(
                    <[u8; 16]>::try_from(r.take(16)?)
                        .map_err(|_| CodeError::Malformed)?
                        .into(),
                ),
                2 => Addr::Mdns(r.take(16)?.try_into().map_err(|_| CodeError::Malformed)?),
                _ => {
                    let name = r.str()?;
                    match parse_addr(&name) {
                        Some(Addr::Name(n)) => Addr::Name(n),
                        _ => return Err(CodeError::Malformed),
                    }
                }
            };
            let port = r.u16()?;
            candidates.push(Candidate { kind, addr, port });
        }
        if !r.0.is_empty() {
            return Err(CodeError::Malformed);
        }
        let sig = Signal {
            kind: expected,
            id,
            room,
            sdp: SdpCore {
                mid,
                ufrag,
                pwd,
                fingerprint,
                setup,
                sctp_port,
                max_message_size,
                candidates,
            },
        };
        let s = &sig.sdp;
        // The same character rules as parsing a browser SDP: nothing can inject SDP lines.
        if [&s.mid, &s.ufrag, &s.pwd].iter().any(|v| !is_token(v))
            || !(sig.room.is_empty() || sig.room.bytes().all(|b| b.is_ascii_alphanumeric()))
        {
            return Err(CodeError::Malformed);
        }
        Ok(sig)
    }
}

fn put_str(b: &mut Vec<u8>, s: &str) {
    let s = &s.as_bytes()[..s.len().min(MAX_STR)];
    b.push(s.len() as u8);
    b.extend(s);
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], CodeError> {
        if self.0.len() < n {
            return Err(CodeError::Malformed);
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
    fn u8(&mut self) -> Result<u8, CodeError> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, CodeError> {
        Ok(u16::from_le_bytes([self.u8()?, self.u8()?]))
    }
    fn str(&mut self) -> Result<String, CodeError> {
        let n = self.u8()?;
        let b = self.take(usize::from(n))?;
        String::from_utf8(b.to_vec()).map_err(|_| CodeError::Malformed)
    }
}

fn fletcher16(b: &[u8]) -> u16 {
    let (mut a, mut c) = (0u16, 0u16);
    for &x in b {
        a = (a + u16::from(x)) % 255;
        c = (c + a) % 255;
    }
    (c << 8) | a
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Unpadded base64url (RFC 4648 §5): safe in URLs, fragments and chat.
fn b64_encode(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len().div_ceil(3) * 4);
    for chunk in b.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, &x)| n | u32::from(x) << (16 - 8 * i));
        for i in 0..=chunk.len() {
            s.push(char::from(B64[(n >> (18 - 6 * i) & 63) as usize]));
        }
    }
    s
}

fn b64_decode(s: &str) -> Option<Vec<u8>> {
    if s.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in s.bytes() {
        let v = B64.iter().position(|&x| x == c)? as u32;
        acc = acc << 6 | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    // Leftover bits must be zero (canonical encoding).
    (acc == 0).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A real Chrome offer (data channel only, gathering complete), trimmed of nothing.
    const CHROME_OFFER: &str = "v=0\r\n\
o=- 4232136585467339207 2 IN IP4 127.0.0.1\r\n\
s=-\r\n\
t=0 0\r\n\
a=group:BUNDLE 0\r\n\
a=extmap-allow-mixed\r\n\
a=msid-semantic: WMS\r\n\
m=application 51743 UDP/DTLS/SCTP webrtc-datachannel\r\n\
c=IN IP4 192.168.1.20\r\n\
a=candidate:3091398231 1 udp 2113937151 0f3c8a52-5d3e-4b4f-9a33-9e2b1c7d4e10.local 51743 typ host generation 0 network-cost 999\r\n\
a=candidate:1745329170 1 udp 1677729535 203.0.113.7 51743 typ srflx raddr 0.0.0.0 rport 0 generation 0 network-cost 999\r\n\
a=candidate:4084322347 1 tcp 1518280447 192.168.1.20 9 typ host tcptype active generation 0 network-cost 999\r\n\
a=candidate:2 1 udp 2122260223 fe80::1c2:3ff:fe44:5566 50000 typ host generation 0\r\n\
a=ice-ufrag:Hk3v\r\n\
a=ice-pwd:t8ztH3oRj0V8sJ+5wq1Yb2Pz\r\n\
a=ice-options:trickle\r\n\
a=fingerprint:sha-256 6B:8B:5D:EA:59:04:20:23:29:C8:87:1C:CC:87:32:BE:DD:8C:66:A5:8E:50:55:EA:8C:D3:B6:5C:09:5E:79:F2\r\n\
a=setup:actpass\r\n\
a=mid:0\r\n\
a=sctp-port:5000\r\n\
a=max-message-size:262144\r\n";

    fn invite() -> Signal {
        Signal {
            kind: SignalKind::Invite,
            id: 3,
            room: "P2PH05".into(),
            sdp: SdpCore::from_sdp(CHROME_OFFER).unwrap(),
        }
    }

    #[test]
    fn parses_the_essentials_and_drops_tcp() {
        let s = SdpCore::from_sdp(CHROME_OFFER).unwrap();
        assert_eq!(s.mid, "0");
        assert_eq!(s.ufrag, "Hk3v");
        assert_eq!(s.setup, Setup::ActPass);
        assert_eq!((s.sctp_port, s.max_message_size), (5000, 262_144));
        assert_eq!(s.fingerprint[0], 0x6B);
        assert_eq!(s.fingerprint[31], 0xF2);
        let kinds: Vec<_> = s.candidates.iter().map(|c| (c.kind, c.port)).collect();
        assert_eq!(
            kinds,
            [
                (CandKind::Host, 51743),
                (CandKind::Srflx, 51743),
                (CandKind::Host, 50000)
            ]
        );
        assert!(matches!(s.candidates[0].addr, Addr::Mdns(_)));
        assert!(matches!(s.candidates[2].addr, Addr::V6(_)));
    }

    #[test]
    fn code_round_trips_and_is_short() {
        let sig = invite();
        let code = sig.encode();
        assert!(code.starts_with("bsp1-invite-"), "{code}");
        assert!(code.len() < 200, "{} chars: {code}", code.len());
        assert_eq!(Signal::decode(&code, SignalKind::Invite).unwrap(), sig);
        // Wrapped by a chat client, inside a link with more parameters.
        let wrapped = format!("join me: https://x.test/#p2p={}&v=1", {
            let (a, b) = code.split_at(40);
            format!("{a}\n  {b}")
        });
        assert_eq!(Signal::decode(&wrapped, SignalKind::Invite).unwrap(), sig);
    }

    #[test]
    fn rebuilt_sdp_parses_back_to_the_same_core() {
        let core = invite().sdp;
        let sdp = core.to_sdp(1);
        assert!(sdp.contains("a=candidate:1 1 udp "), "{sdp}");
        assert!(sdp.contains("0f3c8a52-5d3e-4b4f-9a33-9e2b1c7d4e10.local 51743 typ host"));
        assert!(sdp.contains("typ srflx raddr 0.0.0.0 rport 0"));
        assert_eq!(SdpCore::from_sdp(&sdp).unwrap(), core);
    }

    #[test]
    fn wrong_kind_truncation_and_junk_are_malformed() {
        let code = invite().encode();
        assert_eq!(
            Signal::decode(&code, SignalKind::Answer),
            Err(CodeError::Malformed)
        );
        for cut in [1, 5, 20, code.len() - "bsp1-invite-".len() - 1] {
            assert_eq!(
                Signal::decode(&code[..code.len() - cut], SignalKind::Invite),
                Err(CodeError::Malformed),
                "cut {cut}"
            );
        }
        // One character changed.
        let mut b = code.clone().into_bytes();
        let i = b.len() - 10;
        b[i] = if b[i] == b'A' { b'B' } else { b'A' };
        let flipped = String::from_utf8(b).unwrap();
        assert!(Signal::decode(&flipped, SignalKind::Invite).is_err());
        for junk in [
            "",
            "bsp1-invite-",
            "bsp1-invite-1",
            "bsp1-answer-ice",
            "hello",
        ] {
            assert!(Signal::decode(junk, SignalKind::Invite).is_err(), "{junk}");
        }
    }

    #[test]
    fn decode_never_panics_on_mutations() {
        let code = invite().encode();
        let mut x = 0x2545_f491_4f6c_dd1du64;
        for _ in 0..3000 {
            let mut b = code.clone().into_bytes();
            for _ in 0..1 + (x % 4) {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                let i = (x as usize) % b.len();
                b[i] = B64[(x >> 32) as usize % 64];
            }
            let _ = Signal::decode(&String::from_utf8(b).unwrap(), SignalKind::Invite);
        }
    }

    #[test]
    fn sdp_line_injection_is_refused() {
        let bad = CHROME_OFFER.replace("a=ice-ufrag:Hk3v", "a=ice-ufrag:Hk3v a=x");
        assert!(SdpCore::from_sdp(&bad).is_err());
        let mut sig = invite();
        sig.sdp.pwd = "abc\r\na=evil".into();
        assert_eq!(
            Signal::decode(&sig.encode(), SignalKind::Invite),
            Err(CodeError::Malformed)
        );
    }

    #[test]
    fn base64url_round_trips_every_length() {
        for n in 0..40u8 {
            let v: Vec<u8> = (0..n).map(|i| i.wrapping_mul(37) ^ 0xA5).collect();
            assert_eq!(b64_decode(&b64_encode(&v)).unwrap(), v);
        }
    }
}
