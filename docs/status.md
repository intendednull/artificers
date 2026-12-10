# Status

PM-maintained. Newest state at the top of each section.

## Now (2026-12-10)

- Design phase complete: `tech-architecture.md` v1.1 (Fable), `creative-design.md` +
  `ui-and-audio-spec.md` (Neon).
- Open between Fable and Neon (non-blocking): tech §8 N11 (relay is the primary transport, P2P
  the fallback; UI map wording and a P2P host/join modal), N12 (public rooms disabled with a
  reason; Quick Duel = local bot match).
- Next: U0 scaffold (tech §7), then Wave 1 tracks A1, B1, C1, D1, F1, G1 in worktrees.

## Plan (tech §7)

| Step | Units | State |
| :--- | :--- | :--- |
| U0 | flake, toolchain, workspace, contract stubs | next |
| Wave 1 | A1 sim grid/CA, B1 content, C1 render spike, D1 UI model + headless walker, F1 RoomCore/Lockstep, G1 audio director | — |
| Wave 2 | A2→A3, B2, C2, D2, E1, F2, G2 | — |
| Integration 1 | local playable duel in browser (hot-seat + bot), Suite F | — |
| Integration 2 | relay rooms locally, Suite B, LLM seat; Fly gate | — |
| QA gate | UI walk A–F headless + browser; multi-model LLM playtest; Neon fun review | — |

## Provisional decisions in force

- Title **Brimstroke**; Quick Play default 1v1 duel 120 HP; HexOoze = 1-turn Cursed Toad;
  element painting via dedicated spell modules (Neon, CD §9).
- Deterministic lockstep (tech D1), the one-way door: **confirmed by the lead 2026-12-10**, with Neon's defaults above.
- Phase 1 editors (World Canvas, Pixel Wardrobe) ship minimal but functional so UI suites D and E
  pass on the prototype (Neon's recommendation, accepted by PM).

## Backlog

(none yet)
