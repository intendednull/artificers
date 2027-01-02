//! Bounded, sequence-addressable storage: the last minutes of real-time rooms, and the whole log of
//! a turn-based match.
use crate::room::{Phase, RoomCore};
use crate::{LogEntry, Seq, room_live::LiveLogItem};
use serde::{
    Deserialize, Deserializer, Serialize, Serializer,
    de::{DeserializeOwned, SeqAccess, Visitor},
};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};

pub const PAGE_BYTES: usize = 16 << 10;
pub const ROOM_BYTES: usize = 768 << 10;
pub const ADDRESS_BYTES: usize = 4 << 20;
pub const SERVER_BYTES: usize = 12 << 20;
const MAX_PAGES: usize = ROOM_BYTES / PAGE_BYTES;
// A page charge includes room for the entire page directory, even after
// shrinking back to a single page. A full directory rounds up to 64 slots.
const DATA: usize = PAGE_BYTES - 1024;
const _: () = assert!(64 * size_of::<Page>() <= PAGE_BYTES - DATA);

/// Address and optional wider prefix, supplied by the host. Never transferred.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Origin {
    pub address: u64,
    pub prefix: Option<u64>,
}

impl RoomCore {
    /// Charge an adopted room now, or the first live phase of a new room.
    pub fn account_history(&mut self, pool: Pool, origin: Option<Origin>) {
        self.history_account = Some((pool, origin));
        self.attach_history();
    }

    pub(crate) fn attach_history(&mut self) {
        if let Phase::Live(l) = &mut self.phase
            && let Some((pool, origin)) = self.history_account.take()
        {
            l.ring.attach(&pool, origin, l.open_session);
        }
    }
}

// Entries grow from the front, their two-byte end offsets from the back.
// One directory lookup per replay page, no linear skip over earlier inputs.
#[derive(Clone)]
struct Page {
    data: Box<[u8; DATA]>,
    first: Seq,
    skip: u16,
    count: u16,
}

impl Page {
    fn new(first: Seq) -> Self {
        Self {
            data: Box::new([0; DATA]),
            first,
            skip: 0,
            count: 0,
        }
    }
    fn offset(&self, i: u16) -> usize {
        if i == 0 {
            return 0;
        }
        let p = DATA - 2 * usize::from(i);
        u16::from_le_bytes([self.data[p], self.data[p + 1]]) as usize
    }
    fn append(&mut self, bytes: &[u8]) -> bool {
        let pos = self.offset(self.count);
        let end = pos + bytes.len();
        let Some(index) = DATA.checked_sub((usize::from(self.count) + 1) * 2) else {
            return false;
        };
        if end > index {
            return false;
        }
        self.data[pos..end].copy_from_slice(bytes);
        self.data[index..index + 2].copy_from_slice(&(end as u16).to_le_bytes());
        self.count += 1;
        true
    }
    fn next(&self) -> Seq {
        self.first.saturating_add(self.count.into())
    }
    fn iter<T: DeserializeOwned>(&self, from: Seq) -> impl Iterator<Item = T> + '_ {
        let start = from
            .saturating_sub(self.first)
            .max(self.skip.into())
            .min(self.count.into()) as u16;
        (start..self.count).map(|i| {
            // Only complete entries written by encode are in a page.
            let bytes = &self.data[self.offset(i)..self.offset(i + 1)];
            crate::decode(bytes).expect("stored log entry")
        })
    }
}

