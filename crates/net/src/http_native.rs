//! Minimal blocking HTTP/1.1 `POST` (empty body) over plain TCP (`http://`) or rustls
//! (`https://`, behind the `wss` feature) for native tooling such as `artificers-cli host`.
//!
//! Reuses [`crate::ws_native::tls_config`] (rustls with `aws-lc-rs` + `webpki-roots`), so no
//! HTTP client dependency is added to the crate graph.

use std::io::{ErrorKind, Read, Write};
use std::time::Duration;

use crate::ws_native::connect_tcp;

/// Timeout for TCP connect, TLS handshake, write, and response read.
const HTTP_TIMEOUT: Duration = Duration::from_secs(10);
/// Hard cap on the raw HTTP response read into memory.
const MAX_RESPONSE: usize = 64 * 1024;

#[derive(Debug, PartialEq, Eq)]
struct Target {
    host: String,
    port: u16,
    host_header: String,
    path: String,
    tls: bool,
}

fn parse_url(url: &str) -> Result<Target, String> {
    let (tls, default_port, rest) = if let Some(r) = url.strip_prefix("http://") {
        (false, 80, r)
    } else if let Some(r) = url.strip_prefix("https://") {
        if cfg!(feature = "wss") {
            (true, 443, r)
        } else {
            return Err(format!("{url}: https:// needs the net `wss` feature"));
        }
    } else {
        return Err(format!("unsupported scheme in {url} (http:// or https://)"));
    };
    if rest.bytes().any(|b| b <= b' ' || b == 0x7f) {
        return Err(format!("{url}: control character or whitespace in URL"));
    }
    let (authority, path) = match rest.find(['/', '?']) {
        Some(i) if rest.as_bytes()[i] == b'/' => (&rest[..i], rest[i..].to_string()),
        Some(i) => (&rest[..i], format!("/{}", &rest[i..])),
        None => (rest, "/".to_string()),
    };
    if authority.is_empty() {
        return Err(format!("{url}: no host"));
    }
    let (host, port, bracketed) = if let Some(after_open) = authority.strip_prefix('[') {
        let Some((addr, tail)) = after_open.split_once(']') else {
            return Err(format!("{url}: unclosed IPv6 host"));
        };
        let port = if tail.is_empty() {
            default_port
        } else if let Some(p) = tail.strip_prefix(':') {
            p.parse::<u16>()
                .map_err(|_| format!("{url}: invalid port {p:?}"))?
        } else {
            return Err(format!("{url}: unexpected authority suffix {tail:?}"));
        };
        (addr, port, true)
    } else if let Some((h, p)) = authority.rsplit_once(':') {
        let port = p
            .parse::<u16>()
            .map_err(|_| format!("{url}: invalid port {p:?}"))?;
        (h, port, false)
    } else {
        (authority, default_port, false)
    };
    if host.is_empty() {
        return Err(format!("{url}: no host"));
    }
    let host_header = match (bracketed, port == default_port) {
        (true, true) => format!("[{host}]"),
        (true, false) => format!("[{host}]:{port}"),
        (false, true) => host.to_string(),
        (false, false) => format!("{host}:{port}"),
    };
    Ok(Target {
        host: host.to_string(),
        port,
        host_header,
        path,
        tls,
    })
}

/// Sends an empty-body HTTP/1.1 `POST` to `url` (`http://` or, with the `wss` feature, `https://`)
/// and returns `(status_code, decoded_body)`.
pub fn http_post(url: &str) -> Result<(u16, String), String> {
    let t = parse_url(url)?;
    let tcp = connect_tcp(&t.host, t.port, HTTP_TIMEOUT)?;
    tcp.set_read_timeout(Some(HTTP_TIMEOUT))
        .map_err(|e| e.to_string())?;
    tcp.set_write_timeout(Some(HTTP_TIMEOUT))
        .map_err(|e| e.to_string())?;
    let req = format!(
        "POST {} HTTP/1.1\r\nHost: {}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        t.path, t.host_header
    );
    let raw = if t.tls {
        #[cfg(feature = "wss")]
        {
            let server_name = rustls::pki_types::ServerName::try_from(t.host.clone())
                .map_err(|e| format!("{}: {e}", t.host))?;
            let conn = rustls::ClientConnection::new(crate::ws_native::tls_config()?, server_name)
                .map_err(|e| e.to_string())?;
            let mut stream = rustls::StreamOwned::new(conn, tcp);
            exchange(&mut stream, req.as_bytes())?
        }
        #[cfg(not(feature = "wss"))]
        {
            unreachable!("parse_url refuses https:// without the `wss` feature")
        }
    } else {
        let mut tcp = tcp;
        exchange(&mut tcp, req.as_bytes())?
    };
    parse_response(&raw)
}

fn exchange<S: Read + Write>(stream: &mut S, req: &[u8]) -> Result<Vec<u8>, String> {
    stream.write_all(req).map_err(|e| e.to_string())?;
    stream.flush().map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 2048];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                if buf.len() + n > MAX_RESPONSE {
                    return Err("HTTP response exceeded 64 KiB cap".into());
                }
                buf.extend_from_slice(&chunk[..n]);
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            // Some HTTP/1.1 servers close TCP after the body without a TLS close_notify.
            Err(e) if e.kind() == ErrorKind::UnexpectedEof && !buf.is_empty() => break,
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(buf)
}

