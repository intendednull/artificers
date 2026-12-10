//! The Fly.io relay (tech §4.5): one static binary serving the static client, `POST /api/rooms`,
//! `GET /ws?room=…`, `GET /healthz`, and running `proto`'s `RoomCore` per room. It never
//! simulates (D4) and never depends on `sim` logic or `content`.
//!
//! # Status (U0)
//!
//! Prints its versions and exits. Track F2 implements it. No Fly commands until the deploy gate
//! in `docs/deploy-conventions.md` opens.

fn main() {
    println!(
        "relay: proto_version {} (U0 stub; not serving)",
        proto::PROTO_VERSION
    );
}
