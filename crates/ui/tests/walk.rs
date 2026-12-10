//! UI-1 (headless): suites A, C, D, E pass; UI-2 coverage report; UI-3/4/5 via the crawler.

use ui::walk::{self, Coverage, Suite};

fn suites() -> Vec<(String, Suite)> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/ui");
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .expect("tests/ui")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("suite_") && n.ends_with(".json"))
        })
        .collect();
    files.sort();
    files
        .into_iter()
        .map(|p| {
            let text = std::fs::read_to_string(&p).unwrap();
            let suite: Suite =
                serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            (p.display().to_string(), suite)
        })
        .collect()
}

#[test]
fn suites_pass_headless() {
    let all = suites();
    assert!(all.len() >= 4, "expected suites A, C, D, E");
    let mut cov = Coverage::default();
    let mut failures = Vec::new();
    for (path, suite) in &all {
        let r = walk::run_suite(suite);
        println!(
            "{}: {} steps, {}",
            r.name,
            r.steps_run,
            if r.passed() { "pass" } else { "FAIL" }
        );
        if let Some((i, msg)) = &r.failure {
            failures.push(format!("{path} step {i}: {msg}"));
        }
        cov.merge(&r.coverage);
    }
    let report = cov.report();
    println!("suite coverage: {report}");
    println!("unseen: {:?}", report.unseen);
    println!("unactivated: {:?}", report.unactivated);
    assert!(failures.is_empty(), "{failures:#?}");
    // UI-2: full coverage (exemptions in `walk::EXEMPT` carry their reasons).
    assert!(
        report.unseen.is_empty(),
        "never visible: {:?}",
        report.unseen
    );
    assert!(
        report.unactivated.is_empty(),
        "never activated: {:?}",
        report.unactivated
    );
}

#[test]
fn crawler_finds_no_violations() {
    let mut cov = Coverage::default();
    for seed in [1u64, 2, 3, 4] {
        let r = walk::crawl(seed, 1500);
        println!("crawl seed {seed}: {} steps, {} states", r.steps, r.states);
        assert!(r.violations.is_empty(), "seed {seed}: {:#?}", r.violations);
        cov.merge(&r.coverage);
    }
    let report = cov.report();
    println!("crawler coverage: {report}");
    println!("unseen: {:?}", report.unseen);
}
