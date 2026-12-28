//! E2: turn-file matches through the `artificers-cli` binary, the way an LLM at a shell plays them.

use std::path::{Path, PathBuf};
use std::process::Command;

fn run_cli(args: &[&str]) -> (i32, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_artificers-cli"))
        .args(args)
        .output()
        .expect("run artificers-cli");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.code().unwrap_or(-1), text)
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "artificers-cli-match-{}-{name}",
        std::process::id()
    ));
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
        r#"{"steps":[{"cast":{"slot":3,"aim_deg":40,"power":0.9,"retreat":"flee"}}]}"#,
        r#"{"steps":[{"walk":{"dir":"right","px":10}},{"cast":{"slot":1,"aim_deg":15,"power":1.0}}]}"#,
        r#"["end_turn"]"#,
    ];
    let (mut turns, mut rejected) = (0, 0);
    for _ in 0..max_turns {
        let (code, obs) = run_cli(&["match", "observe", d, "--detail", "brief"]);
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
            let (code, out) = run_cli(&args);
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
        let (code, out) = run_cli(&[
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
        let (_, status) = run_cli(&["match", "status", d]);
        assert!(
            status.contains("MATCH OVER"),
            "{map}: not over after {turns} turns\n{status}"
        );
        let (code, out) = run_cli(&["match", "replay-check", d]);
        assert_eq!(code, 0, "{out}");
        // After the end, observe prints the result and nothing to act on.
        let (code, obs) = run_cli(&["match", "observe", d]);
        assert_eq!(code, 0, "{obs}");
        assert!(
            obs.starts_with("MATCH OVER") && !obs.contains("YOUR OPTIONS"),
            "{obs}"
        );
        let (code, table) = run_cli(&["match", "summarize", d]);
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
    assert_eq!(run_cli(&["match", "new", d, "--seed", "2"]).0, 0);
    play_scripted(&dir, None, 3);
    // Spellbooks list seven slots (~820 tokens at brief).
    for (detail, target) in [("brief", 950), ("standard", 3_500), ("full", 8_000)] {
        let (code, out) = run_cli(&["match", "observe", d, "--detail", detail]);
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
    let (code, out) = run_cli(&["match", "new", d, "--seed", "9", "--seats", "llm,llm"]);
    assert_eq!(code, 0, "{out}");
    let first = if out.contains("NEXT: seat 1") {
        "1"
    } else {
        "2"
    };
    let other = if first == "1" { "2" } else { "1" };
    let before = state(&dir);
    let ok = r#"{"steps":[{"cast":{"slot":1,"aim_deg":45,"power":0.5}}]}"#;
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
                r#"[{"cast":{"slot":8,"aim_deg":0,"power":1}}]"#,
            ],
            "slot must be 1..=7",
        ),
    ] {
        let mut a = vec!["match", "act", d];
        a.extend(args);
        let (code, out) = run_cli(&a);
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
    let use_seven = r#"[{"cast":{"slot":7,"aim_deg":45,"power":1,"allow_self_blast":true}}]"#;
    let (code, out) = run_cli(&["match", "act", d, "--seat", first, "--plan", use_seven]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains(&format!("NEXT: seat {other}")), "{out}");
    assert!(out.contains(&format!("--seat {other}")), "{out}");
    let (code, out) = run_cli(&["match", "act", d, "--seat", other, "--plan", ok]);
    assert_eq!(code, 0, "{out}");
    let before = state(&dir);
    let (code, out) = run_cli(&["match", "act", d, "--seat", first, "--plan", use_seven]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("slot 7 is on cooldown"), "{out}");
    assert_eq!(state(&dir), before, "rejected recast changed the match");
    assert_eq!(run_cli(&["match", "replay-check", d]).0, 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn same_plans_give_the_same_log_and_trail() {
    let run = |name: &str| {
        let dir = tmp(name);
        let d = dir.to_str().unwrap();
        assert_eq!(
            run_cli(&[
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
    assert_eq!(run_cli(&["match"]).0, 2);
    assert_eq!(
        run_cli(&["match", "observe", "/nonexistent/artificers-cli-match"]).0,
        2
    );
    let dir = tmp("usage");
    let d = dir.to_str().unwrap();
    assert_eq!(run_cli(&["match", "new", d, "--seats", "llm,robot"]).0, 2);
    assert_eq!(
        run_cli(&["match", "new", d, "--books", "nope,default"]).0,
        2
    );
    let (code, rules) = run_cli(&["match", "rules"]);
    assert_eq!(code, 0);
    assert!(rules.contains("Plan JSON"));
    assert!(rules.contains("All seven workshop spells start ready"));
    assert!(rules.contains("100 points") && rules.contains("Cooldown levels"));
    assert!(!rules.contains("Ultimates warm up"));
    assert!(rules.contains(&format!("OBS v{}", agent::obs::OBS_VERSION)));
}

/// `preview` rehearses a plan's moves and can look past 0.6 s; `act` reports each step's
/// displacement and where everyone settled once the turn resolved; file drivers are not shown
/// shell commands; example aims stay in 0..360.
#[test]
fn preview_and_act_report_where_you_really_end_up() {
    let dir = tmp("settle");
    let d = dir.to_str().unwrap();
    let (code, out) = run_cli(&[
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
    let plan = r#"{"steps":[{"hover":{"dir":"up","ticks":20}},{"cast":{"slot":1,"aim_deg":30,"power":0.8,"allow_self_blast":true}}]}"#;
    let (code, pv) = run_cli(&["match", "preview", d, "--plan", plan, "--ticks", "120"]);
    assert_eq!(code, 0, "{pv}");
    assert!(pv.contains("your moves (rehearsed on a copy"), "{pv}");
    assert!(pv.contains("1. hover"), "{pv}");
    let (code, pv_ult) = run_cli(&[
        "match", "preview", d, "--slot", "5", "--aim", "30", "--power", "0.8",
    ]);
    assert_eq!(code, 0, "{pv_ult}");
    assert!(
        pv_ult.contains("preview slot 5 at") && !pv_ult.contains("[ULT]"),
        "{pv_ult}"
    );
    let (code, pv) = run_cli(&[
        "match", "preview", d, "--slot", "1", "--aim", "30", "--power", "0.8", "--ticks", "181",
    ]);
    assert_eq!(code, 2, "{pv}");
    let (code, obs) = run_cli(&["match", "observe", d, "--driver", "file"]);
    assert_eq!(code, 0, "{obs}");
    assert!(!obs.contains("artificers-cli match"), "{obs}");
    for aim in obs.split("\"aim_deg\":").skip(1) {
        let n: i32 = aim
            .split(|c: char| !c.is_ascii_digit() && c != '-')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert!((0..360).contains(&n), "{obs}");
    }
    let (code, out) = run_cli(&["match", "act", d, "--plan", plan]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("1. hover") && out.contains("moved ["), "{out}");
    assert!(out.contains("after your turn: W1 at ["), "{out}");
    let (_, obs) = run_cli(&["match", "observe", d]);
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
    let (code, out) = run_cli(&[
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
    let (code, out) = run_cli(&[
        "match",
        "act",
        d,
        "--plan",
        r#"[{"walk":{"dir":"right","px":10}},{"cast":{"slot":1,"aim_deg":170,"power":1.0,"retreat":"right"}}]"#,
    ]);
    assert_eq!(code, 0, "{out}");
    let at = |needle: &str| {
        out.find(needle)
            .unwrap_or_else(|| panic!("no {needle:?} in:\n{out}"))
    };
    assert!(at("W1 moved [") < at("W1 cast spell 1"), "{out}");
    assert!(
        at("W1 cast spell 1") < at("W1's shot left the map at ["),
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

/// QA3 R1: `move_to [240, 160]` across the Apothecary gap lands grounded and safe with 0 fall
/// damage; `preview --plan` warns when explicit hover steps end airborne with damaging fall
/// momentum; `moved` reports the pre-landing cast origin.
#[test]
fn r1_m1_t6_move_to_lands_safely_and_preview_warns_fall_momentum() {
    // 1. Apothecary gap crossing from the outer ledge to the deck.
    let dir = tmp("r1-m1-t6");
    let d = dir.to_str().unwrap();
    let (code, out) = run_cli(&[
        "match",
        "new",
        d,
        "--map",
        "drowned_apothecary",
        "--seed",
        "11",
        "--seats",
        "llm,pass",
    ]);
    assert_eq!(code, 0, "{out}");
    let plan = r#"{"steps":[{"move_to":{"max_ticks":240,"x":126,"y":120}},{"cast":{"aim_deg":55.0,"power":0.78,"retreat":"right","slot":2}}]}"#;
    let (code, pv) = run_cli(&["match", "preview", d, "--plan", plan, "--ticks", "120"]);
    assert_eq!(code, 0, "{pv}");
    assert!(pv.contains("1. move_to ok"), "{pv}");
    assert!(
        !pv.contains("WARNING:"),
        "safe landing needs no warning: {pv}"
    );

    let (code, out) = run_cli(&["match", "act", d, "--plan", plan]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("1. move_to ok"), "{out}");
    assert!(
        !out.contains("(fall)"),
        "Apothecary gap crossing must take 0 fall damage:\n{out}"
    );
    // Cast origin matches where move_to landed.
    let cast_line = out.lines().find(|l| l.contains("2. cast ok")).unwrap();
    let cast_pos = cast_line
        .split("ended at ")
        .nth(1)
        .unwrap()
        .split(", moved")
        .next()
        .unwrap();
    assert!(
        out.contains(&format!("-> {cast_pos} in its action")),
        "expected grounded move_to landing matching cast origin {cast_pos}:\n{out}"
    );
    let _ = std::fs::remove_dir_all(&dir);

    // 2. Explicit high hover that ends airborne with damaging fall momentum: `preview --plan`
    //    must warn with the fall damage HP, and `moved` on `act` must report the cast origin.
    let dir2 = tmp("r1-preview-warn");
    let d2 = dir2.to_str().unwrap();
    assert_eq!(
        run_cli(&[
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
    let high_drop = r#"{"steps":[{"hover":{"dir":"up","ticks":65}},{"wait":{"ticks":30}},{"cast":{"slot":1,"aim_deg":10,"power":0.5,"retreat":"stay","allow_self_blast":true}}]}"#;
    let (code, pv2) = run_cli(&["match", "preview", d2, "--plan", high_drop]);
    assert_eq!(code, 0, "{pv2}");
    assert!(
        pv2.contains("WARNING:") && pv2.contains("fall damage"),
        "expected damaging-fall warning in preview:\n{pv2}"
    );
    let (code, act2) = run_cli(&["match", "act", d2, "--plan", high_drop]);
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

/// QA3 R2 & R1: turn-start status damage appears *after* `settled` (with pre-status HP) under
/// the new turn's tag (and after `round N begins`), and `moved` before an airborne cast reports
/// the pre-landing cast origin.
#[test]
fn r2_causal_status_damage_and_pre_landing_moved_on_m1_log() {
    let dir = tmp("r2-causal");
    let d = dir.to_str().unwrap();
    // W1 plays with fire at its own feet, stays there, and burns through its next turn, from the pass
    // on. Which spell does that without a knockout depends on the map, so the first one is taken.
    let burns = |&(slot, aim, power): &(u8, i32, f32)| {
        let _ = std::fs::remove_dir_all(&dir);
        let (code, out) = run_cli(&[
            "match",
            "new",
            d,
            "--map",
            "drowned_apothecary",
            "--seed",
            "12",
            "--seats",
            "llm,pass",
            "--books",
            "ignis,ignis",
        ]);
        assert_eq!(code, 0, "{out}");
        let ignite = format!(
            r#"{{"steps":[{{"cast":{{"slot":{slot},"aim_deg":{aim},"power":{power},"retreat":"stay","allow_self_blast":true}}}}]}}"#
        );
        let (code, out) = run_cli(&["match", "act", d, "--plan", &ignite]);
        if code != 0 {
            println!("{out}");
            return None;
        }
        let pass = r#"{"steps":["end_turn"]}"#;
        let (code, out) = run_cli(&["match", "act", d, "--plan", pass]);
        assert_eq!(code, 0, "{out}");
        let live = harness::matchdir::Live::load(&dir).expect("loads match");
        let lines = live.events.since(0);
        // T3 is W1's next turn. A dip in the water puts the fire out before it.
        let burning = |l: &String| l.starts_with("T3 ") && l.contains("(Burning status)");
        let burned = lines.iter().any(burning);
        if !burned {
            println!("{slot} at {aim}: {}", lines.join("\n"));
        }
        burned.then_some(lines)
    };
    // Ignis: Ember Dart, Firebomb, Fire Drill and Burning Veil are its slots 1, 3, 4 and 5.
    let shots = [
        (5, 300, 0.4),
        (5, 330, 0.4),
        (5, 0, 0.2),
        (5, 80, 0.2),
        (4, 300, 1.0),
        (1, 300, 0.4),
        (1, 330, 0.4),
        (3, 330, 0.4),
        (3, 60, 0.2),
        (5, 45, 0.4),
        (5, 90, 0.4),
        (5, 180, 0.4),
        (5, 240, 0.4),
        (4, 0, 1.0),
        (4, 180, 1.0),
        (1, 180, 0.4),
        (1, 90, 0.2),
        (1, 270, 0.2),
    ];
    let lines = shots
        .iter()
        .find_map(burns)
        .expect("a shot that sets its own caster on fire");
    let joined = lines.join("\n");
    println!("{joined}");
    let pos_sub = |needle: &str| {
        lines
            .iter()
            .position(|l| l.contains(needle))
            .unwrap_or_else(|| panic!("missing {needle:?} in:\n{joined}"))
    };
    let round2 = pos_sub("round 2 begins");
    let settled_before = lines[..round2]
        .iter()
        .rposition(|l| l.contains("settled:"))
        .unwrap_or_else(|| panic!("missing settled before round 2 in:\n{joined}"));
    let after = |from: usize, needle: &str| {
        let at = lines[from..].iter().position(|l| l.contains(needle));
        from + at.unwrap_or_else(|| panic!("missing {needle:?} after line {from} in:\n{joined}"))
    };
    let act_idx = after(round2, "W1 to act");
    let burn_idx = after(act_idx, "(Burning status)");
    let settled = after(act_idx, "settled:");
    assert!(settled_before < round2 && burn_idx < settled, "{joined}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// QA3 R3: a retreat target buried inside solid terrain snaps up to the surface above it with
/// accurate "inside solid terrain" wording, not "mid-air".
#[test]
fn r3_m1_t4_buried_retreat_target_snaps_up() {
    let dir = tmp("r3-m1-t4");
    let d = dir.to_str().unwrap();
    let (code, out) = run_cli(&[
        "match",
        "new",
        d,
        "--map",
        "drowned_apothecary",
        "--seed",
        "11",
        "--seats",
        "llm,pass",
    ]);
    assert_eq!(code, 0, "{out}");
    // [133, 132] is buried inside the deck, whose surface is at y=128.
    let plan = r#"{"steps":[{"walk":{"dir":"right","px":10}},{"cast":{"aim_deg":12.0,"power":0.5,"retreat":{"to":[133,132]},"slot":1}}]}"#;
    let (code, out) = run_cli(&["match", "act", d, "--plan", plan]);
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("retreat target [133, 132] is inside solid terrain; retreating to the surface above it at ["),
        "expected buried-above snap:\n{out}"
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
        run_cli(&[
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
            r#"{{"steps":[{{"cast":{{"slot":1,"aim_deg":{aim},"power":1.0,"retreat":"stay","allow_self_blast":true}}}}]}}"#
        );
        let (code, out) = run_cli(&["match", "act", d, "--plan", &plan]);
        assert_eq!(code, 0, "aim {aim}:\n{out}");
        assert!(
            out.contains("shot left the map") || out.contains("shot expired in flight"),
            "aim {aim} must emit an OOB or expiry line:\n{out}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);

    // Volta's Wire Cutter goes through the deck without reporting impact "on Air".
    let dir2 = tmp("r6-arc");
    let d2 = dir2.to_str().unwrap();
    assert_eq!(
        run_cli(&[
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
    let plan = r#"{"steps":[{"cast":{"slot":4,"aim_deg":315,"power":0.5,"retreat":"stay","allow_self_blast":true}}]}"#;
    let (code, out) = run_cli(&["match", "act", d2, "--plan", plan]);
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("ray left the map") || out.contains("ray ended") || out.contains("impact ["),
        "expected clean ray/impact line:\n{out}"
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
        run_cli(&[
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
    let (code, out) = run_cli(&["match", "act", d, "--plan", plan]);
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

/// QA3 R8: `artificers-cli host --help` and `artificers-cli join --help` print usage and exit 0 (not exit 2 with
/// `--help needs a value`).
#[cfg(feature = "online")]
#[test]
fn r8_host_and_join_help_exit_zero() {
    for sub in ["host", "join"] {
        for flag in ["--help", "-h"] {
            let out = Command::new(env!("CARGO_BIN_EXE_artificers-cli"))
                .args([sub, flag])
                .output()
                .expect("run artificers-cli");
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert_eq!(
                out.status.code(),
                Some(0),
                "artificers-cli {sub} {flag} failed: stdout={stdout:?} stderr={stderr:?}"
            );
            assert!(
                stdout.contains("artificers-cli host") && stdout.contains("artificers-cli join"),
                "artificers-cli {sub} {flag} missing usage: {stdout:?}"
            );
            assert!(
                !stderr.contains("needs a value"),
                "artificers-cli {sub} {flag} printed error: {stderr:?}"
            );
        }
    }
}

/// Q4-2: `blink_step` reports its real post-teleport destination and non-zero `moved` in both
/// `preview --plan` and `act`, flags a blocked blink clearly, and applies the airborne fall
/// warning to the post-blink destination.
#[test]
fn q4_2_blink_step_reports_destination_and_airborne_fall_warning() {
    let dir = tmp("q4-2-blink");
    let d = dir.to_str().unwrap();
    let (code, out) = run_cli(&[
        "match",
        "new",
        d,
        "--map",
        "gallows_bridges",
        "--seed",
        "12",
        "--seats",
        "llm,pass",
        "--books",
        "volta,ignis",
    ]);
    assert_eq!(code, 0, "{out}");
    // 1. Blink straight up 75 px: destination is airborne > 60 px up (9 HP fall damage).
    let up_plan = r#"{"steps":[{"swift":{"aim_deg":90.0,"power":1.0}},{"cast":{"slot":1,"aim_deg":10.0,"power":0.5,"retreat":"stay"}}]}"#;
    let (code, pv) = run_cli(&["match", "preview", d, "--plan", up_plan]);
    assert_eq!(code, 0, "{pv}");
    let swift_line = pv
        .lines()
        .find(|l| l.contains("1. swift ok: blink_step"))
        .unwrap_or_else(|| panic!("missing swift line:\n{pv}"));
    // W1 spawns at [142, 119]; blinking 90° power 100% moves up ~75 px to [142, 44], NOT [142, 119].
    assert!(
        !swift_line.contains("[142, 119]"),
        "preview must report post-blink destination, not pre-blink: {swift_line}"
    );
    assert!(
        pv.contains("WARNING:") && pv.contains("airborne") && pv.contains("fall damage"),
        "preview must apply airborne fall warning to post-blink destination:\n{pv}"
    );

    // 2. Blink into solid ground straight down (270°): bonks and notes blocked.
    let blocked_plan = r#"{"steps":[{"swift":{"aim_deg":270.0,"power":1.0}},{"cast":{"slot":1,"aim_deg":10.0,"power":0.5,"retreat":"stay"}}]}"#;
    let (code, pv_blocked) = run_cli(&["match", "preview", d, "--plan", blocked_plan]);
    assert_eq!(code, 0, "{pv_blocked}");
    assert!(
        pv_blocked.contains("blocked: did not move"),
        "blocked blink should explain it did not move:\n{pv_blocked}"
    );

    // 3. Execute a diagonal blink (45° power 80%) in `act`: `ended at` matches cast origin and
    //    `moved` is non-zero.
    let act_plan = r#"{"steps":[{"swift":{"aim_deg":45.0,"power":0.8}},{"cast":{"slot":1,"aim_deg":10.0,"power":0.5,"retreat":"stay"}}]}"#;
    let (code, act_out) = run_cli(&["match", "act", d, "--plan", act_plan]);
    assert_eq!(code, 0, "{act_out}");
    let swift_act = act_out
        .lines()
        .find(|l| l.contains("1. swift ok: blink_step"))
        .unwrap_or_else(|| panic!("missing swift act line:\n{act_out}"));
    let cast_act = act_out
        .lines()
        .find(|l| l.contains("2. cast ok"))
        .unwrap_or_else(|| panic!("missing cast act line:\n{act_out}"));
    assert!(
        !swift_act.contains("moved [+0, +0]"),
        "blink_step act report must show non-zero moved: {swift_act}"
    );
    let swift_end = swift_act
        .split("ended at ")
        .nth(1)
        .unwrap()
        .split(", moved")
        .next()
        .unwrap();
    let cast_end = cast_act
        .split("ended at ")
        .nth(1)
        .unwrap()
        .split(", moved")
        .next()
        .unwrap();
    assert_eq!(
        swift_end, cast_end,
        "swift ended_at must match cast origin:\n{swift_act}\n{cast_act}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Q4-3: `artificers-cli match preview` reports a rising `airburst` (Volta Spell 4 `Thunderhead`) as
/// `airburst after N ticks at [x, y]` instead of `no impact within 120 ticks ... flies on`.
#[test]
fn q4_3_preview_reports_airburst_at_apex() {
    let dir = tmp("q4-3-airburst");
    let d = dir.to_str().unwrap();
    let (code, out) = run_cli(&[
        "match",
        "new",
        d,
        "--map",
        "gallows_bridges",
        "--seed",
        "12",
        "--seats",
        "llm,pass",
        "--books",
        "volta,ignis",
    ]);
    assert_eq!(code, 0, "{out}");
    // Volta slot 5 (Shock Flask with a charged cloud at the peak)
    // aimed gently upward (8° power 35%) reaches apex well inside --ticks 120.
    let (code, pv) = run_cli(&[
        "match", "preview", d, "--slot", "5", "--aim", "8", "--power", "0.35", "--ticks", "120",
    ]);
    assert_eq!(code, 0, "{pv}");
    assert!(
        pv.contains("airburst after ") && pv.contains("ticks at ["),
        "expected airburst line in preview:\n{pv}"
    );
    assert!(
        !pv.contains("no impact within"),
        "airburst must not claim 'no impact within':\n{pv}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Q4-4: `--detail brief` `YOUR OPTIONS` uses `cooldown <base> · READY` / `cooldown <base> · N turn(s) left`
/// (never abbreviating base cooldown to `cd`) and stays within the 800-token budget.
#[test]
fn q4_4_brief_options_cooldown_unambiguous_and_within_budget() {
    let dir = tmp("q4-4-brief-cd");
    let d = dir.to_str().unwrap();
    let (code, out) = run_cli(&[
        "match",
        "new",
        d,
        "--map",
        "gallows_bridges",
        "--seed",
        "12",
        "--seats",
        "llm,pass",
        "--books",
        "volta,ignis",
    ]);
    assert_eq!(code, 0, "{out}");
    // All seven open ready. Use Swift and Wire Cutter and inspect both timers.
    let (code, obs1) = run_cli(&["match", "observe", d, "--detail", "brief"]);
    assert_eq!(code, 0, "{obs1}");
    let opts1 = obs1.split("YOUR OPTIONS").nth(1).expect("options block");
    assert!(
        opts1.contains("ready: 1, 2, 3, 4, 5, 6, 7"),
        "all opening options should be ready:\n{opts1}"
    );
    assert!(
        !opts1.contains("[ULT]"),
        "workshop spells have no price tier:\n{opts1}"
    );
    assert!(
        !opts1.contains(", cd "),
        "brief options must never abbreviate base cooldown to 'cd':\n{opts1}"
    );
    assert!(
        obs1.chars().count() / 4 <= 800,
        "brief obs exceeded 800 tokens: {}",
        obs1.chars().count() / 4
    );
    let plan = r#"{"steps":[{"swift":{"aim_deg":45,"power":0.5}},{"cast":{"slot":4,"aim_deg":30,"power":0.5,"retreat":"stay"}}]}"#;
    assert_eq!(run_cli(&["match", "act", d, "--plan", plan]).0, 0);
    let (code, obs2) = run_cli(&["match", "observe", d, "--detail", "brief"]);
    assert_eq!(code, 0, "{obs2}");
    let opts2 = obs2.split("YOUR OPTIONS").nth(1).expect("options block");
    assert!(
        opts2.contains("swift: blink_step, cooldown 2 · 2 turns left"),
        "swift cooldown should be unambiguous:\n{opts2}"
    );
    assert!(
        opts2.contains("cooldown 2 · 2 turns left"),
        "slot 4 cooldown should be unambiguous:\n{opts2}"
    );
    assert!(
        !opts2.contains(", cd ") && !opts2.contains("cd 2 left"),
        "must not collide base cooldown and turns left:\n{opts2}"
    );
    assert!(
        obs2.chars().count() / 4 <= 800,
        "brief obs exceeded 800 tokens: {}",
        obs2.chars().count() / 4
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Q4-7: crater gunpowder secondaries (same-tick `by = Some(seat)` chain blasts) group into the
/// turn's `N chain explosions` summary line alongside CA-ignited blasts rather than printing as
/// separate ungrouped `explosion r10 at [...]` / `explosion r12 at [...]` lines.
#[test]
fn q4_7_crater_gunpowder_secondaries_group_consistently() {
    let dir = tmp("q4-7-chain");
    let d = dir.to_str().unwrap();
    let (code, out) = run_cli(&[
        "match",
        "new",
        d,
        "--map",
        "gallows_bridges",
        "--seed",
        "12",
        "--seats",
        "llm,pass",
        "--books",
        "ignis,ignis",
    ]);
    assert_eq!(code, 0, "{out}");
    // Preserve the wind and terrain conditions from the round-two regression.
    assert_eq!(
        run_cli(&["match", "act", d, "--plan", r#"{"steps":["end_turn"]}"#]).0,
        0
    );
    // Lob Firebomb next to the wooden gunpowder crate at [168, 124].
    let lob = r#"{"steps":[{"cast":{"slot":3,"aim_deg":15,"power":0.22,"retreat":"flee","allow_self_blast":true}}]}"#;
    let (code, out) = run_cli(&["match", "act", d, "--plan", lob]);
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("T3 explosion r23 at"),
        "expected primary mortar blast:\n{out}"
    );
    assert!(
        out.contains("chain explosions r"),
        "expected grouped chain explosions line:\n{out}"
    );
    assert!(
        !out.contains("explosion r10 at ") && !out.contains("explosion r12 at "),
        "crater secondaries must not print as ungrouped explosion lines:\n{out}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