fn parse_response(raw: &[u8]) -> Result<(u16, String), String> {
    let sep = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| "incomplete HTTP response (no header terminator)".to_string())?;
    let head = std::str::from_utf8(&raw[..sep]).map_err(|e| format!("bad HTTP header: {e}"))?;
    let raw_body = &raw[sep + 4..];
    let mut lines = head.split("\r\n");
    let status_line = lines.next().ok_or("empty HTTP response")?;
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| format!("malformed status line {status_line:?}"))?
        .parse()
        .map_err(|_| format!("bad HTTP status in {status_line:?}"))?;
    let mut chunked = false;
    let mut content_length: Option<usize> = None;
    for line in lines {
        let Some((name, val)) = line.split_once(':') else {
            continue;
        };
        if name.trim().eq_ignore_ascii_case("transfer-encoding")
            && val.to_ascii_lowercase().contains("chunked")
        {
            chunked = true;
        } else if name.trim().eq_ignore_ascii_case("content-length")
            && let Ok(n) = val.trim().parse::<usize>()
        {
            content_length = Some(n);
        }
    }
    let body_bytes = if chunked {
        decode_chunked(raw_body)?
    } else if let Some(n) = content_length {
        if raw_body.len() < n {
            return Err(format!(
                "truncated HTTP body: got {} of {n} bytes",
                raw_body.len()
            ));
        }
        raw_body[..n].to_vec()
    } else {
        raw_body.to_vec()
    };
    Ok((status, String::from_utf8_lossy(&body_bytes).into_owned()))
}

fn decode_chunked(mut rest: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    loop {
        let crlf = rest
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or("malformed chunked response (missing size CRLF)")?;
        let size_line = std::str::from_utf8(&rest[..crlf])
            .map_err(|_| "non-UTF-8 chunk size")?
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let len = usize::from_str_radix(size_line, 16)
            .map_err(|_| format!("bad chunk size {size_line:?}"))?;
        rest = &rest[crlf + 2..];
        if len == 0 {
            return Ok(out);
        }
        if rest.len() < len + 2 || &rest[len..len + 2] != b"\r\n" {
            return Err("truncated chunked response".into());
        }
        out.extend_from_slice(&rest[..len]);
        rest = &rest[len + 2..];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_http_urls() {
        let t = parse_url("http://127.0.0.1:18080/api/rooms").unwrap();
        assert_eq!(
            t,
            Target {
                host: "127.0.0.1".into(),
                port: 18080,
                host_header: "127.0.0.1:18080".into(),
                path: "/api/rooms".into(),
                tls: false,
            }
        );
        let t = parse_url("http://example.com/api/rooms").unwrap();
        assert_eq!(t.port, 80);
        assert_eq!(t.host_header, "example.com");
        let t = parse_url("http://[::1]:8080/api/rooms").unwrap();
        assert_eq!(t.host, "::1");
        assert_eq!(t.port, 8080);
        assert_eq!(t.host_header, "[::1]:8080");
    }

    #[cfg(feature = "wss")]
    #[test]
    fn parses_https_urls() {
        let t = parse_url("https://relay.example.com/api/rooms").unwrap();
        assert_eq!(
            t,
            Target {
                host: "relay.example.com".into(),
                port: 443,
                host_header: "relay.example.com".into(),
                path: "/api/rooms".into(),
                tls: true,
            }
        );
        let t = parse_url("https://localhost:8443/api/rooms").unwrap();
        assert_eq!(t.port, 8443);
        assert_eq!(t.host_header, "localhost:8443");
    }

    #[cfg(not(feature = "wss"))]
    #[test]
    fn https_needs_the_feature() {
        let err = parse_url("https://relay.example.com/api/rooms").unwrap_err();
        assert!(err.contains("`wss` feature"), "{err}");
    }

    #[test]
    fn refuses_bad_urls() {
        for bad in [
            "ws://127.0.0.1:8080/api/rooms",
            "ftp://example.com/",
            "http:///api/rooms",
            "http://example.com/api/rooms\r\nX-Injected: 1",
        ] {
            assert!(parse_url(bad).is_err(), "{bad} accepted");
        }
    }

    #[test]
    fn parses_plain_and_chunked_responses() {
        let raw = b"HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nContent-Length: 17\r\n\r\n{\"room\":\"ABC234\"}";
        assert_eq!(
            parse_response(raw).unwrap(),
            (201, "{\"room\":\"ABC234\"}".into())
        );

        let chunked = b"HTTP/1.1 201 Created\r\nTransfer-Encoding: chunked\r\n\r\n9\r\n{\"room\":\"\r\n8\r\nABC234\"}\r\n0\r\n\r\n";
        assert_eq!(
            parse_response(chunked).unwrap(),
            (201, "{\"room\":\"ABC234\"}".into())
        );
    }

    #[test]
    fn http_post_round_trip_plain() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0u8; 512];
            let n = s.read(&mut buf).unwrap();
            let req = String::from_utf8_lossy(&buf[..n]).into_owned();
            let body = r#"{"room":"XY2345"}"#;
            let resp = format!(
                "HTTP/1.1 201 Created\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            s.write_all(resp.as_bytes()).unwrap();
            req
        });
        let (status, body) = http_post(&format!("http://{addr}/api/rooms")).unwrap();
        let req = server.join().unwrap();
        assert!(req.starts_with("POST /api/rooms HTTP/1.1\r\n"), "{req}");
        assert_eq!(status, 201);
        assert_eq!(body, r#"{"room":"XY2345"}"#);
    }

    /// `https://` speaks TLS: a plain-HTTP peer sees a TLS ClientHello (`0x16`) and the call fails.
    #[cfg(feature = "wss")]
    #[test]
    fn https_post_speaks_tls() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut first = [0u8; 1];
            s.read_exact(&mut first).unwrap();
            let _ = s.write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n");
            first[0]
        });
        let err = http_post(&format!("https://127.0.0.1:{}/api/rooms", addr.port())).unwrap_err();
        assert_eq!(server.join().unwrap(), 0x16);
        assert!(!err.is_empty());
    }
}
