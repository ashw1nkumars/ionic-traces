//! Modified nodal analysis: unknown layout, stamping and the operating point.
//!
//! Unknowns are the node voltages (ground eliminated) followed by one branch
//! current per voltage source, inductor, VCVS and CCVS. Branch currents flow
//! from the positive terminal through the element to the negative terminal,
//! which is the SPICE sign convention.

use crate::circuit::*;
use crate::lu::SparseLu;
use crate::result::{Kind, Series, Table};
use crate::sparse::{Pattern, PatternBuilder, SparseMatrix};
use crate::waveform::TimeDefaults;
use std::collections::HashMap;
use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub enum SimError {
    Singular(String),
    NoConvergence(String),
    Invalid(String),
}

impl fmt::Display for SimError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SimError::Singular(m) | SimError::NoConvergence(m) | SimError::Invalid(m) => {
                f.write_str(m)
            }
        }
    }
}

impl std::error::Error for SimError {}

pub type Idx = Option<usize>;

pub struct Layout {
    pub n_nodes: usize,
    pub branch_names: Vec<String>,
    branch_of: HashMap<String, usize>,
    node_names: Vec<String>,
}

impl Layout {
    fn new(c: &Circuit) -> Layout {
        let mut branch_names = Vec::new();
        for e in &c.elements {
            if matches!(
                e.kind,
                ElementKind::VoltageSource { .. }
                    | ElementKind::Inductor { .. }
                    | ElementKind::Vcvs { .. }
                    | ElementKind::Ccvs { .. }
            ) {
                branch_names.push(e.name.clone());
            }
        }
        let n_nodes = c.nodes.len().saturating_sub(1);
        let branch_of = branch_names
            .iter()
            .enumerate()
            .map(|(k, n)| (n.clone(), n_nodes + k))
            .collect();
        Layout {
            n_nodes,
            branch_names,
            branch_of,
            node_names: c.nodes.clone(),
        }
    }

    pub fn size(&self) -> usize {
        self.n_nodes + self.branch_names.len()
    }

    /// Unknown index of a node, `None` for ground.
    pub fn node(&self, id: NodeId) -> Idx {
        if id == GROUND {
            None
        } else {
            Some(id - 1)
        }
    }

    /// Unknown index of the branch current of a named element.
    pub fn branch(&self, name: &str) -> Option<usize> {
        self.branch_of.get(name).copied()
    }

    pub fn unknown_name(&self, idx: usize) -> String {
        if idx < self.n_nodes {
            format!("node `{}`", self.node_names[idx + 1])
        } else {
            format!(
                "branch current of `{}`",
                self.branch_names[idx - self.n_nodes]
            )
        }
    }
}

struct SourceDev {
    name: String,
    src: Source,
    /// Voltage source: the branch row. Current source: the two node rows.
    branch: Idx,
    p: Idx,
    n: Idx,
    /// Set by a DC sweep.
    dc_override: Option<f64>,
}

pub struct System {
    pub circuit: Circuit,
    pub layout: Layout,
    pattern: Pattern,
    statics: Vec<f64>,
    sources: Vec<SourceDev>,
    mat: SparseMatrix<f64>,
    rhs: Vec<f64>,
    work: Vec<f64>,
    lu: SparseLu<f64>,
    defaults: TimeDefaults,
}

type SlotFn<'a> = &'a mut dyn FnMut(Idx, Idx) -> Idx;

struct Built {
    statics: Vec<(usize, f64)>,
    sources: Vec<SourceDev>,
}

