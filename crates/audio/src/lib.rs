//! Bevy-free audio director (tech §11.2, UA Part II): turns [`sim::SimEvent`]s,
//! [`sim::TickStats`], UI cues and the camera view into backend-agnostic commands, enforcing
//! voice caps, stealing, rate limits, ducking and buses. View-side only: nothing here feeds back
//! into the sim.
//!
//! # Status
//!
//! Crate stub (contract change for track G1). The director, its `audio.ron` director section and
//! the null backend land with G1; the WebAudio backend lives in `client` (G2).
