//! Runs a directory of netlists through ionic and ngspice.

use crate::compare::{compare, Comparison};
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
    if circuit.analyses.is_empty() {
        return fail("netlist has no analysis card".to_string());
    }
    circuit
        .analyses
        .iter()
        .map(|a| {
            let kind = kind_of(a);
            let comparison = match (ngspice::run(&text, a), analysis::run_internal(&circuit, a)) {
                (Ok(reference), Ok(ours)) => compare(&reference, &ours),
                (Err(e), _) => Comparison::failure(format!("ngspice: {e}")),
                (_, Err(e)) => Comparison::failure(format!("ionic: {e}")),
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