fn stamp_linear(c: &Circuit, layout: &Layout, slot: SlotFn) -> Result<Built, SimError> {
    let mut statics = Vec::new();
    let mut sources = Vec::new();
    let mut add = |r: Idx, col: Idx, v: f64| {
        if let Some(s) = slot(r, col) {
            statics.push((s, v));
        }
    };
    let nx = |id: NodeId| layout.node(id);
    for e in &c.elements {
        match &e.kind {
            ElementKind::Resistor { a, b, r } => {
                let (a, b, g) = (nx(*a), nx(*b), 1.0 / r);
                add(a, a, g);
                add(b, b, g);
                add(a, b, -g);
                add(b, a, -g);
            }
            ElementKind::Capacitor { .. } => {}
            ElementKind::Inductor { a, b, .. } => {
                let br = layout.branch(&e.name);
                let (a, b) = (nx(*a), nx(*b));
                add(a, br, 1.0);
                add(b, br, -1.0);
                add(br, a, 1.0);
                add(br, b, -1.0);
            }
            ElementKind::VoltageSource { p, n, src } => {
                let br = layout.branch(&e.name);
                let (p, n) = (nx(*p), nx(*n));
                add(p, br, 1.0);
                add(n, br, -1.0);
                add(br, p, 1.0);
                add(br, n, -1.0);
                sources.push(SourceDev {
                    name: e.name.clone(),
                    src: src.clone(),
                    branch: br,
                    p,
                    n,
                    dc_override: None,
                });
            }
            ElementKind::CurrentSource { p, n, src } => {
                sources.push(SourceDev {
                    name: e.name.clone(),
                    src: src.clone(),
                    branch: None,
                    p: nx(*p),
                    n: nx(*n),
                    dc_override: None,
                });
            }
            ElementKind::Vcvs { p, n, cp, cn, gain } => {
                let br = layout.branch(&e.name);
                let (p, n, cp, cn) = (nx(*p), nx(*n), nx(*cp), nx(*cn));
                add(p, br, 1.0);
                add(n, br, -1.0);
                add(br, p, 1.0);
                add(br, n, -1.0);
                add(br, cp, -gain);
                add(br, cn, *gain);
            }
            ElementKind::Vccs { p, n, cp, cn, gm } => {
                let (p, n, cp, cn) = (nx(*p), nx(*n), nx(*cp), nx(*cn));
                add(p, cp, *gm);
                add(p, cn, -gm);
                add(n, cp, -gm);
                add(n, cn, *gm);
            }
            ElementKind::Cccs { p, n, ctrl, gain } => {
                let ctrl = layout.branch(ctrl);
                add(nx(*p), ctrl, *gain);
                add(nx(*n), ctrl, -gain);
            }
            ElementKind::Ccvs { p, n, ctrl, rm } => {
                let br = layout.branch(&e.name);
                let ctrl = layout.branch(ctrl);
                let (p, n) = (nx(*p), nx(*n));
                add(p, br, 1.0);
                add(n, br, -1.0);
                add(br, p, 1.0);
                add(br, n, -1.0);
                add(br, ctrl, -rm);
            }
            ElementKind::Diode { .. } | ElementKind::Bjt { .. } | ElementKind::Mosfet { .. } => {
                return Err(SimError::Invalid(format!(
                    "line {}: semiconductor devices are not supported yet",
                    e.line
                )));
            }
        }
    }
    Ok(Built { statics, sources })
}

impl System {
    pub fn new(circuit: &Circuit) -> Result<System, SimError> {
        let layout = Layout::new(circuit);
        let n = layout.size();
        let mut pb = PatternBuilder::default();
        {
            let mut register = |r: Idx, c: Idx| {
                if let (Some(r), Some(c)) = (r, c) {
                    pb.add(r, c);
                }
                None
            };
            stamp_linear(circuit, &layout, &mut register)?;
        }
        let pattern = pb.build(n);
        let built = {
            let mut resolve = |r: Idx, c: Idx| match (r, c) {
                (Some(r), Some(c)) => pattern.slot(r, c),
                _ => None,
            };
            stamp_linear(circuit, &layout, &mut resolve)?
        };
        let mut statics = vec![0.0; pattern.nnz()];
        for (s, v) in built.statics {
            statics[s] += v;
        }
        let defaults = circuit
            .analyses
            .iter()
            .find_map(|a| match a {
                Analysis::Tran { tstep, tstop, .. } => Some(TimeDefaults {
                    tstep: *tstep,
                    tstop: *tstop,
                }),
                _ => None,
            })
            .unwrap_or(TimeDefaults {
                tstep: 1e-9,
                tstop: 1.0,
            });
        Ok(System {
            circuit: circuit.clone(),
            mat: SparseMatrix::new(&pattern),
            rhs: vec![0.0; n],
            work: vec![0.0; n],
            lu: SparseLu::new(),
            statics,
            sources: built.sources,
            pattern,
            layout,
            defaults,
        })
    }

    pub fn size(&self) -> usize {
        self.layout.size()
    }

    pub fn pattern(&self) -> &Pattern {
        &self.pattern
    }

    fn load_sources(&mut self) {
        for s in &self.sources {
            let v = s
                .dc_override
                .unwrap_or_else(|| s.src.dc_value(self.defaults));
            match s.branch {
                Some(br) => self.rhs[br] += v,
                None => {
                    if let Some(p) = s.p {
                        self.rhs[p] -= v;
                    }
                    if let Some(n) = s.n {
                        self.rhs[n] += v;
                    }
                }
            }
        }
    }

    /// Forces a source to a fixed DC value, as a DC sweep does. `None` clears it.
    pub fn set_dc_override(&mut self, name: &str, value: Option<f64>) -> bool {
        let name = name.to_ascii_lowercase();
        match self.sources.iter_mut().find(|s| s.name == name) {
            Some(s) => {
                s.dc_override = value;
                true
            }
            None => false,
        }
    }