/// The log of a turn-based match, in the same pages. Nothing in it ever goes: a page that comes back
/// reads it from the start. So the room ends a match that outgrows its limit.
#[derive(Clone, Default)]
pub(crate) struct TurnLog {
    pages: Vec<Page>,
    len: usize,
}
impl std::fmt::Debug for TurnLog {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TurnLog").field("len", &self.len).finish()
    }
}
impl TurnLog {
    /// `false` if the entry would need a page beyond `limit`, or is larger than one. Then nothing changes.
    #[must_use]
    pub(crate) fn push(&mut self, entry: &LogEntry, limit: usize) -> bool {
        let bytes = crate::encode(entry);
        if bytes.is_empty() || bytes.len() > DATA - 2 {
            return false;
        }
        if !self.pages.last_mut().is_some_and(|p| p.append(&bytes)) {
            if self.bytes() + PAGE_BYTES > limit {
                return false;
            }
            let mut page = Page::new(self.len as Seq);
            if !page.append(&bytes) {
                return false;
            }
            self.pages.push(page);
        }
        self.len += 1;
        true
    }
    pub(crate) fn len(&self) -> usize {
        self.len
    }
    pub(crate) fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub(crate) fn iter(&self, from: usize) -> impl Iterator<Item = LogEntry> + '_ {
        let from = Seq::try_from(from).unwrap_or(Seq::MAX);
        let start = self.pages.partition_point(|p| p.next() <= from);
        self.pages[start..].iter().flat_map(move |p| p.iter(from))
    }
    pub(crate) fn bytes(&self) -> usize {
        self.pages.len() * PAGE_BYTES
    }
}

// In a handoff it is the sequence of entries that it always was.
impl Serialize for TurnLog {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeSeq;
        let mut seq = s.serialize_seq(Some(self.len))?;
        for entry in self.iter(0) {
            seq.serialize_element(&entry)?;
        }
        seq.end()
    }
}
impl<'de> Deserialize<'de> for TurnLog {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Entries;
        impl<'de> Visitor<'de> for Entries {
            type Value = TurnLog;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("match log")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<TurnLog, A::Error> {
                use serde::de::Error;
                let mut log = TurnLog::default();
                while let Some(entry) = seq.next_element::<LogEntry>()? {
                    if !log.push(&entry, crate::room::MAX_MOVED_TURN_LOG_BYTES) {
                        return Err(A::Error::custom("invalid log entry"));
                    }
                }
                Ok(log)
            }
        }
        d.deserialize_seq(Entries)
    }
}

#[derive(Clone, Default)]
pub(crate) struct Packed {
    pages: VecDeque<Page>,
    pub(crate) len: usize,
}
impl std::fmt::Debug for Packed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Packed").field("len", &self.len).finish()
    }
}
impl Packed {
    fn drop_page(&mut self) {
        if let Some(p) = self.pages.pop_front() {
            self.len -= usize::from(p.count - p.skip);
        }
        if self.len == 0 {
            self.pages = VecDeque::new();
        }
    }
    fn pop(&mut self) {
        if let Some(p) = self.pages.front_mut() {
            if p.count - p.skip == 1 {
                self.drop_page();
            } else {
                p.skip += 1;
                self.len -= 1;
            }
        }
    }
    fn append(&mut self, bytes: &[u8]) -> bool {
        if self.pages.back_mut().is_some_and(|p| p.append(bytes)) {
            self.len += 1;
            true
        } else {
            false
        }
    }
    fn new_page(&mut self, seq: Seq, bytes: &[u8]) {
        let mut p = Page::new(seq);
        assert!(p.append(bytes));
        self.len += 1;
        // A cloned directory may have a non-power-of-two capacity.
        if self.pages.len() == self.pages.capacity() && self.pages.len() > 32 {
            self.pages.reserve_exact(MAX_PAGES - self.pages.len());
        }
        self.pages.push_back(p);
        debug_assert!(self.pages.capacity() <= 64);
    }
    fn first(&self) -> Option<Seq> {
        self.pages
            .front()
            .map(|p| p.first.saturating_add(p.skip.into()))
    }
    fn iter(&self, from: Seq) -> impl Iterator<Item = LiveLogItem> + '_ {
        let start = self.pages.partition_point(|p| p.next() <= from);
        self.pages.range(start..).flat_map(move |p| p.iter(from))
    }
}

