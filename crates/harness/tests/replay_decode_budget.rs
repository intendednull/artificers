//! M1: a small hostile `.artreplay` must not balloon the heap before the §5 caps reject it.
//!
//! A counting global allocator (this test binary only; `proto` forbids `unsafe_code`, which a
//! `GlobalAlloc` impl needs) records the peak live heap while `decode_replay_file` handles 4 MiB
//! files packed with the smallest possible log entries. The counter does not override `realloc`,
//! so the default `alloc + copy + dealloc` keeps both buffers live while a `Vec` grows: the peak
//! is the conservative "realloc had to copy" figure.
//!
//! The hostile bodies are spliced from raw postcard bytes (the replay body ends with the log and
//! then `turn_hashes`), so the hostile `ReplayFile` never exists in this process.

use std::alloc::{GlobalAlloc, Layout, System};
use std::mem::size_of;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use proto::replay_file::{
    MAX_REPLAY_DECODE_BYTES, MAX_REPLAY_FILE_BYTES, REPLAY_FILE_FLAGS, REPLAY_FILE_FORMAT,
    REPLAY_HEADER_LEN, REPLAY_MAGIC, REPLAY_TRAILER_LEN, ReplayFile, ReplayFileError,
    decode_replay_file, encode_replay_file, xxh3_64,
};
use proto::{Ctl, Frames, LogEntry};
use sim::SeatId;

struct Counting;

static CURRENT: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

// SAFETY: forwards every call unchanged to `System`; only adds relaxed counters.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let now = CURRENT.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
        PEAK.fetch_max(now, Ordering::Relaxed);
        // SAFETY: same contract as the caller's.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        CURRENT.fetch_sub(layout.size(), Ordering::Relaxed);
        // SAFETY: `ptr` came from `System.alloc` with this `layout`.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

/// Serialises measurements when tests share a process (`cargo test` threads).
static MEASURE: Mutex<()> = Mutex::new(());

const MIB: f64 = 1024.0 * 1024.0;

/// Real heap allowed for a budgeted decode: the budget (charged capacity) plus the old buffer a
/// growing `Vec` holds during a copying `realloc` (at most half the budget), plus 1 MiB for the
/// fixed parts of the file.
const PEAK_BOUND: usize = MAX_REPLAY_DECODE_BYTES + MAX_REPLAY_DECODE_BYTES / 2 + (1 << 20);

/// Peak heap growth (bytes above the level at entry) while `f` runs.
fn peak_growth<R>(f: impl FnOnce() -> R) -> (R, usize) {
    let base = CURRENT.load(Ordering::Relaxed);
    PEAK.store(base, Ordering::Relaxed);
    let r = f();
    (r, PEAK.load(Ordering::Relaxed).saturating_sub(base))
}

fn fixture() -> ReplayFile {
    let bytes = include_bytes!("../../../tests/replays/legacy/sim18-apothecary.artreplay");
    decode_replay_file(bytes, &mut |_, _| Ok(())).expect("fixture decodes")
}

fn body_of(bytes: &[u8]) -> &[u8] {
    &bytes[REPLAY_HEADER_LEN..bytes.len() - REPLAY_TRAILER_LEN]
}

/// The fixture's body with `log` set to `log`, `turn_hashes` emptied, and the trailing
/// `turn_hashes` length (0) stripped.
fn body_with_log(log: Vec<LogEntry>) -> Vec<u8> {
    let mut f = fixture();
    f.replay.log = log;
    f.replay.turn_hashes.clear();
    let bytes = encode_replay_file(&f).expect("valid file encodes");
    let mut body = body_of(&bytes).to_vec();
    assert_eq!(body.pop(), Some(0), "turn_hashes length");
    body
}

/// Postcard bytes of one log entry: the fixture body with `[entry]` minus the body with `[]`.
fn entry_bytes(entry: LogEntry) -> Vec<u8> {
    let empty = body_with_log(Vec::new());
    let one = body_with_log(vec![entry]);
    let prefix = &empty[..empty.len() - 1];
    assert_eq!(&one[..prefix.len()], prefix);
    assert_eq!(one[prefix.len()], 1, "log length 1");
    one[prefix.len() + 1..].to_vec()
}

