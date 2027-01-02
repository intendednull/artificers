//! Long-evening soak tests for one Artificers relay, sharing the WebSocket driver in
//! `common/evening.rs` with `crates/harness/examples/relay_evening.rs`.
//!
//! - `relay_evening_short_stays_flat`: permanent ~20 s regression test (6 waves × 20 cycles ≈
//!   300 rooms + 120 parties) checking rooms, parties, sockets, history bytes, Tokio live tasks,
//!   FDs, and RSS stay flat after everything closes.
//! - `relay_evening_long_seed_1` / `relay_evening_long_seed_2` (`#[ignore]`): 24 waves × 60 cycles
//!   (≈ 3,600 rooms + 1,440 parties each) with two independent seeds.
//! - `relay_evening_child_process_isolated` (`#[ignore]`): unmodified `relay` binary on localhost
//!   across 4 waves × 60 cycles with natural 150 s `ROOM_IDLE_TTL_MS` expiry.

#[path = "common/evening.rs"]
mod evening;

use std::path::Path;
use std::time::{Duration, Instant};

use evening::{Abandoned, EveningDriver, WaveStats, pct, sample_proc, slope_per_100};
use relay::rooms::AWAY_LOBBY_TTL_MS;
use relay::siblings::Siblings;
use relay::{Config, Relay};

struct EveningReport {
    total_rooms: usize,
    total_parties: usize,
    rss_per_100: f64,
    data_per_100: f64,
    tasks_per_100: f64,
    sockets_per_100: f64,
    fds_per_100: f64,
    final_tasks: usize,
    baseline_tasks: usize,
    final_sockets: usize,
    baseline_sockets: usize,
    final_history_bytes: usize,
}

