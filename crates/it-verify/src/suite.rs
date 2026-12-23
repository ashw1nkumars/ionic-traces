//! Runs a directory of netlists through ionic and ngspice.

use crate::compare::{
    compare, compare_oscillators, Comparison, OscSpec, OSC_AMP_TOL, OSC_FREQ_TOL,
};
use crate::ngspice;
use it_core::analysis;
use it_core::circuit::Analysis;
use it_core::netlist::parse;
use it_core::result::Kind;
use std::fs;
use std::path::{Path, PathBuf};

pub struct Case {
    pub circuit: String,
    pub analysis: String,
    pub kind: Kind,
    pub comparison: Comparison,
}

impl Case {
    pub fn pass(&self) -> bool {
        self.comparison.pass()
    }
}

/// Reads `* verify: osc <vector> [freq_tol [amp_tol]]` comment lines. They are
/// plain SPICE comments, so ngspice ignores them.
pub fn oscillator_specs(text: &str) -> Vec<OscSpec> {
    text.lines()
        .filter_map(|l| {
            let rest = l.trim().strip_prefix('*')?.trim().strip_prefix("verify:")?;
            let mut w = rest.split_whitespace();
            if w.next()? != "osc" {
                return None;
            }
            let vector = w.next()?.to_ascii_lowercase();
            let num = |x: Option<&str>, d: f64| x.and_then(|s| s.parse().ok()).unwrap_or(d);
            Some(OscSpec {
                vector,
                freq_tol: num(w.next(), OSC_FREQ_TOL),
                amp_tol: num(w.next(), OSC_AMP_TOL),
            })
        })
        .collect()
}

pub fn kind_of(a: &Analysis) -> Kind {
    match a {
        Analysis::Op => Kind::Op,
        Analysis::Dc { .. } => Kind::Dc,
        Analysis::Tran { .. } => Kind::Tran,
        Analysis::Ac { .. } => Kind::Ac,
    }
}

pub fn kind_label(k: Kind) -> &'static str {
    match k {
        Kind::Op => "op",
        Kind::Dc => "dc",
        Kind::Tran => "tran",
        Kind::Ac => "ac",
    }
}

pub fn netlists_in(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "cir"))
        .collect();
    files.sort();
    Ok(files)
}

/// Verifies one netlist; one case per analysis card it contains.
pub fn verify_file(path: &Path) -> Vec<Case> {
    let name = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let fail = |msg: String| {
        vec![Case {
            circuit: name.clone(),
            analysis: "-".to_string(),
            kind: Kind::Op,
            comparison: Comparison::failure(msg),
        }]
    };
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => return fail(e.to_string()),
    };
    let circuit = match parse(&text) {
        Ok(c) => c,
        Err(e) => return fail(format!("parse error: {e}")),
    };
    let osc = oscillator_specs(&text);
    if circuit.analyses.is_empty() {
        return fail("netlist has no analysis card".to_string());
    }
    circuit
        .analyses
        .iter()
        .map(|a| {
            let kind = kind_of(a);
            let comparison = match ngspice::run(&text, a) {
                Err(e) => Comparison::failure(format!("ngspice: {e}")),
                Ok(reference) => {
                    // AC is compared on ngspice's own frequency points so the
                    // sweep-grid convention cannot hide or cause a mismatch.
                    let ours = match a {
                        Analysis::Ac { .. } => analysis::run_ac_at(&circuit, &reference.axis),
                        _ => analysis::run_internal(&circuit, a),
                    };
                    match ours {
                        Ok(ours) if kind == Kind::Tran && !osc.is_empty() => {
                            compare_oscillators(&reference, &ours, &osc)
                        }
                        Ok(ours) => compare(&reference, &ours),
                        Err(e) => Comparison::failure(format!("ionic: {e}")),
                    }
                }
            };
            Case {
                circuit: name.clone(),
                analysis: ngspice::analysis_card(a),
                kind,
                comparison,
            }
        })
        .collect()
}

pub fn verify_dir(dir: &Path) -> Result<Vec<Case>, String> {
    let mut cases = Vec::new();
    for f in netlists_in(dir)? {
        cases.extend(verify_file(&f));
    }
    Ok(cases)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oscillator_directives_are_read_from_comments() {
        let text = "t\n* verify: osc V(out) 0.03\n* a normal comment\nR1 a 0 1\n* verify: osc v(b) 0.01 0.1\n";
        let s = oscillator_specs(text);
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].vector, "v(out)");
        assert_eq!(s[0].freq_tol, 0.03);
        assert_eq!(s[0].amp_tol, OSC_AMP_TOL);
        assert_eq!(s[1].amp_tol, 0.1);
    }
}
