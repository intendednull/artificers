//! ARRP 1 predates spell titles. Decode its exact layout once, including
//! seats embedded inside control messages. No retry on malformed input.
use super::*;
use sim::{
    MatchStart, STANDARD_SLOTS, SeatStart, SpellRef, TombstoneMask, ULTIMATE_SLOTS, UtilityId,
    init::repair_legacy_text,
};

#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize))]
pub(super) struct File {
    sim_version: u32,
    content_hash: u64,
    summary: ReplaySummary,
    replay: OldReplay,
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct OldReplay {
    sim_id: u64,
    start: Start,
    blobs: Vec<(BlobHash, Vec<u8>)>,
    log: Vec<Entry>,
    turn_hashes: Vec<crate::TurnHash>,
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct Start {
    seed: u64,
    config: MatchConfig,
    level: BlobHash,
    seats: Vec<UnnamedSeat>,
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize, Clone))]
struct UnnamedSeat {
    team: TeamId,
    artificers: u8,
    spellbook: (
        String,
        [SpellRef; STANDARD_SLOTS],
        [SpellRef; ULTIMATE_SLOTS],
        UtilityId,
    ),
    tombstone: TombstoneMask,
    skin: Option<BlobHash>,
}

// Preserve postcard's enum indices. Nested start records are structurally
// illegal in both formats and go through the same structural rejection.
#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize))]
enum Entry {
    Start(Start),
    Input {
        seat: SeatId,
        turn: crate::Turn,
        frames: crate::Frames,
    },
    Ctl(Control),
    OpenStart {
        epoch: u32,
        start: Start,
    },
    Bundle {
        first_tick: u32,
        ctl: Vec<Control>,
        inputs: Vec<crate::Frames>,
    },
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize))]
enum Control {
    Forfeit(SeatId),
    SeatLeft(SeatId),
    Concede(SeatId),
    SeatJoined {
        seat: SeatId,
        start: Box<UnnamedSeat>,
        at: Option<(u16, u16)>,
    },
}

impl UnnamedSeat {
    fn upgrade(self, i: u8) -> SeatStart {
        let (mut name, spells, ultimates, swift) = self.spellbook;
        // The previous sequencer used an empty title on an unassigned book.
        if name.is_empty() {
            name = "Codex".into();
        } else if !Spellbook::display_name_ok(&name) {
            repair_legacy_text(
                &mut name,
                Spellbook::NAME_MAX,
                &format!("Codex {}", u16::from(i) + 1),
            );
        }
        SeatStart {
            team: self.team,
            artificers: self.artificers,
            skin: self.skin,
            tombstone: self.tombstone,
            spellbook: Spellbook {
                name,
                spells,
                ultimates,
                swift,
                spell_names: Default::default(),
            },
        }
    }
}

impl Start {
    fn upgrade(self) -> MatchStart {
        // Keep at most one excess seat, enough to trigger the ordinary count error.
        let seats = self
            .seats
            .into_iter()
            .take(usize::from(MAX_SEATS) + 1)
            .enumerate()
            .map(|(i, s)| s.upgrade(i as u8))
            .collect();
        MatchStart {
            seed: self.seed,
            config: self.config,
            level: self.level,
            seats,
        }
    }
}

impl Control {
    fn upgrade(self) -> Ctl {
        match self {
            Self::Forfeit(s) => Ctl::Forfeit(s),
            Self::SeatLeft(s) => Ctl::SeatLeft(s),
            Self::Concede(s) => Ctl::Concede(s),
            Self::SeatJoined { seat, start, at } => Ctl::SeatJoined {
                seat,
                start: Box::new(start.upgrade(seat.0)),
                at,
            },
        }
    }
}

impl Entry {
    fn upgrade(self) -> LogEntry {
        match self {
            Self::Start(s) => LogEntry::Start(s.upgrade()),
            Self::OpenStart { epoch, start } => LogEntry::OpenStart {
                epoch,
                start: start.upgrade(),
            },
            Self::Input { seat, turn, frames } => LogEntry::Input { seat, turn, frames },
            Self::Ctl(c) => LogEntry::Ctl(c.upgrade()),
            Self::Bundle {
                first_tick,
                ctl,
                inputs,
            } => LogEntry::Bundle {
                first_tick,
                ctl: ctl.into_iter().map(Control::upgrade).collect(),
                inputs,
            },
        }
    }
}

