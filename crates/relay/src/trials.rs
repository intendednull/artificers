//! Anonymous counts of Live Trials, to compare one set of rules with another: a line in the log for each trial,
//! and how many there were since this relay started for `/healthz`. What a line holds is up to
//! [`proto::TrialReport`]: nothing about who played, and no room code. `scripts/trial-counts.mjs` adds lines up.
use std::sync::atomic::{AtomicU64, Ordering};

use proto::{LiveRules, RoomCore, TrialReport};

#[derive(Default)]
pub struct Trials {
    played: [AtomicU64; LiveRules::ALL.len()],
}

impl Trials {
    pub fn count(&self, trial: &TrialReport) {
        let i = LiveRules::ALL.iter().position(|r| *r == trial.rules);
        if let Some(n) = i.and_then(|i| self.played.get(i)) {
            n.fetch_add(1, Ordering::Relaxed);
        }
        println!("relay: trial {trial}");
    }

    /// For a room that is about to go. Does nothing unless a trial still runs in it.
    pub fn abandoned(&self, room: &RoomCore) {
        if let Some(trial) = room.abandoned_trial() {
            self.count(&trial);
        }
    }
}

impl std::fmt::Display for Trials {
    /// `trials_standard=12 trials_leader=5`
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (i, (rules, n)) in LiveRules::ALL.iter().zip(&self.played).enumerate() {
            let gap = if i == 0 { "" } else { " " };
            write!(
                f,
                "{gap}trials_{}={}",
                rules.key(),
                n.load(Ordering::Relaxed)
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use proto::{TrialEnd, TrialWinner};

    use super::*;

    #[test]
    fn every_trial_counts_once_for_its_rules_and_its_line_names_nobody() {
        let trials = Trials::default();
        assert_eq!(trials.to_string(), "trials_standard=0 trials_leader=0");
        let trial = TrialReport {
            rules: LiveRules::Leader,
            seats: 4,
            players: 2,
            seconds: 97,
            end: TrialEnd::Won(TrialWinner::Idle),
            idle: 1,
            quits: 0,
            tally: Some(proto::LiveTally {
                knockouts: 12,
                taken: 4,
            }),
        };
        trials.count(&trial);
        trials.count(&TrialReport {
            rules: LiveRules::Standard,
            tally: None,
            ..trial
        });
        trials.count(&trial);
        assert_eq!(trials.to_string(), "trials_standard=1 trials_leader=2");
        assert_eq!(
            trial.to_string(),
            "rules=leader seats=4 players=2 seconds=97 end=idle_player idle=1 quits=0 knockouts=12 taken=4"
        );
    }
}
