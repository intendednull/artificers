//! One operation on one origin. The relay can write new notes, never read
//! them or list the inbox. Sign the exact JSON bytes and create condition.
use std::fmt::Write as _;
use std::sync::Arc;
use std::time::Duration;

use aws_lc_rs::{digest, hmac, rand};
use reqwest::header::{AUTHORIZATION, HeaderValue};

const HOST: &str = "fly.storage.tigris.dev";
const SIGNED: &str = "content-type;host;if-none-match;x-amz-content-sha256;x-amz-date";

pub(super) struct Bucket {
    http: reqwest::Client,
    name: String,
    key_id: String,
    secret: String,
}

impl Bucket {
    pub(super) fn from_env() -> Option<Self> {
        let name = std::env::var("ARTIFICERS_FEEDBACK_BUCKET").ok()?;
        let key_id = std::env::var("ARTIFICERS_FEEDBACK_WRITER").ok()?;
        let secret = std::env::var("ARTIFICERS_FEEDBACK_SECRET").ok()?;
        if !valid_bucket(&name)
            || !(8..=128).contains(&key_id.len())
            || !key_id
                .bytes()
                .all(|v| v.is_ascii_alphanumeric() || matches!(v, b'_' | b'-'))
            || !(16..=256).contains(&secret.len())
        {
            return None;
        }
        let mut roots = rustls::RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let tls = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .ok()?
        .with_root_certificates(roots)
        .with_no_client_auth();
        let http = reqwest::Client::builder()
            .tls_backend_preconfigured(tls)
            .https_only(true)
            .http1_only()
            .no_proxy()
            .referer(false)
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(8))
            .pool_max_idle_per_host(0)
            .build()
            .ok()?;
        Some(Self {
            http,
            name,
            key_id,
            secret,
        })
    }

    pub(super) async fn put(&self, now: u64, body: Vec<u8>) -> Result<(), ()> {
        let mut nonce = [0u8; 16];
        rand::fill(&mut nonce).map_err(|_| ())?;
        let path = object_path(&self.name, now, &nonce);
        let stamp = timestamp(now).ok_or(())?;
        let payload = sha(&body);
        let signature = sign(&self.secret, &path, &stamp, &payload);
        let mut authorization = HeaderValue::from_str(&format!(
            "AWS4-HMAC-SHA256 Credential={}/{}/auto/s3/aws4_request, SignedHeaders={SIGNED}, Signature={signature}",
            self.key_id, &stamp[..8],
        )).map_err(|_|())?;
        authorization.set_sensitive(true);
        let response = self
            .http
            .put(format!("https://{HOST}{path}"))
            .header("content-type", "application/json")
            .header("if-none-match", "*")
            .header("x-amz-content-sha256", payload)
            .header("x-amz-date", stamp)
            .header(AUTHORIZATION, authorization)
            .body(body)
            .send()
            .await
            .map_err(|_| ())?;
        // Never follow a redirect, read a store error body, or expose its reason.
        if response.status() == reqwest::StatusCode::OK {
            Ok(())
        } else {
            Err(())
        }
    }
}

fn valid_bucket(name: &str) -> bool {
    name.strip_prefix("artificers-feedback-")
        .is_some_and(|tail| {
            tail.len() == 12
                && tail
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        })
}

fn object_path(name: &str, now: u64, nonce: &[u8; 16]) -> String {
    format!("/{name}/feedback/v1/{now:010}-{}.json", hex(nonce))
}

fn hex(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len() * 2);
    for v in data {
        let _ = write!(out, "{v:02x}");
    }
    out
}

fn sha(data: &[u8]) -> String {
    hex(digest::digest(&digest::SHA256, data).as_ref())
}

fn mac(key: &[u8], value: &str) -> hmac::Tag {
    hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, key), value.as_bytes())
}

fn sign(secret: &str, path: &str, stamp: &str, payload: &str) -> String {
    let day = &stamp[..8];
    let request = format!(
        "PUT\n{path}\n\ncontent-type:application/json\nhost:{HOST}\nif-none-match:*\nx-amz-content-sha256:{payload}\nx-amz-date:{stamp}\n\n{SIGNED}\n{payload}"
    );
    let to_sign = format!(
        "AWS4-HMAC-SHA256\n{stamp}\n{day}/auto/s3/aws4_request\n{}",
        sha(request.as_bytes())
    );
    let date = mac(format!("AWS4{secret}").as_bytes(), day);
    let region = mac(date.as_ref(), "auto");
    let service = mac(region.as_ref(), "s3");
    let signing = mac(service.as_ref(), "aws4_request");
    hex(mac(signing.as_ref(), &to_sign).as_ref())
}

// AWS Signature V4 uses UTC calendar dates. Refuse an implausible host clock
// instead of signing with a truncated year. No request can set this timestamp.
fn timestamp(seconds: u64) -> Option<String> {
    let mut days = seconds / 86_400;
    for year in 1970..=2199 {
        let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
        let span = if leap { 366 } else { 365 };
        if days >= span {
            days -= span;
            continue;
        }
        for (month, len) in [
            31,
            if leap { 29 } else { 28 },
            31,
            30,
            31,
            30,
            31,
            31,
            30,
            31,
            30,
            31,
        ]
        .into_iter()
        .enumerate()
        {
            if days >= len {
                days -= len;
                continue;
            }
            return Some(format!(
                "{year:04}{:02}{:02}T{:02}{:02}{:02}Z",
                month + 1,
                days + 1,
                seconds / 3600 % 24,
                seconds / 60 % 60,
                seconds % 60
            ));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn address_is_not_a_configurable_destination() {
        assert!(valid_bucket("artificers-feedback-0123456789af"));
        for bad in [
            "",
            "other",
            "artificers-feedback-abcdefghijk/",
            "artificers-feedback-111111111111/../abc",
            "artificers-feedback-11111111111?",
        ] {
            assert!(!valid_bucket(bad));
        }
    }
    #[test]
    fn signature_dates_cross_leap_days_and_reject_clock_overflow() {
        for (seconds, day) in [
            (0, "19700101T000000Z"),
            (951782400, "20000229T000000Z"),
            (1709251199, "20240229T235959Z"),
            (4107542400, "21000301T000000Z"),
        ] {
            assert_eq!(timestamp(seconds).unwrap(), day);
        }
        assert!(timestamp(u64::MAX).is_none());
    }
    #[test]
    fn put_matches_independent_sigv4_vector() {
        let path = object_path("artificers-feedback-0123456789af", 1709251199, &[17; 16]);
        let digest = sha(b"{}");
        let expected = "72dc880b69bfe844994db6a0feb4b7d80df179e5278c45052ad3392b531f0585";
        assert!(sign("test only", &path, "20240229T235959Z", &digest) == expected);
        assert!(sign("test only", &path, "20240229T235959Z", &sha(b"{ }")) != expected);
    }
}