fn varint(mut n: usize, out: &mut Vec<u8>) {
    while n >= 0x80 {
        out.push((n as u8) | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
}

/// A container whose log is `head ++ varint(count) ++ item * count ++ tail`, where `head` is the
/// log's own length prefix and leading bytes (empty: `item`s are the log entries themselves).
fn hostile(head: &[u8], count: usize, item: &[u8], tail: &[u8]) -> Vec<u8> {
    let mut body = body_with_log(Vec::new());
    body.pop(); // log length 0
    if head.is_empty() {
        varint(count, &mut body);
    } else {
        body.push(1);
        body.extend_from_slice(head);
        varint(count, &mut body);
    }
    for _ in 0..count {
        body.extend_from_slice(item);
    }
    body.extend_from_slice(tail);
    body.push(0); // turn_hashes
    let mut out = Vec::with_capacity(body.len() + REPLAY_HEADER_LEN + REPLAY_TRAILER_LEN);
    out.extend_from_slice(&REPLAY_MAGIC);
    out.extend_from_slice(&REPLAY_FILE_FORMAT.to_le_bytes());
    out.extend_from_slice(&REPLAY_FILE_FLAGS.to_le_bytes());
    out.extend_from_slice(&u32::try_from(body.len()).unwrap().to_le_bytes());
    out.extend_from_slice(&body);
    let sum = xxh3_64(&out);
    out.extend_from_slice(&sum.to_le_bytes());
    assert!(out.len() <= MAX_REPLAY_FILE_BYTES, "{} bytes", out.len());
    out
}

/// `amplified` is the in-memory size the hostile file declares (what plain postcard would hold
/// at the end, before `Vec` slack); it must exceed the budget so the case proves something.
fn assert_bounded(label: &str, bytes: &[u8], amplified: usize) {
    let _guard = MEASURE.lock().unwrap_or_else(|e| e.into_inner());
    assert!(
        amplified > MAX_REPLAY_DECODE_BYTES,
        "{label}: construction no longer amplifies ({amplified} B)"
    );
    let (result, peak) = peak_growth(|| decode_replay_file(bytes, &mut |_, _| Ok(())));
    println!(
        "M1 {label}: file {} B, unbudgeted would hold >= {:.1} MiB; decode peak {:.1} MiB \
         (bound {:.1} MiB) -> {:?}",
        bytes.len(),
        amplified as f64 / MIB,
        peak as f64 / MIB,
        PEAK_BOUND as f64 / MIB,
        result.as_ref().map(|_| ()),
    );
    assert_eq!(
        result.map(|_| ()),
        Err(ReplayFileError::DecodeBudgetExceeded {
            budget: MAX_REPLAY_DECODE_BYTES
        }),
        "{label}"
    );
    assert!(peak < PEAK_BOUND, "{label}: peak {peak} B");
    assert!(peak < amplified, "{label}: peak {peak} B");
}

#[test]
fn log_of_ctl_forfeit_entries_is_bounded() {
    let forfeit = entry_bytes(LogEntry::Ctl(Ctl::Forfeit(SeatId(0))));
    let n = 1_350_000;
    assert_bounded(
        "1.35M Ctl::Forfeit log entries",
        &hostile(&[], n, &forfeit, &[]),
        n * size_of::<LogEntry>(),
    );
}

#[test]
fn log_of_empty_bundles_is_bounded() {
    let bundle = entry_bytes(LogEntry::Bundle {
        first_tick: 0,
        ctl: Vec::new(),
        inputs: Vec::new(),
    });
    // first_tick 0, ctl len 0, inputs len 0
    assert_eq!(bundle[1..], [0, 0, 0]);
    let n = 1_000_000;
    assert_bounded(
        "1M empty Bundle log entries",
        &hostile(&[], n, &bundle, &[]),
        n * size_of::<LogEntry>(),
    );
}

#[test]
fn bundle_with_millions_of_empty_frames_is_bounded() {
    let one = entry_bytes(LogEntry::Bundle {
        first_tick: 0,
        ctl: Vec::new(),
        inputs: vec![Frames(Vec::new())],
    });
    // tag, first_tick 0, ctl len 0, inputs len 1, Frames([]) = len 0
    let (head, frames) = (&one[..3], &one[4..]);
    assert_eq!(one[3], 1);
    assert_eq!(frames, [0]);
    let n = 4_000_000;
    assert_bounded(
        "one Bundle with 4M empty Frames",
        &hostile(head, n, frames, &[]),
        n * size_of::<Frames>(),
    );
}

/// A legitimate file decodes as before and its decode heap stays small.
#[test]
fn legacy_fixture_decode_heap_is_small() {
    let _guard = MEASURE.lock().unwrap_or_else(|e| e.into_inner());
    let bytes = include_bytes!("../../../tests/replays/legacy/sim18-apothecary.artreplay");
    let (decoded, peak) = peak_growth(|| decode_replay_file(bytes, &mut |_, _| Ok(())));
    let decoded = decoded.expect("fixture decodes");
    println!("M1 legacy SIM 18 fixture: decode peak {peak} B");
    assert_eq!(decoded.sim_version, 18);
    assert_eq!(decoded.replay.log.len(), 700);
    assert!(peak < 1 << 20, "fixture decode peaked at {peak} B");
}

/// The heaviest legitimately shaped file (the fixture's turn-based log repeated up to
/// `MAX_REPLAY_TICKS`, the rest of the 4 MiB filled with a level and two skin blobs) still
/// decodes, and this is the real heap it needs.
#[test]
fn longest_legit_shaped_replay_decodes() {
    use proto::BlobHash;
    use proto::replay_file::{MAX_EMBEDDED_BLOB_BYTES, MAX_REPLAY_TICKS};

    let _guard = MEASURE.lock().unwrap_or_else(|e| e.into_inner());
    let mut file = fixture();
    let ticks: u32 = file
        .replay
        .log
        .iter()
        .map(|e| match e {
            LogEntry::Input { frames, .. } => frames.0.iter().map(|&(_, run)| u32::from(run)).sum(),
            _ => 0,
        })
        .sum();
    let one = std::mem::take(&mut file.replay.log);
    for _ in 0..MAX_REPLAY_TICKS / ticks {
        file.replay.log.extend(one.iter().cloned());
    }
    let log_only = encode_replay_file(&file)
        .expect("log-only file encodes")
        .len();
    let each = ((MAX_REPLAY_FILE_BYTES - log_only - 128) / 3).min(MAX_EMBEDDED_BLOB_BYTES);
    let blob = |salt: u8| -> (BlobHash, Vec<u8>) {
        let data: Vec<u8> = (0..each).map(|i| (i as u8) ^ salt).collect();
        (BlobHash::of(&data), data)
    };
    let (level, skin0, skin1) = (blob(1), blob(2), blob(3));
    file.replay.start.level = level.0;
    file.replay.start.seats[0].skin = Some(skin0.0);
    file.replay.start.seats[1].skin = Some(skin1.0);
    file.replay.blobs = vec![level, skin0, skin1];
    file.replay.blobs.sort_by_key(|(h, _)| *h);
    let bytes = encode_replay_file(&file).expect("legit-shaped file encodes");
    drop(file);

    let (decoded, peak) = peak_growth(|| decode_replay_file(&bytes, &mut |_, _| Ok(())));
    let decoded = decoded.expect("legit-shaped file decodes");
    println!(
        "M1 longest legit-shaped replay: {} log entries, file {} B, decode peak {:.1} MiB",
        decoded.replay.log.len(),
        bytes.len(),
        peak as f64 / MIB
    );
    assert!(peak < PEAK_BOUND, "peak {peak} B");
}