// The handoff is still a sequence of LiveLogItem, streamed one item at a time.
impl Serialize for Packed {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeSeq;
        let mut seq = s.serialize_seq(Some(self.len))?;
        for item in self.iter(0) {
            seq.serialize_element(&item)?;
        }
        seq.end()
    }
}
impl<'de> Deserialize<'de> for Packed {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Items;
        impl<'de> Visitor<'de> for Items {
            type Value = Packed;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("live history")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Packed, A::Error> {
                use serde::de::Error;
                let mut result = Packed::default();
                let mut n = 0;
                while let Some(item) = seq.next_element::<LiveLogItem>()? {
                    n += 1;
                    if n > crate::LIVE_LOG_RING_BUNDLES + 2
                        || result.pages.back().is_some_and(|p| p.next() != item.seq)
                    {
                        return Err(A::Error::custom("invalid history sequence"));
                    }
                    let bytes = crate::encode(&item);
                    if bytes.is_empty() || bytes.len() > DATA - 2 {
                        return Err(A::Error::custom("invalid history entry"));
                    }
                    if !result.append(&bytes) {
                        if result.pages.len() == MAX_PAGES {
                            result.drop_page();
                        }
                        result.new_page(item.seq, &bytes);
                    }
                }
                Ok(result)
            }
        }
        d.deserialize_seq(Items)
    }
}

/// Shared only by rooms on this host. The map owns the pages, so lending a
/// page to another room first returns the old allocation, even during a move.
#[derive(Clone, Default)]
pub struct Pool(Arc<Mutex<Store>>);
impl std::fmt::Debug for Pool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Pool")
    }
}
#[derive(Default)]
struct Store {
    next: u64,
    streams: BTreeMap<u64, Stream>,
}
struct Stream {
    origin: Option<Origin>,
    lab: bool,
    data: Packed,
}
#[derive(Debug)]
struct Lease {
    pool: Pool,
    id: u64,
}
impl Drop for Lease {
    fn drop(&mut self) {
        self.pool.lock().streams.remove(&self.id);
    }
}
impl Pool {
    fn lock(&self) -> std::sync::MutexGuard<'_, Store> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn bytes(&self) -> usize {
        self.lock()
            .streams
            .values()
            .map(|s| s.data.pages.len() * PAGE_BYTES)
            .sum()
    }
}