    /// DC operating point. Returns the unknown vector.
    pub fn op(&mut self) -> Result<Vec<f64>, SimError> {
        self.mat.vals.copy_from_slice(&self.statics);
        self.rhs.fill(0.0);
        self.load_sources();
        if let Err(e) = self.lu.factor(&self.mat) {
            return Err(SimError::Singular(format!(
                "{e} ({})",
                self.layout.unknown_name(e.column)
            )));
        }
        let mut x = self.rhs.clone();
        self.lu.solve(&mut x, &mut self.work);
        Ok(x)
    }

    /// Operating-point table with `v(node)` and `i(element)` series.
    pub fn table_from(&self, x: &[f64]) -> Table {
        Table {
            kind: Kind::Op,
            axis_name: "op".to_string(),
            axis: vec![0.0],
            series: self.series_from(x),
        }
    }

    pub fn series_from(&self, x: &[f64]) -> Vec<Series> {
        let mut out = Vec::new();
        for (k, name) in self.circuit.nodes.iter().enumerate().skip(1) {
            out.push(Series {
                name: format!("v({name})"),
                re: vec![x[k - 1]],
                im: Vec::new(),
            });
        }
        for (k, name) in self.layout.branch_names.iter().enumerate() {
            out.push(Series {
                name: format!("i({name})"),
                re: vec![x[self.layout.n_nodes + k]],
                im: Vec::new(),
            });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::netlist::parse;

    fn op(text: &str) -> Table {
        let c = parse(text).unwrap();
        let mut s = System::new(&c).unwrap();
        let x = s.op().unwrap();
        s.table_from(&x)
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-9 * (1.0 + b.abs())
    }

    #[test]
    fn voltage_divider_and_source_current() {
        let t = op("div\nV1 in 0 10\nR1 in out 1k\nR2 out 0 3k\n");
        assert!(close(t.op_value("v(in)").unwrap(), 10.0));
        assert!(close(t.op_value("v(out)").unwrap(), 7.5));
        assert!(close(t.op_value("i(v1)").unwrap(), -2.5e-3));
    }

    #[test]
    fn current_source_direction() {
        // 1 mA flows from node 0 through the source into `a`.
        let t = op("t\nI1 0 a 1m\nR1 a 0 2k\n");
        assert!(close(t.op_value("v(a)").unwrap(), 2.0));
        let t = op("t\nI1 a 0 1m\nR1 a 0 2k\n");
        assert!(close(t.op_value("v(a)").unwrap(), -2.0));
    }

    #[test]
    fn controlled_sources() {
        let t = op("t\nV1 a 0 2\nR1 a 0 1k\nE1 b 0 a 0 3\nRb b 0 1k\nG1 0 c a 0 1m\nRc c 0 1k\nF1 0 d V1 -2\nRd d 0 1k\nH1 e 0 V1 500\nRe e 0 1k\n");
        assert!(close(t.op_value("v(b)").unwrap(), 6.0));
        assert!(close(t.op_value("v(c)").unwrap(), 2.0));
        // i(V1) = -2 mA, F pushes gain * i(V1) = 4 mA into d.
        assert!(close(t.op_value("v(d)").unwrap(), 4.0));
        assert!(close(t.op_value("v(e)").unwrap(), -1.0));
    }

    #[test]
    fn inductor_is_a_short_at_dc() {
        let t = op("t\nV1 a 0 5\nL1 a b 1m\nR1 b 0 1k\nC1 b 0 1u\n");
        assert!(close(t.op_value("v(b)").unwrap(), 5.0));
        assert!(close(t.op_value("i(l1)").unwrap(), 5e-3));
    }

    #[test]
    fn floating_node_reports_which_unknown() {
        let c = parse("t\nV1 a 0 1\nC1 a b 1u\n").unwrap();
        let mut s = System::new(&c).unwrap();
        let e = s.op().unwrap_err();
        assert!(matches!(e, SimError::Singular(_)));
        assert!(e.to_string().contains("singular"), "{e}");
    }

    #[test]
    fn dc_override_replaces_source_value() {
        let c = parse("t\nV1 a 0 1\nR1 a 0 1k\n").unwrap();
        let mut s = System::new(&c).unwrap();
        assert!(s.set_dc_override("V1", Some(4.0)));
        let x = s.op().unwrap();
        assert!(close(s.table_from(&x).op_value("v(a)").unwrap(), 4.0));
        assert!(!s.set_dc_override("nope", None));
    }

    #[test]
    fn wheatstone_bridge_balance() {
        let t = op("t\nV1 top 0 10\nR1 top a 1k\nR2 a 0 2k\nR3 top b 2k\nR4 b 0 4k\nR5 a b 10k\n");
        let (a, b) = (t.op_value("v(a)").unwrap(), t.op_value("v(b)").unwrap());
        assert!(close(a, b));
        assert!(close(a, 10.0 * 2.0 / 3.0));
    }
}