impl File {
    /// Decode metering already paid for the old seats. Reserve the extra
    /// pointer, title array and fallback name before allocating any of them.
    pub(super) fn upgrade_cost(&self) -> usize {
        let joins = |c: &Control| usize::from(matches!(c, Control::SeatJoined { .. }));
        let count = self
            .replay
            .log
            .iter()
            .fold(self.replay.start.seats.len(), |n, e| {
                n.saturating_add(match e {
                    Entry::Start(s) | Entry::OpenStart { start: s, .. } => s.seats.len(),
                    Entry::Ctl(c) => joins(c),
                    Entry::Bundle { ctl, .. } => ctl.iter().map(joins).sum(),
                    Entry::Input { .. } => 0,
                })
            });
        count.saturating_mul(size_of::<[String; sim::SLOTS]>() + size_of::<usize>() + 16)
    }

    pub(super) fn upgrade(self) -> ReplayFile {
        let mut summary = self.summary;
        repair_legacy_text(&mut summary.map_title, MAX_MAP_TITLE_CHARS, "Map");
        for s in &mut summary.seats {
            repair_legacy_text(&mut s.name, MAX_SEAT_NAME_CHARS, "Guest");
            repair_legacy_text(&mut s.spellbook_name, MAX_BOOK_NAME_CHARS, "Codex");
        }
        for detail in summary
            .cast_highlights
            .iter_mut()
            .map(|h| &mut h.detail)
            .chain(summary.moments.iter_mut().map(|m| &mut m.detail))
        {
            repair_legacy_text(detail, MAX_DETAIL_CHARS, "");
        }
        ReplayFile {
            sim_version: self.sim_version,
            content_hash: self.content_hash,
            summary,
            replay: Replay {
                sim_id: self.replay.sim_id,
                start: self.replay.start.upgrade(),
                blobs: self.replay.blobs,
                log: self.replay.log.into_iter().map(Entry::upgrade).collect(),
                turn_hashes: self.replay.turn_hashes,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unnamed_bundle_and_separate_join_keep_their_recipes_and_repair_old_titles() {
        let bytes = include_bytes!("../../../../tests/replays/legacy/sim18-apothecary.artreplay");
        let body = &bytes[REPLAY_HEADER_LEN..bytes.len() - REPLAY_TRAILER_LEN];
        let mut file: File = postcard::from_bytes(body).unwrap();
        file.replay.start.seats[0].spellbook.0 = "  ".into();
        file.summary.map_title = "A\u{202e}B".into();
        let mut seat = file.replay.start.seats[1].clone();
        seat.spellbook.0 = "Ki\u{200b}ndling".into();
        let join = || Control::SeatJoined {
            seat: SeatId(0),
            start: Box::new(seat.clone()),
            at: Some((15, 20)),
        };
        file.replay.log = vec![
            Entry::Ctl(join()),
            Entry::Bundle {
                first_tick: 0,
                ctl: vec![join()],
                inputs: vec![],
            },
        ];
        let bytes = postcard::to_allocvec(&file).unwrap();
        let upgraded =
            decode_budgeted_body(UNNAMED_FORMAT, &bytes, MAX_REPLAY_DECODE_BYTES).unwrap();
        assert_eq!(upgraded.replay.start.seats[0].spellbook.name, "Codex 1");
        assert_eq!(upgraded.summary.map_title, "AB");
        let [LogEntry::Ctl(c), LogEntry::Bundle { ctl, .. }] = upgraded.replay.log.as_slice()
        else {
            panic!()
        };
        assert_eq!(c, &ctl[0]);
        let Ctl::SeatJoined { start, at, .. } = c else {
            panic!()
        };
        assert_eq!(start.spellbook.name, "Kindling");
        assert_eq!(start.spellbook.spells, seat.spellbook.1);
        assert!(!start.spellbook.has_spell_names());
        assert_eq!(*at, Some((15, 20)));
        validate_replay_structure(&upgraded).unwrap();
    }
}