impl Store {
    /// Called only when crossing a page boundary. Apply the tightest scope
    /// first. Keep a recent page per room for snapshot tails.
    fn make_space(&mut self, id: u64) -> bool {
        let room = &self.streams[&id];
        if room.data.pages.len() >= MAX_PAGES {
            self.streams.get_mut(&id).unwrap().data.drop_page();
            return true;
        }
        let owner = room.origin;
        let prefix = owner.and_then(|o| o.prefix);
        let same_prefix =
            |o: Option<Origin>| prefix.is_some() && prefix == o.and_then(|o| o.prefix);
        let mut total = 0;
        let mut own = 0;
        let mut group = 0;
        for s in self.streams.values() {
            let n = s.data.pages.len();
            total += n;
            if s.origin == owner {
                own += n;
            }
            if same_prefix(s.origin) {
                group += n;
            }
        }
        // A transfer carries no address. Imported rooms share the machine
        // limit, and count as a single origin in the ordering below.
        let local = owner.is_some() && own >= ADDRESS_BYTES / PAGE_BYTES;
        let wide = group >= ADDRESS_BYTES / PAGE_BYTES;
        if !local && !wide && total < SERVER_BYTES / PAGE_BYTES {
            return true;
        }
        let eligible = |s: &Stream| {
            if local {
                s.origin == owner
            } else if wide {
                same_prefix(s.origin)
            } else {
                true
            }
        };
        let mut usage = BTreeMap::new();
        for s in self.streams.values().filter(|s| eligible(s)) {
            *usage.entry((s.lab, s.origin)).or_insert(0usize) += s.data.pages.len();
        }
        let victim = self
            .streams
            .iter()
            .filter(|(key, s)| {
                eligible(s) && (s.data.pages.len() > 1 || (**key == id && !s.data.pages.is_empty()))
            })
            .max_by_key(|(key, s)| {
                (
                    s.lab,
                    usage[&(s.lab, s.origin)],
                    s.data.pages.len(),
                    **key == id,
                )
            })
            .map(|(&k, _)| k);
        if let Some(k) = victim {
            self.streams.get_mut(&k).unwrap().data.drop_page();
            true
        } else {
            false
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct History {
    local: Packed,
    lease: Option<Lease>,
}
impl Clone for History {
    fn clone(&self) -> Self {
        Self::from(self.read(Clone::clone))
    }
}
impl From<Packed> for History {
    fn from(local: Packed) -> Self {
        Self { local, lease: None }
    }
}
impl History {
    pub(crate) fn attach(&mut self, pool: &Pool, origin: Option<Origin>, lab: bool) {
        if let Some(previous) = self.lease.take() {
            self.local = previous
                .pool
                .lock()
                .streams
                .remove(&previous.id)
                .unwrap()
                .data;
        }
        let mut store = pool.lock();
        let id = store.next;
        store.next += 1;
        store.streams.insert(
            id,
            Stream {
                origin,
                lab,
                data: Packed::default(),
            },
        );
        let mut data = std::mem::take(&mut self.local);
        // Import in sequence order, returning old pages as needed.
        while let Some(p) = data.pages.pop_front() {
            if !store.make_space(id) {
                break;
            }
            let h = &mut store.streams.get_mut(&id).unwrap().data;
            h.len += usize::from(p.count - p.skip);
            h.pages.push_back(p);
        }
        drop(store);
        self.lease = Some(Lease {
            pool: pool.clone(),
            id,
        });
    }
    pub(crate) fn read<T>(&self, f: impl FnOnce(&Packed) -> T) -> T {
        match &self.lease {
            None => f(&self.local),
            Some(l) => f(&l.pool.lock().streams[&l.id].data),
        }
    }
    pub(crate) fn clear(&mut self) {
        if let Some(l) = &self.lease {
            l.pool.lock().streams.get_mut(&l.id).unwrap().data = Packed::default();
        } else {
            self.local = Packed::default();
        }
    }
    pub(crate) fn push(&mut self, item: &LiveLogItem, cap: usize) {
        let bytes = crate::encode(item);
        if bytes.is_empty() || bytes.len() > DATA - 2 {
            self.clear();
            return;
        }
        let append = |d: &mut Packed| {
            while d.len >= cap {
                d.pop();
            }
            d.append(&bytes)
        };
        if let Some(l) = &self.lease {
            let mut store = l.pool.lock();
            if append(&mut store.streams.get_mut(&l.id).unwrap().data) {
                return;
            }
            if !store.make_space(l.id) {
                store.streams.get_mut(&l.id).unwrap().data = Packed::default();
                return;
            }
            store
                .streams
                .get_mut(&l.id)
                .unwrap()
                .data
                .new_page(item.seq, &bytes);
        } else {
            if append(&mut self.local) {
                return;
            }
            if self.local.pages.len() >= MAX_PAGES {
                self.local.drop_page();
            }
            self.local.new_page(item.seq, &bytes);
        }
    }
    pub(crate) fn len(&self) -> usize {
        self.read(|d| d.len)
    }
    pub(crate) fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub(crate) fn first(&self) -> Option<Seq> {
        self.read(Packed::first)
    }
    pub(crate) fn end(&self) -> Option<Seq> {
        self.read(|d| d.pages.back().map(Page::next))
    }
    pub(crate) fn has_start(&self) -> bool {
        self.read(|d| {
            d.iter(0)
                .next()
                .is_some_and(|i| matches!(i.entry, LogEntry::Start(_) | LogEntry::OpenStart { .. }))
        })
    }
    pub(crate) fn portion(&self, from: Seq, end: Seq, limit: usize) -> Option<Vec<LiveLogItem>> {
        self.read(|d| {
            if from < d.first()? {
                return None;
            }
            Some(
                d.iter(from)
                    .take(limit.min(d.len).min(end.saturating_sub(from) as usize))
                    .collect(),
            )
        })
    }
    pub(crate) fn bytes(&self) -> usize {
        self.read(|d| d.pages.len() * PAGE_BYTES)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A recorded match reads the same from pages, byte for byte: in a handoff, from any place on for
    /// whoever comes back, and as the whole log.
    #[test]
    fn a_recorded_match_reads_the_same_from_pages() {
        let file: &[u8] =
            include_bytes!("../../../tests/replays/legacy/sim18-apothecary.artreplay");
        let file = crate::replay_file::decode_replay_file(file, &mut |_, _| Ok(())).unwrap();
        let mut entries = vec![LogEntry::Start(file.replay.start)];
        // Many times over, for many pages.
        for _ in 0..20 {
            entries.extend(file.replay.log.iter().cloned());
        }
        let before = crate::encode(&entries);
        let log: TurnLog = crate::decode(&before).unwrap();
        assert!(log.pages.len() > 3, "{} pages", log.pages.len());
        assert_eq!(log.len(), entries.len());
        assert!(crate::encode(&log) == before);
        let mut pushed = TurnLog::default();
        assert!(entries.iter().all(|e| pushed.push(e, usize::MAX)));
        assert!(crate::encode(&pushed) == before);
        for from in (0..entries.len()).step_by(97).chain([entries.len()]) {
            let rest: Vec<LogEntry> = log.iter(from).collect();
            assert!(rest == entries[from..], "from {from}");
        }
        println!(
            "{} entries: {} bytes in a handoff, {} in pages, {} decoded",
            entries.len(),
            before.len(),
            log.bytes(),
            entries.iter().map(decoded_bytes).sum::<usize>()
        );
    }

    fn decoded_bytes(entry: &LogEntry) -> usize {
        let runs = match entry {
            LogEntry::Input { frames, .. } => frames.0.len(),
            _ => 0,
        };
        size_of::<LogEntry>() + runs * size_of::<(sim::TickInput, u16)>()
    }

    fn item(seq: Seq) -> LiveLogItem {
        LiveLogItem {
            seq,
            tick: seq * 2,
            entry: LogEntry::Bundle {
                first_tick: seq * 2,
                ctl: vec![],
                inputs: vec![],
            },
        }
    }

    #[test]
    fn handoffs_read_and_write_the_original_sequence() {
        let entries: Vec<_> = (123..4123).map(item).collect();
        let original = crate::encode(&entries);
        let mut packed: Packed = crate::decode(&original).unwrap();
        assert_eq!(crate::encode(&packed), original);
        for _ in 0..1523 {
            packed.pop();
        }
        let tail = crate::encode(&packed);
        let read: Vec<LiveLogItem> = crate::decode(&tail).unwrap();
        assert_eq!(
            crate::encode(&read),
            crate::encode(&entries[1523..].to_vec())
        );
    }

    fn fill(store: &mut Store, origin: u64, lab: bool, n: usize) -> u64 {
        let id = store.next;
        store.next += 1;
        let mut data = Packed::default();
        for i in 0..n as Seq {
            data.new_page(i, &crate::encode(&item(i)));
        }
        store.streams.insert(
            id,
            Stream {
                origin: Some(Origin {
                    address: origin,
                    prefix: None,
                }),
                lab,
                data,
            },
        );
        id
    }
    #[test]
    fn trim_labs_first_then_the_busiest_address_within_each_kind() {
        for lab in [false, true] {
            let mut store = Store::default();
            for addr in 1..=4 {
                for _ in 0..[5, 4, 4, 3][addr as usize - 1] {
                    fill(&mut store, addr, lab, MAX_PAGES);
                }
            }
            let next = fill(&mut store, 5, false, 0);
            assert!(store.make_space(next));
            let victim = store
                .streams
                .values()
                .find(|s| s.data.first() == Some(1))
                .unwrap();
            assert_eq!(victim.origin.unwrap().address, 1);
        }
        let mut store = Store::default();
        for _ in 0..5 {
            fill(&mut store, 1, false, MAX_PAGES);
        }
        let lab = fill(&mut store, 1, true, 16);
        let next = fill(&mut store, 1, false, 0);
        assert!(store.make_space(next));
        assert_eq!(store.streams[&lab].data.first(), Some(1));
    }
}