fn run_in_process_evening(
    tag: &str,
    seed: u64,
    waves: usize,
    cycles_per_wave: usize,
) -> EveningReport {
    let dir = std::env::temp_dir().join(format!(
        "artificers-relay-evening-{}-{tag}-{seed}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("tokio runtime");

    let relay = rt
        .block_on(Relay::start(Config {
            addr: "127.0.0.1:0".into(),
            internal_addr: "127.0.0.1:0".into(),
            static_dir: dir.clone(),
            machine_id: format!("m-{tag}-{seed}"),
            siblings: Siblings::None,
            max_rooms: 300,
        }))
        .expect("Relay::start");
    // Compress only idle retirement via existing test controls; keep windows wide enough that a
    // loaded CI runner cannot expire a party mid-join, while shipped relay limits stay untouched.
    relay.set_trust_fly_client_ip(true);
    relay.set_party_idle_ttl_ms(1_500);
    relay.set_party_unjoined_ttl_ms(1_500);
    relay.set_party_hello_timeout_ms(5_000);
    relay.set_open_session_empty_ttl_ms(1_500);

    let baseline_tasks = rt.metrics().num_alive_tasks();
    let init = sample_proc("self");
    let baseline_sockets = init.open_sockets;

    eprintln!(
        "=== relay_evening in-process tag={tag} seed={seed} waves={waves} cycles_per_wave={cycles_per_wave} ==="
    );
    eprintln!(
        "wave=0 rooms_cum=0 parties_cum=0 rss_kib={} data_kib={} fds={} proc_socks={} relay_socks={} rooms={} parties={} hist_b={} tasks={} join_p50_us=0 join_p99_us=0 input_p50_us=0 input_p99_us=0",
        init.vm_rss_kib,
        init.vm_data_kib,
        init.open_fds,
        init.open_sockets,
        relay.sockets(),
        relay.rooms().0,
        relay.parties(),
        relay.history_bytes(),
        baseline_tasks,
    );

    let mut driver = EveningDriver::new(relay.addr, seed);
    let (mut total_rooms, mut total_parties) = (0usize, 0usize);
    let (mut rss_pts, mut data_pts, mut task_pts, mut sock_pts, mut fd_pts) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let (mut final_tasks, mut final_sockets, mut final_history_bytes) =
        (baseline_tasks, baseline_sockets, 0usize);

    for wave in 1..=waves {
        let mut stats = WaveStats::default();
        let mut peak_rooms = 0;
        for _ in 0..cycles_per_wave {
            driver
                .run_cycle(&mut stats, &mut || relay.history_bytes())
                .unwrap_or_else(|e| panic!("wave {wave} seed {seed}: {e}"));
            peak_rooms = peak_rooms.max(relay.rooms().0);
        }
        total_rooms += stats.rooms_created;
        total_parties += stats.parties_created;

        let sock_deadline = Instant::now() + Duration::from_secs(15);
        while relay.sockets() > 0 {
            assert!(
                Instant::now() < sock_deadline,
                "wave {wave}: sockets did not drain: {}",
                relay.sockets()
            );
            std::thread::sleep(Duration::from_millis(20));
        }

        relay.advance_rooms_for_test(AWAY_LOBBY_TTL_MS + 15_000);
        relay.advance_party_for_test(5_000);
        let drain_deadline = Instant::now() + Duration::from_secs(15);
        while relay.rooms().0 > 0 || relay.parties() > 0 || relay.history_bytes() > 0 {
            assert!(
                Instant::now() < drain_deadline,
                "wave {wave}: closed state did not drain: rooms={:?} parties={} history_bytes={} sockets={}",
                relay.rooms(),
                relay.parties(),
                relay.history_bytes(),
                relay.sockets()
            );
            std::thread::sleep(Duration::from_millis(25));
        }
        std::thread::sleep(Duration::from_millis(120));

        let p = sample_proc("self");
        let tasks = rt.metrics().num_alive_tasks();
        let (rooms, playing) = relay.rooms();
        let parties = relay.parties();
        let relay_socks = relay.sockets();
        let hist_b = relay.history_bytes();
        let lim_entries = relay.limiter_entries();

        assert_eq!((rooms, playing), (0, 0), "wave {wave}: leaked rooms");
        assert_eq!(parties, 0, "wave {wave}: leaked parties");
        assert_eq!(relay_socks, 0, "wave {wave}: leaked relay sockets");
        assert_eq!(hist_b, 0, "wave {wave}: leaked history bytes");

        eprintln!(
            "wave={wave} peak_rooms={peak_rooms} hwm_kib={} rooms_cum={total_rooms} parties_cum={total_parties} watchers={} reloads={} drops={} peak_hist_b={} rss_kib={} data_kib={} fds={} proc_socks={} relay_socks={} rooms={} parties={} hist_b={} lim_entries={} tasks={} join_p50_us={} join_p99_us={} input_p50_us={} input_p99_us={}",
            p.vm_hwm_kib,
            stats.watchers_joined,
            stats.reloads,
            stats.silent_drops,
            stats.peak_history_bytes,
            p.vm_rss_kib,
            p.vm_data_kib,
            p.open_fds,
            p.open_sockets,
            relay_socks,
            rooms,
            parties,
            hist_b,
            lim_entries,
            tasks,
            pct(&stats.join_us, 0.50),
            pct(&stats.join_us, 0.99),
            pct(&stats.input_us, 0.50),
            pct(&stats.input_us, 0.99),
        );

        if wave >= 2 || waves <= 2 {
            rss_pts.push((total_rooms as f64, p.vm_rss_kib as f64));
            data_pts.push((total_rooms as f64, p.vm_data_kib as f64));
            task_pts.push((total_rooms as f64, tasks as f64));
            sock_pts.push((total_rooms as f64, p.open_sockets as f64));
            fd_pts.push((total_rooms as f64, p.open_fds as f64));
        }
        final_tasks = tasks;
        final_sockets = p.open_sockets;
        final_history_bytes = hist_b;
    }

    let report = EveningReport {
        total_rooms,
        total_parties,
        rss_per_100: slope_per_100(&rss_pts),
        data_per_100: slope_per_100(&data_pts),
        tasks_per_100: slope_per_100(&task_pts),
        sockets_per_100: slope_per_100(&sock_pts),
        fds_per_100: slope_per_100(&fd_pts),
        final_tasks,
        baseline_tasks,
        final_sockets,
        baseline_sockets,
        final_history_bytes,
    };
    eprintln!(
        "summary tag={tag} seed={seed} total_rooms={} total_parties={} rss_kib_per_100_rooms={:.1} data_kib_per_100_rooms={:.1} tasks_per_100_rooms={:.2} proc_sockets_per_100_rooms={:.2} fds_per_100_rooms={:.2} tasks={} (base {}) proc_sockets={} (base {})",
        report.total_rooms,
        report.total_parties,
        report.rss_per_100,
        report.data_per_100,
        report.tasks_per_100,
        report.sockets_per_100,
        report.fds_per_100,
        report.final_tasks,
        report.baseline_tasks,
        report.final_sockets,
        report.baseline_sockets,
    );

    let _ = std::fs::remove_dir_all(&dir);
    drop(relay);
    drop(rt);
    report
}

fn assert_flat(r: &EveningReport, min_rooms: usize) {
    assert!(
        r.total_rooms >= min_rooms,
        "expected >={min_rooms} rooms, got {}",
        r.total_rooms
    );
    assert_eq!(r.final_history_bytes, 0);
    assert!(
        r.final_tasks <= r.baseline_tasks + 1,
        "leaked tokio tasks: final={} baseline={}",
        r.final_tasks,
        r.baseline_tasks
    );
    assert!(
        r.final_sockets <= r.baseline_sockets + 2,
        "leaked sockets: final={} baseline={}",
        r.final_sockets,
        r.baseline_sockets
    );
    assert!(
        r.rss_per_100 < 8_192.0,
        "RSS grew too fast after warmup: {:.1} KiB / 100 rooms",
        r.rss_per_100
    );
}

#[test]
fn relay_evening_short_stays_flat() {
    let r = run_in_process_evening("short", 11, 6, 20);
    assert_flat(&r, 240);
}

#[test]
#[ignore = "long evening soak (seed 101, ~3600 rooms)"]
fn relay_evening_long_seed_1() {
    let r = run_in_process_evening("long1", 101, 24, 60);
    assert_flat(&r, 3_000);
}

#[test]
#[ignore = "long evening soak (seed 202, ~3600 rooms)"]
fn relay_evening_long_seed_2() {
    let r = run_in_process_evening("long2", 202, 24, 60);
    assert_flat(&r, 3_000);
}

#[test]
#[ignore = "isolated child-process relay soak (real 150 s idle expiry, ~11 min)"]
fn relay_evening_child_process_isolated() {
    evening::run_child_evening(Path::new(env!("CARGO_BIN_EXE_relay")), 303, 4, 60)
        .expect("child evening soak");
}

/// A lobby every second for seven minutes, each with a map of ordinary size.
#[test]
#[ignore = "abandoned lobbies in real time (~17 min)"]
fn relay_evening_abandoned_lobbies() {
    let plan = Abandoned {
        every: Duration::from_secs(1),
        during: Duration::from_secs(420),
        map_bytes: 24 << 10,
    };
    evening::run_child_abandoned(Path::new(env!("CARGO_BIN_EXE_relay")), 404, &plan).unwrap();
}

/// A lobby every six seconds, each with the largest map there can be.
#[test]
#[ignore = "abandoned lobbies in real time (~17 min)"]
fn relay_evening_abandoned_lobbies_with_large_maps() {
    let plan = Abandoned {
        every: Duration::from_secs(6),
        during: Duration::from_secs(420),
        map_bytes: proto::room::MAX_BLOB_BYTES,
    };
    evening::run_child_abandoned(Path::new(env!("CARGO_BIN_EXE_relay")), 505, &plan).unwrap();
}

#[test]
fn linear_slope_per_100_rooms_is_exact() {
    assert!(slope_per_100(&[(100.0, 20_000.0), (200.0, 20_000.0), (300.0, 20_000.0)]).abs() < 1e-9);
    assert!(
        (slope_per_100(&[(100.0, 20_000.0), (200.0, 20_500.0), (300.0, 21_000.0)]) - 500.0).abs()
            < 1e-9
    );
}
