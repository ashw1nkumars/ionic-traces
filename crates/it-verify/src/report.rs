//! Terminal table and `REPORT.md` for a verification run.

use crate::compare::{
    AC_DB, AC_DEG, DC_ABS_I, DC_ABS_V, DC_REL, OSC_AMP_TOL, OSC_FREQ_TOL, TRAN_ABS_I, TRAN_ABS_V,
    TRAN_REL_RANGE,
};
use crate::suite::{kind_label, Case};
use it_core::result::Kind;
use std::fmt::Write;

const KINDS: [Kind; 4] = [Kind::Op, Kind::Dc, Kind::Tran, Kind::Ac];

pub fn counts(cases: &[Case], kind: Kind) -> (usize, usize) {
    let of: Vec<&Case> = cases.iter().filter(|c| c.kind == kind).collect();
    (of.iter().filter(|c| c.pass()).count(), of.len())
}

fn status(c: &Case) -> &'static str {
    if c.pass() {
        "pass"
    } else {
        "FAIL"
    }
}

fn summary_cell(c: &Case) -> (usize, usize, String) {
    let comp = &c.comparison;
    let points = comp.vectors.iter().map(|v| v.points).max().unwrap_or(0);
    let worst = comp
        .worst()
        .map(|w| format!("{:.3} ({})", w.worst_ratio, w.name))
        .unwrap_or_else(|| "-".to_string());
    (comp.vectors.len(), points, worst)
}

/// Plain-text table for the terminal.
pub fn table(cases: &[Case]) -> String {
    let mut s = String::new();
    let w = cases
        .iter()
        .map(|c| c.circuit.len())
        .max()
        .unwrap_or(8)
        .max(7);
    let _ = writeln!(
        s,
        "{:w$}  {:5}  {:>7}  {:>7}  {:24}  result",
        "circuit", "kind", "vectors", "points", "worst error/tolerance"
    );
    for c in cases {
        let (vectors, points, worst) = summary_cell(c);
        let _ = writeln!(
            s,
            "{:w$}  {:5}  {:>7}  {:>7}  {:24}  {}",
            c.circuit,
            kind_label(c.kind),
            vectors,
            points,
            worst,
            status(c)
        );
        if let Some(e) = &c.comparison.error {
            let _ = writeln!(s, "{:w$}  error: {e}", "");
        }
        for m in &c.comparison.missing {
            let _ = writeln!(s, "{:w$}  missing vector {m}", "");
        }
    }
    let pass = cases.iter().filter(|c| c.pass()).count();
    let _ = writeln!(s, "\n{pass} of {} analyses pass", cases.len());
    s
}

pub fn markdown(cases: &[Case], ngspice_version: &str) -> String {
    let mut s = String::new();
    let pass = cases.iter().filter(|c| c.pass()).count();
    let circuits = {
        let mut names: Vec<&str> = cases.iter().map(|c| c.circuit.as_str()).collect();
        names.dedup();
        names.len()
    };
    let _ = writeln!(s, "# Verification report\n");
    let _ = writeln!(
        s,
        "`ionic verify verification/circuits` ran {circuits} netlists ({} analyses) through ionic-traces and `{ngspice_version}` and compared every node voltage and branch current ngspice saved.\n",
        cases.len()
    );
    let _ = writeln!(s, "**{pass} of {} analyses pass.**\n", cases.len());
    let _ = writeln!(s, "| Analysis | Passed | Total |\n|---|---|---|");
    for k in KINDS {
        let (p, t) = counts(cases, k);
        let _ = writeln!(s, "| {} | {p} | {t} |", kind_label(k));
    }
    let _ = writeln!(s, "| all | {pass} | {} |\n", cases.len());
    let _ = writeln!(s, "## Tolerances\n");
    let _ = writeln!(
        s,
        "- DC and operating point: {:.1}% of the larger value, or {:e} V ({:e} A for currents).",
        DC_REL * 100.0,
        DC_ABS_V,
        DC_ABS_I
    );
    let _ = writeln!(
        s,
        "- Transient: {:e} V ({:e} A for currents) or {:.0}% of the ngspice signal's range, on the merged time grid of both simulators with linear interpolation.",
        TRAN_ABS_V,
        TRAN_ABS_I,
        TRAN_REL_RANGE * 100.0
    );
    let _ = writeln!(
        s,
        "- AC: magnitude within {AC_DB} dB and phase within {AC_DEG} degree, at ngspice's frequency points."
    );
    let _ = writeln!(
        s,
        "- Oscillators: frequency within {:.0}% and peak-to-peak amplitude within {:.0}% (5th to 95th percentile, second half of the run). Point-by-point comparison is meaningless for an oscillator because a tiny frequency difference accumulates into a large phase error.",
        OSC_FREQ_TOL * 100.0,
        OSC_AMP_TOL * 100.0
    );
    let _ = writeln!(
        s,
        "- \"Worst error / tolerance\" is the largest ratio over all points of a vector; a vector passes at 1.0 or below.\n"
    );
    let _ = writeln!(s, "## Results\n");
    let _ = writeln!(
        s,
        "| Circuit | Analysis | Vectors | Points | Worst error / tolerance | Result |\n|---|---|---|---|---|---|"
    );
    for c in cases {
        let (vectors, points, worst) = summary_cell(c);
        let _ = writeln!(
            s,
            "| {} | {} | {vectors} | {points} | {worst} | {} |",
            c.circuit,
            kind_label(c.kind),
            status(c)
        );
    }
    let notes: Vec<&Case> = cases
        .iter()
        .filter(|c| c.comparison.vectors.iter().any(|v| !v.note.is_empty()))
        .collect();
    if !notes.is_empty() {
        let _ = writeln!(s, "\n## Oscillator measurements\n");
        for c in notes {
            for v in c.comparison.vectors.iter().filter(|v| !v.note.is_empty()) {
                let _ = writeln!(
                    s,
                    "- `{}` `{}`: ngspice vs ionic, {}",
                    c.circuit, v.name, v.note
                );
            }
        }
    }
    let failed: Vec<&Case> = cases.iter().filter(|c| !c.pass()).collect();
    if !failed.is_empty() {
        let _ = writeln!(s, "\n## Failures\n");
        for c in failed {
            let why = c
                .comparison
                .error
                .clone()
                .unwrap_or_else(|| "tolerance exceeded".to_string());
            let _ = writeln!(s, "- `{}` {}: {why}", c.circuit, c.analysis);
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compare::{Comparison, VectorResult};

    fn case(name: &str, kind: Kind, ratio: f64) -> Case {
        Case {
            circuit: name.to_string(),
            analysis: ".op".to_string(),
            kind,
            comparison: Comparison {
                vectors: vec![VectorResult {
                    name: "v(a)".into(),
                    points: 3,
                    worst_ratio: ratio,
                    worst_at: 0.0,
                    note: String::new(),
                }],
                ..Comparison::default()
            },
        }
    }

    #[test]
    fn report_counts_passes_per_analysis() {
        let cases = vec![
            case("a", Kind::Op, 0.2),
            case("b", Kind::Op, 3.0),
            case("c", Kind::Ac, 0.5),
        ];
        let md = markdown(&cases, "ngspice-99");
        assert!(md.contains("**2 of 3 analyses pass.**"), "{md}");
        assert!(md.contains("| op | 1 | 2 |"));
        assert!(md.contains("| ac | 1 | 1 |"));
        assert!(md.contains("## Failures"));
        assert!(table(&cases).contains("2 of 3 analyses pass"));
    }
}
