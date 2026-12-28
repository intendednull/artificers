use super::*;
use axum::body::Body;
use serde_json::{Value, json};
use std::net::Ipv4Addr;

fn note() -> Value {
    json!({"kind":"bug", "message":"  A seam appears while walking.\nBy the anvil.  "})
}

fn valid(body: impl Into<Body>) -> Request {
    Request::post("/api/feedback")
        .header("origin", ORIGIN)
        .header("content-type", "application/json")
        .header("x-artificers-feedback", "1")
        .body(body.into())
        .unwrap()
}

fn captured() -> Service {
    Service::new(Destination::Capture(Mutex::new(Vec::new())))
}

fn entries(service: &Service) -> Vec<Value> {
    let Destination::Capture(d) = &service.to else {
        panic!("not a test store")
    };
    d.lock()
        .unwrap()
        .iter()
        .map(|payload| serde_json::from_slice(payload).unwrap())
        .collect()
}

fn local() -> IpAddr {
    Ipv4Addr::LOCALHOST.into()
}

#[tokio::test]
async fn anonymous_text_and_visible_details_only() {
    let svc = captured();
    let mut first = valid(note().to_string());
    first
        .headers_mut()
        .insert("user-agent", "not in the stored report".parse().unwrap());
    first
        .headers_mut()
        .insert("referer", "https://artificers.fly.dev/".parse().unwrap());
    svc.accept(first, local()).await.unwrap();
    let mut second = note();
    second["details"] =
        json!({"area":"results","layout":"touch","play":"live_leader","build":"0123456789abcdef"});
    second["kind"] = "idea".into();
    second["message"] = "Try a brighter portal 🌙".into();
    svc.accept(valid(second.to_string()), local())
        .await
        .unwrap();
    let rows = entries(&svc);
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0]["note"],
        json!({"kind":"bug","message":"A seam appears while walking.\nBy the anvil."})
    );
    assert_eq!(rows[0].as_object().unwrap().len(), 3);
    assert_eq!(rows[0]["version"], 1);
    assert!(rows[0]["submitted_at"].is_u64());
    assert_eq!(rows[1]["note"], second);
}

#[test]
fn invalid_fields_and_sensitive_links_never_form_a_note() {
    for v in [
        json!(null),
        json!({}),
        json!({"kind":"help","message":"hi"}),
        json!({"kind":"other","message":"hi","name":"Visitor"}),
        json!({"kind":"bug","message":"hi","details":{"area":"lab","layout":"touch","private":"hidden"}}),
        json!({"kind":"idea","message":"ok","details":{"area":"craft","layout":"phone"}}),
        json!({"kind":"other","message":"hi","details":{"area":"lab","layout":"desktop","build":"/../../some/file"}}),
    ] {
        assert!(decode(&serde_json::to_vec(&v).unwrap()).is_err());
    }
    for raw in [
        &b""[..],
        b"{",
        b"\xFF",
        br#"{"kind":"bug","message":"first","message":"duplicate"}"#,
    ] {
        assert!(decode(raw).is_err());
    }
    for text in [
        " ",
        "\t",
        "a\u{0}b",
        "a\u{202e}txt",
        "a\u{001b}[31m",
        "https://example.invalid/?room=private",
        "arp1-answer-example",
        "ArP1- INvite-opaque",
        "arp1-\nanswer-opaque",
        "#sync=example",
        "#room=demo",
        "?p2p=demo",
        "&p2p=demo",
        "?P=demo",
        "&p=demo",
        "#paRty=demo",
        "#P=invite",
        "?party=a",
        "#p2p=demo",
        "?secret=value",
        "?TOKEN=value",
        &"💡".repeat(MAX_TEXT + 1),
    ] {
        let mut v = note();
        v["message"] = text.into();
        assert!(decode(v.to_string().as_bytes()).is_err());
    }
    let mut v = note();
    v["message"] = "💡".repeat(MAX_TEXT).into();
    assert!(decode(v.to_string().as_bytes()).is_ok());
}

