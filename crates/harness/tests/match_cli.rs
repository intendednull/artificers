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
    assert!(obs.contains("settled (after retreat and chaos)"), "{obs}");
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
    let settled = at("settled (after retreat and chaos)");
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
}
