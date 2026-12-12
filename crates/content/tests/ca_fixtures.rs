//! Runs every CA scenario fixture in `tests/ca/` (tech §5.5) against the **shipped** content,
//! compiled from `content/*.ron`. The sim runs the same fixtures against its Phase 1 stub; this
//! keeps the real data behaving like the stub it was tuned from.

use std::path::PathBuf;
use std::sync::Arc;

#[test]
fn ca_fixtures_pass_on_shipped_content() {
    let set = content::load(&content::builtin::files()).expect("content loads");
    let tables = Arc::new(content::compile(&set).expect("content compiles"));
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/ca");
    let mut files: Vec<PathBuf> = Vec::new();
    for sub in [dir.clone(), dir.join("c4")] {
        if let Ok(rd) = std::fs::read_dir(&sub) {
            for e in rd {
                let p = e.expect("readable entry").path();
                if p.extension().is_some_and(|x| x == "txt") {
                    files.push(p);
                }
            }
        }
    }
    files.sort();
    assert!(files.len() >= 16, "expected at least 16 fixtures");
    let mut failures = Vec::new();
    for f in &files {
        let src = std::fs::read_to_string(f).expect("readable fixture");
        let name = f
            .strip_prefix(&dir)
            .unwrap_or(f)
            .to_string_lossy()
            .into_owned();
        match sim::fixture::run(tables.clone(), &src) {
            Ok(r) => println!("ok   {name}: {} ticks, {} checks", r.ticks, r.checks),
            Err(e) => failures.push(format!("FAIL {name}: {e}")),
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n\n"));
}