#[tokio::test]
async fn only_explicit_same_origin_json_is_accepted() {
    let svc = captured();
    for (name, value) in [
        ("origin", "null"),
        ("origin", "https://example.invalid"),
        ("origin", "http://artificers.fly.dev"),
        ("origin", "https://artificers.fly.dev.example.invalid"),
        ("sec-fetch-site", "cross-site"),
        ("sec-fetch-site", "same-site"),
        ("x-artificers-feedback", "0"),
        ("cookie", "unwanted"),
        ("authorization", "unwanted"),
        ("content-type", "text/plain"),
        ("content-type", "application/x-www-form-urlencoded"),
        ("content-encoding", "gzip"),
    ] {
        let mut req = valid(note().to_string());
        req.headers_mut().insert(name, value.parse().unwrap());
        assert!(svc.accept(req, local()).await.is_err());
    }
    for name in ["origin", "x-artificers-feedback", "content-type"] {
        let mut req = valid(note().to_string());
        req.headers_mut().remove(name);
        assert!(svc.accept(req, local()).await.is_err());
        let mut req = valid(note().to_string());
        req.headers_mut().append(name, "extra".parse().unwrap());
        assert!(svc.accept(req, local()).await.is_err());
    }
    let mut req = valid(note().to_string());
    *req.uri_mut() = "/api/feedback?query".parse().unwrap();
    assert_eq!(svc.accept(req, local()).await, Err(Code::BAD_REQUEST));
    assert!(entries(&svc).is_empty());
    let mut ok = valid(note().to_string());
    ok.headers_mut()
        .insert("sec-fetch-site", "same-origin".parse().unwrap());
    svc.accept(ok, local()).await.unwrap();
    assert_eq!(entries(&svc).len(), 1);
}

#[tokio::test]
async fn bounded_input_and_queue_fail_without_acknowledging_a_save() {
    let svc = captured();
    let mut req = valid(note().to_string());
    req.headers_mut()
        .insert(header::CONTENT_LENGTH, (MAX_BODY + 1).into());
    assert_eq!(svc.accept(req, local()).await, Err(Code::PAYLOAD_TOO_LARGE));
    assert_eq!(
        svc.accept(valid(vec![b'x'; MAX_BODY + 1]), local()).await,
        Err(Code::PAYLOAD_TOO_LARGE)
    );
    assert_eq!(
        svc.accept(valid("not json"), local()).await,
        Err(Code::BAD_REQUEST)
    );
    let held = svc.active.acquire_many(MAX_ACTIVE as u32).await.unwrap();
    assert_eq!(
        svc.accept(valid(note().to_string()), local()).await,
        Err(Code::SERVICE_UNAVAILABLE)
    );
    drop(held);
    assert!(entries(&svc).is_empty());
    for to in [Destination::Disabled, Destination::Failed] {
        let svc = Service::new(to);
        assert_eq!(
            svc.accept(valid(note().to_string()), local()).await,
            Err(Code::SERVICE_UNAVAILABLE)
        );
    }
}

#[test]
fn limits_fold_v4_mapped_addresses_and_v6_prefixes_and_expire() {
    let t = Instant::now();
    let mut l = Limits::new();
    for _ in 0..PER_SOURCE {
        assert!(l.admit(local(), t));
        assert!(l.admit("2001:db8:1:1::2".parse().unwrap(), t));
    }
    assert!(!l.admit(Ipv4Addr::LOCALHOST.to_ipv6_mapped().into(), t));
    assert!(!l.admit("2001:db8:1:1::3".parse().unwrap(), t));
    assert!(l.admit("2001:db8:1:2::3".parse().unwrap(), t));
    assert!(l.admit(local(), t + Duration::from_secs(60)));
    for _ in 0..PER_DAY {
        assert!(l.write(t));
    }
    assert!(!l.write(t));
    assert!(l.write(t + Duration::from_secs(86400)));
    assert_eq!(l.writes.len(), 1);
}

#[tokio::test]
async fn burst_limits_cannot_change_or_acknowledge_additional_reports() {
    let svc = captured();
    for i in 0..PER_MINUTE {
        svc.accept(
            valid(note().to_string()),
            Ipv4Addr::new(192, 0, 2, i as u8).into(),
        )
        .await
        .unwrap();
    }
    assert_eq!(
        svc.accept(valid(note().to_string()), local()).await,
        Err(Code::TOO_MANY_REQUESTS)
    );
    assert_eq!(entries(&svc).len(), PER_MINUTE);
}
