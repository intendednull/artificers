//! LLM and bot interface over the sim (tech §5): observation builder (§5.2), action schema and
//! controllers that compile macro actions to `sim::TickInput`s (§5.3), aim preview and bots.
//!
//! Embedded by both `harness` (headless seats) and `client` (offline bots, the browser bridge of
//! §5.6), which is why it is not part of `harness`.
//!
//! # Status (U0)
//!
//! Empty. Track E (E1) fills it once track A2 lands wizards and the turn machine.
