//! E2: turn-file matches through the `sp` binary, the way an LLM at a shell plays them.

use std::path::{Path, PathBuf};
use std::process::Command;

fn sp(args: &[&str]) -> (i32, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_sp"))
        .args(args)
        .output()
        .expect("run sp");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.code().unwrap_or(-1), text)
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sp-match-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn state(dir: &Path) -> (String, String) {
    (
        std::fs::read_to_string(dir.join("log.jsonl")).unwrap(),
        std::fs::read_to_string(dir.join("trail.jsonl")).unwrap(),
    )
}

/// A scripted "LLM": tries fixed plans in order each turn until one is accepted.
fn play_scripted(dir: &Path, seat: Option<&str>, max_turns: usize) -> (usize, usize) {
    let d = dir.to_str().unwrap();
    let plans = [
        r#"{"steps":[{"cast":{"wand":3,"aim_deg":40,"power":0.9,"retreat":"flee"}}]}"#,
        r#"{"steps":[{"walk":{"dir":"right","px":10}},{"cast":{"wand":1,"aim_deg":15,"power":1.0}}]}"#,
        r#"["end_turn"]"#,
    ];
    let (mut turns, mut rejected) = (0, 0);
    for _ in 0..max_turns {
        let (code, obs) = sp(&["match", "observe", d, "--detail", "brief"]);
        assert_eq!(code, 0, "{obs}");
        if obs.contains("not your turn") || obs.contains("MATCH OVER") {
            break;
        }
        let mut accepted = false;
        for p in plans {
            let mut args = vec!["match", "act", d, "--plan", p];
            if let Some(s) = seat {
                args.extend(["--seat", s]);
            }
            let (code, out) = sp(&args);
            match code {
                0 => {
                    accepted = true;
                    turns += 1;
                    if out.contains("MATCH OVER") {
                        return (turns, rejected);
                    }
                    break;
                }
                1 => {
                    assert!(out.contains("REJECTED"), "{out}");
                    rejected += 1;
                }
                c => panic!("exit {c}: {out}"),
            }
        }
        assert!(accepted, "no plan accepted");
    }
    (turns, rejected)
}

