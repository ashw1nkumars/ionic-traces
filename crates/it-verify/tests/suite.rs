//! Runs the circuits in `verification/circuits` against ngspice.

use it_verify::suite::verify_dir;
use std::path::Path;

#[test]
fn circuits_match_ngspice() {
    check("verification/circuits", 50, 150);
}

#[test]
fn shipped_examples_match_ngspice() {
    check("examples", 8, 30);
}

fn check(dir: &str, min_cases: usize, min_vectors: usize) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(dir);
    let cases = verify_dir(&dir).expect("read circuits");
    let vectors: usize = cases.iter().map(|c| c.comparison.vectors.len()).sum();
    assert!(
        cases.len() >= min_cases && vectors >= min_vectors,
        "{} cases, {vectors} vectors",
        cases.len()
    );
    for c in &cases {
        if let Some(w) = c.comparison.worst() {
            println!(
                "{:24} {:28} worst ratio {:.3} ({})",
                c.circuit, c.analysis, w.worst_ratio, w.name
            );
        }
    }
    let mut failures = Vec::new();
    for c in &cases {
        if !c.pass() {
            let why = match (&c.comparison.error, c.comparison.worst()) {
                (Some(e), _) => e.clone(),
                (None, _) if !c.comparison.missing.is_empty() => {
                    format!("missing {:?}", c.comparison.missing)
                }
                (None, Some(w)) => {
                    format!("{} ratio {:.2} at {:e}", w.name, w.worst_ratio, w.worst_at)
                }
                _ => "no vectors compared".to_string(),
            };
            failures.push(format!("{} {}: {why}", c.circuit, c.analysis));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} failed:\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
}