#[test]
fn scripted_llm_plays_full_matches_vs_bot_on_both_maps() {
    for map in ["drowned_apothecary", "gallows_bridges"] {
        let dir = tmp(map);
        let d = dir.to_str().unwrap();
        let (code, out) = sp(&[
            "match",
            "new",
            d,
            "--map",
            map,
            "--seed",
            "4",
            "--seats",
            "llm,bot:easy",
            "--hp",
            "60",
        ]);
        assert_eq!(code, 0, "{out}");
        assert!(out.contains("NEXT: seat 1"), "{out}");
        let (turns, _) = play_scripted(&dir, None, 200);
        let (_, status) = sp(&["match", "status", d]);
        assert!(
            status.contains("MATCH OVER"),
            "{map}: not over after {turns} turns\n{status}"
        );
        let (code, out) = sp(&["match", "replay-check", d]);
        assert_eq!(code, 0, "{out}");
        // After the end, observe prints the result and nothing to act on.
        let (code, obs) = sp(&["match", "observe", d]);
        assert_eq!(code, 0, "{obs}");
        assert!(
            obs.starts_with("MATCH OVER") && !obs.contains("YOUR OPTIONS"),
            "{obs}"
        );
        let (code, table) = sp(&["match", "summarize", d]);
        assert_eq!(code, 0, "{table}");
        assert!(table.contains("Damage taken, by source:"), "{table}");
        assert!(
            table.contains("| ok |") && !table.contains("in progress"),
            "{table}"
        );
        let transcript = std::fs::read_to_string(dir.join("transcript.md")).unwrap();
        assert!(
            transcript.matches("## act seat 1").count() >= turns,
            "{map}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn observations_stay_within_token_targets() {
    let dir = tmp("tokens");
    let d = dir.to_str().unwrap();
    assert_eq!(sp(&["match", "new", d, "--seed", "2"]).0, 0);
    play_scripted(&dir, None, 3);
    for (detail, target) in [("brief", 800), ("standard", 3_500), ("full", 8_000)] {
        let (code, out) = sp(&["match", "observe", d, "--detail", detail]);
        assert_eq!(code, 0, "{out}");
        // The whole printout (facts, maps, options), chars/4 as E1 measures.
        let tokens = out.chars().count() / 4;
        assert!(tokens <= target, "{detail}: ~{tokens} tokens > {target}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn bad_plans_are_rejected_without_touching_the_match() {
    let dir = tmp("reject");
    let d = dir.to_str().unwrap();
    let (code, out) = sp(&["match", "new", d, "--seed", "9", "--seats", "llm,llm"]);
    assert_eq!(code, 0, "{out}");
    let first = if out.contains("NEXT: seat 1") {
        "1"
    } else {
        "2"
    };
    let other = if first == "1" { "2" } else { "1" };
    let before = state(&dir);
    let ok = r#"{"steps":[{"cast":{"wand":1,"aim_deg":45,"power":0.5}}]}"#;
    for (args, why) in [
        (vec!["--seat", other, "--plan", ok], "turn"),
        (vec!["--plan", ok], "--seat"),
        (vec!["--seat", first, "--plan", "{not json"], "JSON"),
        (
            vec!["--seat", first, "--plan", r#"{"steps":[]}"#],
            "at least one step",
        ),
        (
            vec![
                "--seat",
                first,
                "--plan",
                r#"["end_turn",{"wait":{"ticks":5}}]"#,
            ],
            "last step",
        ),
        (
            vec![
                "--seat",
                first,
                "--plan",
                r#"[{"move_to":{"x":9999,"y":5}}]"#,
            ],
            "off the",
        ),
        (
            vec![
                "--seat",
                first,
                "--plan",
                r#"[{"cast":{"wand":7,"aim_deg":0,"power":1}}]"#,
            ],
            "wand",
        ),
    ] {
        let mut a = vec!["match", "act", d];
        a.extend(args);
        let (code, out) = sp(&a);
        assert_eq!(code, 1, "{out}");
        assert!(
            out.contains("REJECTED") && out.contains(why),
            "{why}: {out}"
        );
        assert_eq!(state(&dir), before, "{why}: the match changed");
    }
    let meta = std::fs::read_to_string(dir.join("meta.json")).unwrap();
    assert!(meta.contains("\"rejected\""), "{meta}");
    // The right seat goes; then it is the other seat's turn.
    let (code, out) = sp(&["match", "act", d, "--seat", first, "--plan", ok]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains(&format!("NEXT: seat {other}")), "{out}");
    assert!(out.contains(&format!("--seat {other}")), "{out}");
    let (code, out) = sp(&["match", "act", d, "--seat", other, "--plan", ok]);
    assert_eq!(code, 0, "{out}");
    assert_eq!(sp(&["match", "replay-check", d]).0, 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn same_plans_give_the_same_log_and_trail() {
    let run = |name: &str| {
        let dir = tmp(name);
        let d = dir.to_str().unwrap();
        assert_eq!(
            sp(&[
                "match",
                "new",
                d,
                "--seed",
                "11",
                "--seats",
                "llm,bot:tactical"
            ])
            .0,
            0
        );
        play_scripted(&dir, None, 4);
        let s = state(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        s
    };
    let a = run("det-a");
    assert!(!a.1.is_empty());
    assert_eq!(a, run("det-b"));
}

#[test]
fn usage_errors_exit_2() {
    assert_eq!(sp(&["match"]).0, 2);
    assert_eq!(sp(&["match", "observe", "/nonexistent/sp-match"]).0, 2);
    let dir = tmp("usage");
    let d = dir.to_str().unwrap();
    assert_eq!(sp(&["match", "new", d, "--seats", "llm,robot"]).0, 2);
    assert_eq!(sp(&["match", "new", d, "--books", "nope,default"]).0, 2);
    let (code, rules) = sp(&["match", "rules"]);
    assert_eq!(code, 0);
    assert!(rules.contains("Plan JSON"));
}

/// `preview` rehearses a plan's moves and can look past 0.6 s; `act` reports each step's
/// displacement and where everyone settled once the turn resolved; file drivers are not shown
/// shell commands; example aims stay in 0..360.
#[test]
fn preview_and_act_report_where_you_really_end_up() {
    let dir = tmp("settle");
    let d = dir.to_str().unwrap();
    let (code, out) = sp(&[
        "match",
        "new",
        d,
        "--map",
        "gallows_bridges",
        "--seed",
        "5",
        "--seats",
        "llm,pass",
    ]);
    assert_eq!(code, 0, "{out}");
    let plan = r#"{"steps":[{"hover":{"dir":"up","ticks":20}},{"cast":{"wand":1,"aim_deg":30,"power":0.8,"allow_self_blast":true}}]}"#;
    let (code, pv) = sp(&["match", "preview", d, "--plan", plan, "--ticks", "120"]);
    assert_eq!(code, 0, "{pv}");
    assert!(pv.contains("your moves (rehearsed on a copy"), "{pv}");
    assert!(pv.contains("1. hover"), "{pv}");
    let (code, pv) = sp(&[
        "match", "preview", d, "--wand", "1", "--aim", "30", "--power", "0.8", "--ticks", "181",
    ]);
    assert_eq!(code, 2, "{pv}");
    let (code, obs) = sp(&["match", "observe", d, "--driver", "file"]);
    assert_eq!(code, 0, "{obs}");
    assert!(!obs.contains("sp match"), "{obs}");
    for aim in obs.split("\"aim_deg\":").skip(1) {
        let n: i32 = aim
            .split(|c: char| !c.is_ascii_digit() && c != '-')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert!((0..360).contains(&n), "{obs}");
    }
    let (code, out) = sp(&["match", "act", d, "--plan", plan]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("1. hover") && out.contains("moved ["), "{out}");
    assert!(out.contains("after your turn: W1 at ["), "{out}");
    let (_, obs) = sp(&["match", "observe", d]);
    assert!(obs.contains("settled:"), "{obs}");
    assert!(
        obs.contains("W2 stayed at") || obs.contains("W2 moved"),
        "{obs}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// QA2 N1/N9/N12: a turn's lines are in causal order (moved before cast, settled before the
/// next `to act`), the retreat says where it went (bounded), rounds are announced and a shot
/// that leaves the map says so.
#[test]
fn event_lines_are_causal_and_complete() {
    let dir = tmp("events");
    let d = dir.to_str().unwrap();
    let (code, out) = sp(&[
        "match",
        "new",
        d,
        "--map",
        "gallows_bridges",
        "--seed",
        "3",
        "--seats",
        "llm,pass",
    ]);
    assert_eq!(code, 0, "{out}");
    let (code, out) = sp(&[
        "match",
        "act",
        d,
        "--plan",
        r#"[{"walk":{"dir":"right","px":10}},{"cast":{"wand":1,"aim_deg":150,"power":1.0,"retreat":"right"}}]"#,
    ]);
    assert_eq!(code, 0, "{out}");
    let at = |needle: &str| {
        out.find(needle)
            .unwrap_or_else(|| panic!("no {needle:?} in:\n{out}"))
    };
    assert!(at("W1 moved [") < at("W1 cast wand 1"), "{out}");
    assert!(
        at("W1 cast wand 1") < at("W1's shot left the map at ["),
        "{out}"
    );
    assert!(at("left the map") < at("W1 retreated ["), "{out}");
    let settled = at("settled:");
    assert!(settled < at("W2 to act"), "{out}");
    assert!(out.contains("round 2 begins"), "{out}");
    // The retreat is bounded (RETREAT_MAX_PX = 72).
    let line = out.lines().find(|l| l.contains("W1 retreated")).unwrap();
    let xs: Vec<i32> = line
        .split('[')
        .skip(1)
        .filter_map(|x| x.split(',').next()?.parse().ok())
        .collect();
    assert!(xs.len() == 2 && (xs[1] - xs[0]).abs() <= 72, "{line}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Copies a recorded playtest match directory truncated to the first `log_lines` of `log.jsonl`
/// so we can replay the exact turn state of a QA3 finding.
fn clone_repro(src_rel: &str, name: &str, log_lines: usize) -> PathBuf {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let src = repo.join(src_rel);
    let dst = tmp(name);
    std::fs::create_dir_all(&dst).unwrap();
    for f in ["match.json", "start.json"] {
        std::fs::copy(src.join(f), dst.join(f)).unwrap();
    }
    let log = std::fs::read_to_string(src.join("log.jsonl")).unwrap();
    let truncated: String = log
        .lines()
        .take(log_lines)
        .map(|l| format!("{l}\n"))
        .collect();
    std::fs::write(dst.join("log.jsonl"), truncated).unwrap();
    std::fs::write(
        dst.join("meta.json"),
        r#"{"plans":[0,0],"rejected":[0,0],"cursor":[0,0],"failed_steps":[0,0],"violations":[],"violation_total":0,"errors":[]}"#,
    )
    .unwrap();
    dst
}

/// QA3 R1: exact m1 T6 repro (`move_to [240, 160]` across the Apothecary gap) lands grounded
/// and safe with 0 fall damage; `preview --plan` warns when explicit hover steps end airborne
/// with damaging fall momentum; `moved` reports the pre-landing cast origin.
#[test]
fn r1_m1_t6_move_to_lands_safely_and_preview_warns_fall_momentum() {
    // 1. Exact m1 T6 state (lines 1..246 of r3-m1 log.jsonl = start of turn 6, W1 at [137, 115]).
    let dir = clone_repro(
        "playtests/r3-m1-neon-vs-tactical-apothecary",
        "r1-m1-t6",
        246,
    );
    let d = dir.to_str().unwrap();
    let plan = r#"{"steps":[{"move_to":{"max_ticks":240,"x":240,"y":160}},{"cast":{"aim_deg":55.0,"power":0.78,"retreat":"right","wand":2}}]}"#;
    let (code, pv) = sp(&["match", "preview", d, "--plan", plan, "--ticks", "120"]);
    assert_eq!(code, 0, "{pv}");
    assert!(pv.contains("1. move_to ok"), "{pv}");
    assert!(
        !pv.contains("WARNING:"),
        "safe landing needs no warning: {pv}"
    );

    let (code, out) = sp(&["match", "act", d, "--plan", plan]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("1. move_to ok"), "{out}");
    assert!(
        !out.contains("(fall)"),
        "m1 T6 repro must take 0 fall damage:\n{out}"
    );
    // Cast origin matches where move_to landed (grounded on the central platform at y=168).
    let cast_line = out.lines().find(|l| l.contains("2. cast ok")).unwrap();
    let cast_pos = cast_line
        .split("ended at ")
        .nth(1)
        .unwrap()
        .split(", moved")
        .next()
        .unwrap();
    assert!(
        out.contains(&format!(
            "T6 W1 moved [137, 115] -> {cast_pos} in its action"
        )),
        "expected grounded move_to landing matching cast origin {cast_pos}:\n{out}"
    );
    let _ = std::fs::remove_dir_all(&dir);

    // 2. Explicit high hover that ends airborne with damaging fall momentum: `preview --plan`
    //    must warn with the fall damage HP, and `moved` on `act` must report the cast origin.
    let dir2 = tmp("r1-preview-warn");
    let d2 = dir2.to_str().unwrap();
    assert_eq!(
        sp(&[
            "match",
            "new",
            d2,
            "--map",
            "gallows_bridges",
            "--seed",
            "12",
            "--seats",
            "llm,pass",
        ])
        .0,
        0
    );
    let high_drop = r#"{"steps":[{"hover":{"dir":"up","ticks":65}},{"wait":{"ticks":30}},{"cast":{"wand":1,"aim_deg":10,"power":0.5,"retreat":"stay","allow_self_blast":true}}]}"#;
    let (code, pv2) = sp(&["match", "preview", d2, "--plan", high_drop]);
    assert_eq!(code, 0, "{pv2}");
    assert!(
        pv2.contains("WARNING:") && pv2.contains("fall damage"),
        "expected damaging-fall warning in preview:\n{pv2}"
    );
    let (code, act2) = sp(&["match", "act", d2, "--plan", high_drop]);
    assert_eq!(code, 0, "{act2}");
    // The cast step's ended_at must match the `moved ... -> [x, y] in its action` endpoint.
    let cast_line = act2.lines().find(|l| l.contains("3. cast ok")).unwrap();
    let cast_pos = cast_line
        .split("ended at ")
        .nth(1)
        .unwrap()
        .split(", moved")
        .next()
        .unwrap();
    assert!(
        act2.contains(&format!("-> {cast_pos} in its action")),
        "moved line must report cast origin {cast_pos}:\n{act2}"
    );
    let _ = std::fs::remove_dir_all(&dir2);
}

/// QA3 R2 & R1 (recorded log): replaying `r3-m1` shows turn-start status damage *after* `settled`
/// (with pre-status HP) under the new turn's tag (and after `round N begins`), and T6's `moved`
/// line reports the pre-landing cast origin `[240, 154]`.
#[test]
fn r2_causal_status_damage_and_pre_landing_moved_on_m1_log() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let live =
        harness::matchdir::Live::load(&repo.join("playtests/r3-m1-neon-vs-tactical-apothecary"))
            .expect("loads r3-m1");
    let lines = live.events.since(0);
    let joined = lines.join("\n");
    let pos = |needle: &str| {
        lines
            .iter()
            .position(|l| l == needle)
            .unwrap_or_else(|| panic!("missing {needle:?} in:\n{joined}"))
    };
    // T2 -> T3 round boundary: W2 ended T2 at 87 HP, then T3 starts with round 2, wind, Burn+Corrode.
    let t2_settled = pos("T2 settled: W1 at [113, 121] hp 88; W2 at [400, 122] hp 87");
    let t3_round = pos("T3 round 2 begins");
    let t3_wind = pos("T3 wind now -0.12");
    let t3_burn = pos("T3 W2 took 10 Burn (Burning status)");
    let t3_corrode = pos("T3 W2 took 8 Corrode (Corroding status)");
    let t3_act = pos("T3 W2 to act");
    assert!(t2_settled < t3_round && t3_round < t3_wind && t3_wind < t3_burn);
    assert!(t3_burn < t3_corrode && t3_corrode < t3_act);

    // T3 -> T4 turn boundary: W1 ended T3 at 75 HP, then T4 starts with 10 Burn -> 65 HP.
    let t3_settled = pos("T3 settled: W1 at [113, 121] hp 75; W2 at [402, 120] hp 69");
    let t4_burn = pos("T4 W1 took 10 Burn (Burning status)");
    let t4_act = pos("T4 W1 to act");
    assert!(t3_settled < t4_burn && t4_burn < t4_act);

    // R1: T6's original airborne cast left from [240, 154] (not post-landing [240, 162]).
    let t6_moved = pos("T6 W1 moved [137, 115] -> [240, 154] in its action");
    let t6_cast = pos("T6 W1 cast wand 2 at 55.0° power 78%");
    assert!(t6_moved < t6_cast);
}

/// QA3 R3: exact m1 T4 repro (`retreat {"to": [140, 121]}` buried 5 px inside Brimstone) snaps
/// up to `[140, 116]` with accurate "inside solid terrain" wording, not "mid-air" -> `[140, 195]`.
#[test]
fn r3_m1_t4_buried_retreat_target_snaps_up() {
    let dir = clone_repro(
        "playtests/r3-m1-neon-vs-tactical-apothecary",
        "r3-m1-t4",
        147,
    );
    let d = dir.to_str().unwrap();
    let plan = r#"{"steps":[{"walk":{"dir":"right","px":30}},{"cast":{"aim_deg":12.0,"power":0.5,"retreat":{"to":[140,121]},"wand":1}}]}"#;
    let (code, out) = sp(&["match", "act", d, "--plan", plan]);
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("retreat target [140, 121] is inside solid terrain; retreating to the surface above it at [140, 118]"),
        "expected buried-above snap to [140, 118]:\n{out}"
    );
    assert!(!out.contains("is mid-air"), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// QA3 R6: high-sky shots (60°, 85° exiting above y=0, and 90° expiring in flight) all emit an
/// event line, and `lightning_arc` never prints `on Air`.
#[test]
fn r6_high_sky_shots_and_lightning_arc_emit_clean_events() {
    let dir = tmp("r6-sky");
    let d = dir.to_str().unwrap();
    assert_eq!(
        sp(&[
            "match",
            "new",
            d,
            "--map",
            "gallows_bridges",
            "--seed",
            "12",
            "--seats",
            "llm,pass",
        ])
        .0,
        0
    );
    for aim in [60.0, 85.0] {
        let plan = format!(
            r#"{{"steps":[{{"cast":{{"wand":1,"aim_deg":{aim},"power":1.0,"retreat":"stay","allow_self_blast":true}}}}]}}"#
        );
        let (code, out) = sp(&["match", "act", d, "--plan", &plan]);
        assert_eq!(code, 0, "aim {aim}:\n{out}");
        assert!(
            out.contains("shot left the map") || out.contains("shot expired in flight"),
            "aim {aim} must emit an OOB or expiry line:\n{out}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);

    // Volta lightning_arc aimed straight up into the sky: never prints "on Air".
    let dir2 = tmp("r6-arc");
    let d2 = dir2.to_str().unwrap();
    assert_eq!(
        sp(&[
            "match",
            "new",
            d2,
            "--map",
            "gallows_bridges",
            "--seed",
            "12",
            "--seats",
            "llm,pass",
            "--books",
            "volta,ignis",
        ])
        .0,
        0
    );
    let plan = r#"{"steps":[{"cast":{"wand":2,"aim_deg":90,"power":1.0,"retreat":"stay"}}]}"#;
    let (code, out) = sp(&["match", "act", d2, "--plan", plan]);
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("ray left the map") || out.contains("ray ended"),
        "expected ray miss line:\n{out}"
    );
    assert!(!out.contains("on Air"), "must not say 'on Air':\n{out}");
    let _ = std::fs::remove_dir_all(&dir2);
}

/// QA3 R7: non-damaging fall line prints the fall's true apex `[ax, ay] -> [lx, ly]` with
/// `ly - ay == drop`, not the turn-start coordinates (`dy == 0`).
#[test]
fn r7_non_damaging_fall_reports_true_apex() {
    let dir = tmp("r7-apex");
    let d = dir.to_str().unwrap();
    assert_eq!(
        sp(&[
            "match",
            "new",
            d,
            "--map",
            "gallows_bridges",
            "--seed",
            "12",
            "--seats",
            "llm,pass",
        ])
        .0,
        0
    );
    // Hover up > 80 px, wait 30 ticks to start falling, pulse hover 3 ticks to break fall, end_turn.
    let plan = r#"{"steps":[{"hover":{"dir":"up","ticks":55}},{"wait":{"ticks":30}},{"hover":{"dir":"up","ticks":3}},"end_turn"]}"#;
    let (code, out) = sp(&["match", "act", d, "--plan", plan]);
    assert_eq!(code, 0, "{out}");
    let line = out
        .lines()
        .find(|l| l.contains("with no fall damage"))
        .unwrap_or_else(|| panic!("expected non-damaging fall line:\n{out}"));
    // Parse `fell {drop} px ([ax, ay] -> [lx, ly])`.
    let drop: i32 = line
        .split("fell ")
        .nth(1)
        .unwrap()
        .split(" px")
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let coords: Vec<i32> = line
        .split('[')
        .skip(1)
        .flat_map(|seg| {
            seg.split(']')
                .next()
                .unwrap()
                .split(',')
                .map(|n| n.trim().parse::<i32>().unwrap())
        })
        .collect();
    assert_eq!(coords.len(), 4, "{line}");
    let (ay, ly) = (coords[1], coords[3]);
    assert_eq!(
        ly - ay,
        drop,
        "start y ({ay}) -> land y ({ly}) must equal drop ({drop}): {line}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// QA3 R8: `sp host --help` and `sp join --help` print usage and exit 0 (not exit 2 with
/// `--help needs a value`).
#[cfg(feature = "online")]
#[test]
fn r8_host_and_join_help_exit_zero() {
    for sub in ["host", "join"] {
        for flag in ["--help", "-h"] {
            let out = Command::new(env!("CARGO_BIN_EXE_sp"))
                .args([sub, flag])
                .output()
                .expect("run sp");
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert_eq!(
                out.status.code(),
                Some(0),
                "sp {sub} {flag} failed: stdout={stdout:?} stderr={stderr:?}"
            );
            assert!(
                stdout.contains("sp host") && stdout.contains("sp join"),
                "sp {sub} {flag} missing usage: {stdout:?}"
            );
            assert!(
                !stderr.contains("needs a value"),
                "sp {sub} {flag} printed error: {stderr:?}"
            );
        }
    }
}
