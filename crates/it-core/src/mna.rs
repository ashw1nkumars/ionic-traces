//! Modified nodal analysis: unknown layout, stamping and the operating point.
//!
//! Unknowns are the node voltages (ground eliminated) followed by one branch
//! current per voltage source, inductor, VCVS and CCVS. Branch currents flow
//! from the positive terminal through the element to the negative terminal,
//! which is the SPICE sign convention.

use crate::circuit::*;
use crate::devices::*;
use crate::lu::SparseLu;
use crate::nonlinear::*;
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
    /// Internal nodes (diode series resistance) sit between nodes and branches.
    pub n_internal: usize,
    pub branch_names: Vec<String>,
    branch_of: HashMap<String, usize>,
    internal_of: HashMap<String, usize>,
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
        let mut internal_of = HashMap::new();
        for e in &c.elements {
            if let ElementKind::Diode { model, .. } = &e.kind {
                if c.models[model].get("rs", 0.0) != 0.0 {
                    internal_of.insert(e.name.clone(), n_nodes + internal_of.len());
                }
            }
        }
        let n_internal = internal_of.len();
        let base = n_nodes + n_internal;
        let branch_of = branch_names
            .iter()
            .enumerate()
            .map(|(k, n)| (n.clone(), base + k))
            .collect();
        Layout {
            n_nodes,
            n_internal,
            branch_names,
            branch_of,
            internal_of,
            node_names: c.nodes.clone(),
        }
    }

    pub fn size(&self) -> usize {
        self.n_nodes + self.n_internal + self.branch_names.len()
    }

    pub fn branch_base(&self) -> usize {
        self.n_nodes + self.n_internal
    }

    /// Unknown index of the internal node of an element, if it has one.
    pub fn internal(&self, name: &str) -> Idx {
        self.internal_of.get(name).copied()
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
    nonlinear: Vec<Nonlinear>,
    node_diag: Vec<usize>,
    mat: SparseMatrix<f64>,
    rhs: Vec<f64>,
    work: Vec<f64>,
    xn: Vec<f64>,
    lu: SparseLu<f64>,
    defaults: TimeDefaults,
}

struct Built {
    statics: Vec<(usize, f64)>,
    sources: Vec<SourceDev>,
    nonlinear: Vec<Nonlinear>,
}

struct Stamper<'a> {
    slot: SlotFn<'a>,
    statics: Vec<(usize, f64)>,
}

impl Stamper<'_> {
    fn add(&mut self, r: Idx, c: Idx, v: f64) {
        if let Some(s) = (self.slot)(r, c) {
            self.statics.push((s, v));
        }
    }
}

fn check_models(c: &Circuit) -> Result<(), SimError> {
    for e in &c.elements {
        let model = match &e.kind {
            ElementKind::Diode { model, .. }
            | ElementKind::Bjt { model, .. }
            | ElementKind::Mosfet { model, .. } => model,
            _ => continue,
        };
        let m = &c.models[model];
        let ok = supported_params(m.kind);
        if let Some(bad) = m.params.keys().find(|k| !ok.contains(&k.as_str())) {
            return Err(SimError::Invalid(format!(
                "line {}: model `{model}` uses parameter `{bad}`, which is not supported (supported: {})",
                e.line,
                ok.join(" ")
            )));
        }
        if m.get("level", 1.0) != 1.0 {
            return Err(SimError::Invalid(format!(
                "line {}: only MOSFET level 1 is supported",
                e.line
            )));
        }
    }
    Ok(())
}

fn build_devices(c: &Circuit, layout: &Layout, slot: SlotFn) -> Result<Built, SimError> {
    let mut st = Stamper {
        slot,
        statics: Vec::new(),
    };
    let mut sources = Vec::new();
    let mut nonlinear = Vec::new();
    let nx = |id: NodeId| layout.node(id);
    for e in &c.elements {
        match &e.kind {
            ElementKind::Resistor { a, b, r } => {
                let (a, b, g) = (nx(*a), nx(*b), 1.0 / r);
                st.add(a, a, g);
                st.add(b, b, g);
                st.add(a, b, -g);
                st.add(b, a, -g);
            }
            ElementKind::Capacitor { .. } => {}
            ElementKind::Inductor { a, b, .. } => {
                let br = layout.branch(&e.name);
                let (a, b) = (nx(*a), nx(*b));
                st.add(a, br, 1.0);
                st.add(b, br, -1.0);
                st.add(br, a, 1.0);
                st.add(br, b, -1.0);
            }
            ElementKind::VoltageSource { p, n, src } => {
                let br = layout.branch(&e.name);
                let (p, n) = (nx(*p), nx(*n));
                st.add(p, br, 1.0);
                st.add(n, br, -1.0);
                st.add(br, p, 1.0);
                st.add(br, n, -1.0);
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
                st.add(p, br, 1.0);
                st.add(n, br, -1.0);
                st.add(br, p, 1.0);
                st.add(br, n, -1.0);
                st.add(br, cp, -gain);
                st.add(br, cn, *gain);
            }
            ElementKind::Vccs { p, n, cp, cn, gm } => {
                let (p, n, cp, cn) = (nx(*p), nx(*n), nx(*cp), nx(*cn));
                st.add(p, cp, *gm);
                st.add(p, cn, -gm);
                st.add(n, cp, -gm);
                st.add(n, cn, *gm);
            }
            ElementKind::Cccs { p, n, ctrl, gain } => {
                let ctrl = layout.branch(ctrl);
                st.add(nx(*p), ctrl, *gain);
                st.add(nx(*n), ctrl, -gain);
            }
            ElementKind::Ccvs { p, n, ctrl, rm } => {
                let br = layout.branch(&e.name);
                let ctrl = layout.branch(ctrl);
                let (p, n) = (nx(*p), nx(*n));
                st.add(p, br, 1.0);
                st.add(n, br, -1.0);
                st.add(br, p, 1.0);
                st.add(br, n, -1.0);
                st.add(br, ctrl, -rm);
            }
            ElementKind::Diode { a, k, model, area } => {
                let p = DiodeParams::from_model(&c.models[model], *area);
                let (a, k) = (nx(*a), nx(*k));
                let inner = match layout.internal(&e.name) {
                    Some(i) => {
                        let g = 1.0 / p.rs;
                        let ai = Some(i);
                        st.add(a, a, g);
                        st.add(ai, ai, g);
                        st.add(a, ai, -g);
                        st.add(ai, a, -g);
                        ai
                    }
                    None => a,
                };
                nonlinear.push(Nonlinear::Diode(DiodeDev::new(p, inner, k, &mut *st.slot)));
            }
            ElementKind::Bjt {
                c: cc,
                b,
                e: ee,
                model,
                area,
            } => {
                let p = BjtParams::from_model(&c.models[model], *area);
                nonlinear.push(Nonlinear::Bjt(BjtDev::new(
                    p,
                    nx(*cc),
                    nx(*b),
                    nx(*ee),
                    &mut *st.slot,
                )));
            }
            ElementKind::Mosfet {
                d,
                g,
                s,
                b,
                model,
                w,
                l,
            } => {
                let p = MosParams::from_model(&c.models[model], *w, *l);
                nonlinear.push(Nonlinear::Mos(MosDev::new(
                    p,
                    nx(*d),
                    nx(*g),
                    nx(*s),
                    nx(*b),
                    &mut *st.slot,
                )));
            }
        }
    }
    Ok(Built {
        statics: st.statics,
        sources,
        nonlinear,
    })
}

#[derive(Clone, Copy)]
struct NewtonCfg {
    src_scale: f64,
    gshunt: f64,
    init: bool,
    max_iter: usize,
}

impl System {
    pub fn new(circuit: &Circuit) -> Result<System, SimError> {
        check_models(circuit)?;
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
            build_devices(circuit, &layout, &mut register)?;
        }
        let pattern = pb.build(n);
        let built = {
            let mut resolve = |r: Idx, c: Idx| match (r, c) {
                (Some(r), Some(c)) => pattern.slot(r, c),
                _ => None,
            };
            build_devices(circuit, &layout, &mut resolve)?
        };
        let mut statics = vec![0.0; pattern.nnz()];
        for (s, v) in built.statics {
            statics[s] += v;
        }
        let node_diag = (0..layout.n_nodes + layout.n_internal)
            .map(|i| pattern.slot(i, i).expect("diagonal is stored"))
            .collect();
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
            xn: vec![0.0; n],
            lu: SparseLu::new(),
            statics,
            sources: built.sources,
            nonlinear: built.nonlinear,
            node_diag,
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

    fn load_sources(&mut self, scale: f64) {
        for s in &self.sources {
            let v = scale
                * s.dc_override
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

    fn singular(&self, e: crate::lu::SingularError) -> SimError {
        SimError::Singular(format!("{e} ({})", self.layout.unknown_name(e.column)))
    }

    /// Newton-Raphson on the DC equations starting from `x`.
    fn newton(&mut self, x: &mut [f64], cfg: NewtonCfg) -> Result<usize, SimError> {
        let opts = &self.circuit.options;
        let (reltol, abstol, vntol, gmin) = (opts.reltol, opts.abstol, opts.vntol, opts.gmin);
        let n_volt = self.layout.n_nodes + self.layout.n_internal;
        for iter in 1..=cfg.max_iter {
            self.mat.vals.copy_from_slice(&self.statics);
            self.rhs.fill(0.0);
            if cfg.gshunt > 0.0 {
                for &s in &self.node_diag {
                    self.mat.vals[s] += cfg.gshunt;
                }
            }
            self.load_sources(cfg.src_scale);
            let ctx = LoadCtx {
                gmin,
                reltol,
                abstol,
                init: cfg.init && iter == 1,
            };
            let mut limited = false;
            let mut nonconv = false;
            for d in &mut self.nonlinear {
                let o = d.load(x, &ctx, &mut self.mat.vals, &mut self.rhs);
                limited |= o.limited;
                nonconv |= o.nonconv;
            }
            if let Err(e) = self.lu.factor(&self.mat) {
                return Err(self.singular(e));
            }
            self.xn.copy_from_slice(&self.rhs);
            self.lu.solve(&mut self.xn, &mut self.work);
            if self.nonlinear.is_empty() {
                x.copy_from_slice(&self.xn);
                return Ok(iter);
            }
            let mut converged = !limited && !nonconv && iter >= 2;
            if converged {
                for k in 0..x.len() {
                    let tol = if k < n_volt { vntol } else { abstol };
                    let (a, b) = (self.xn[k], x[k]);
                    if (a - b).abs() > reltol * a.abs().max(b.abs()) + tol {
                        converged = false;
                        break;
                    }
                }
            }
            if self.xn.iter().any(|v| !v.is_finite()) {
                return Err(SimError::NoConvergence(
                    "Newton iteration diverged to a non-finite value".to_string(),
                ));
            }
            x.copy_from_slice(&self.xn);
            if converged {
                return Ok(iter);
            }
        }
        Err(SimError::NoConvergence(format!(
            "Newton iteration did not converge in {} iterations",
            cfg.max_iter
        )))
    }

    fn base_cfg() -> NewtonCfg {
        NewtonCfg {
            src_scale: 1.0,
            gshunt: 0.0,
            init: true,
            max_iter: 100,
        }
    }

    /// Converges with a large shunt conductance on every node, then relaxes
    /// it by decades down to the plain circuit.
    fn gmin_stepping(&mut self, x: &mut [f64]) -> Result<(), SimError> {
        x.fill(0.0);
        let mut g = 1e-2;
        loop {
            let cfg = NewtonCfg {
                gshunt: g,
                init: g == 1e-2,
                ..Self::base_cfg()
            };
            self.newton(x, cfg)?;
            if g <= self.circuit.options.gmin {
                break;
            }
            g /= 10.0;
        }
        let cfg = NewtonCfg {
            init: false,
            ..Self::base_cfg()
        };
        self.newton(x, cfg).map(|_| ())
    }

    /// Ramps all independent sources from zero to full value.
    fn source_stepping(&mut self, x: &mut [f64]) -> Result<(), SimError> {
        x.fill(0.0);
        let mut scale: f64 = 0.0;
        let mut step: f64 = 0.1;
        let mut saved = x.to_vec();
        let mut first = true;
        while scale < 1.0 {
            let target = (scale + step).min(1.0);
            let cfg = NewtonCfg {
                src_scale: target,
                init: first,
                ..Self::base_cfg()
            };
            match self.newton(x, cfg) {
                Ok(_) => {
                    scale = target;
                    first = false;
                    saved.copy_from_slice(x);
                    step = (step * 2.0).min(0.25);
                }
                Err(e) => {
                    x.copy_from_slice(&saved);
                    step /= 4.0;
                    if step < 1e-5 {
                        return Err(e);
                    }
                }
            }
        }
        Ok(())
    }

    fn solve_dc_from_scratch(&mut self, x: &mut [f64]) -> Result<(), SimError> {
        x.fill(0.0);
        let first_err = match self.newton(x, Self::base_cfg()) {
            Ok(_) => return Ok(()),
            Err(e) => e,
        };
        if self.nonlinear.is_empty() && matches!(first_err, SimError::Singular(_)) {
            return Err(first_err);
        }
        if self.gmin_stepping(x).is_ok() || self.source_stepping(x).is_ok() {
            return Ok(());
        }
        Err(match first_err {
            SimError::Singular(m) => SimError::Singular(m),
            _ => SimError::NoConvergence(
                "operating point failed: Newton, gmin stepping and source stepping all failed"
                    .to_string(),
            ),
        })
    }

    /// DC operating point. Returns the unknown vector.
    pub fn op(&mut self) -> Result<Vec<f64>, SimError> {
        let mut x = vec![0.0; self.size()];
        self.solve_dc_from_scratch(&mut x)?;
        Ok(x)
    }

    /// Names of the output vectors: node voltages then branch currents.
    pub fn output_names(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .circuit
            .nodes
            .iter()
            .skip(1)
            .map(|n| format!("v({n})"))
            .collect();
        out.extend(self.layout.branch_names.iter().map(|n| format!("i({n})")));
        out
    }

    /// Values for `output_names` taken from an unknown vector.
    pub fn outputs(&self, x: &[f64], out: &mut Vec<f64>) {
        out.clear();
        out.extend_from_slice(&x[..self.layout.n_nodes]);
        out.extend_from_slice(&x[self.layout.branch_base()..]);
    }

    /// Operating-point table with `v(node)` and `i(element)` series.
    pub fn table_from(&self, x: &[f64]) -> Table {
        let mut vals = Vec::new();
        self.outputs(x, &mut vals);
        Table {
            kind: Kind::Op,
            axis_name: "op".to_string(),
            axis: vec![0.0],
            series: self
                .output_names()
                .into_iter()
                .zip(vals)
                .map(|(name, v)| Series {
                    name,
                    re: vec![v],
                    im: Vec::new(),
                })
                .collect(),
        }
    }

    /// DC sweep of one source, warm-starting each point from the previous one.
    pub fn dc_sweep(
        &mut self,
        source: &str,
        start: f64,
        stop: f64,
        step: f64,
    ) -> Result<Table, SimError> {
        if !self.set_dc_override(source, Some(start)) {
            return Err(SimError::Invalid(format!(
                "`.dc` source `{source}` is not an independent source"
            )));
        }
        let span = (stop - start) / step;
        if span < -1e-9 {
            return Err(SimError::Invalid(
                "`.dc` step has the wrong sign for the sweep range".to_string(),
            ));
        }
        let points = (span + 1e-9).floor() as usize + 1;
        let names = self.output_names();
        let mut series: Vec<Vec<f64>> = vec![Vec::with_capacity(points); names.len()];
        let mut axis = Vec::with_capacity(points);
        let mut x = vec![0.0; self.size()];
        let mut row = Vec::new();
        let warm = NewtonCfg {
            src_scale: 1.0,
            gshunt: 0.0,
            init: false,
            max_iter: 50,
        };
        for k in 0..points {
            let v = start + step * k as f64;
            self.set_dc_override(source, Some(v));
            let solved = k > 0 && {
                let mut trial = x.clone();
                match self.newton(&mut trial, warm) {
                    Ok(_) => {
                        x = trial;
                        true
                    }
                    Err(_) => false,
                }
            };
            if !solved {
                self.solve_dc_from_scratch(&mut x)?;
            }
            self.outputs(&x, &mut row);
            for (s, v) in series.iter_mut().zip(&row) {
                s.push(*v);
            }
            axis.push(v);
        }
        self.set_dc_override(source, None);
        Ok(Table {
            kind: Kind::Dc,
            axis_name: source.to_ascii_lowercase(),
            axis,
            series: names
                .into_iter()
                .zip(series)
                .map(|(name, re)| Series {
                    name,
                    re,
                    im: Vec::new(),
                })
                .collect(),
        })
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

    fn scalar_diode_solution(vs: f64, r: f64, is: f64) -> f64 {
        let (mut lo, mut hi) = (0.0f64, 1.0f64);
        for _ in 0..200 {
            let v = 0.5 * (lo + hi);
            let id = is * ((v / VT).exp() - 1.0);
            if (vs - v) / r > id {
                lo = v;
            } else {
                hi = v;
            }
        }
        0.5 * (lo + hi)
    }

    #[test]
    fn diode_operating_point_matches_scalar_solution() {
        let t = op("d\nV1 in 0 5\nR1 in a 1k\nD1 a 0 dm\n.model dm D(IS=1e-14)\n");
        let want = scalar_diode_solution(5.0, 1e3, 1e-14);
        let got = t.op_value("v(a)").unwrap();
        assert!((got - want).abs() < 1e-6, "{got} vs {want}");
    }

    #[test]
    fn gmin_and_source_stepping_reach_the_same_point() {
        let text = "d\nV1 in 0 12\nR1 in a 470\nD1 a b dm\nD2 b c dm\nD3 c 0 dm\nR2 b 0 10k\n.model dm D(IS=1e-14 N=1.1)\n";
        let c = parse(text).unwrap();
        let mut s = System::new(&c).unwrap();
        let mut plain = vec![0.0; s.size()];
        s.solve_dc_from_scratch(&mut plain).unwrap();
        let mut g = vec![0.0; s.size()];
        s.gmin_stepping(&mut g).unwrap();
        let mut src = vec![0.0; s.size()];
        s.source_stepping(&mut src).unwrap();
        for k in 0..plain.len() {
            assert!((plain[k] - g[k]).abs() < 1e-6, "gmin stepping, unknown {k}");
            assert!(
                (plain[k] - src[k]).abs() < 1e-6,
                "source stepping, unknown {k}"
            );
        }
    }

    #[test]
    fn dc_sweep_traces_a_diode_curve() {
        let c = parse("d\nV1 in 0 0\nR1 in a 100\nD1 a 0 dm\n.model dm D(IS=1e-14)\n").unwrap();
        let mut s = System::new(&c).unwrap();
        let t = s.dc_sweep("v1", -1.0, 2.0, 0.1).unwrap();
        assert_eq!(t.axis.len(), 31);
        let va = &t.get("v(a)").unwrap().re;
        assert!(
            (va[0] + 1.0).abs() < 1e-6,
            "reverse biased follows the source"
        );
        assert!(va.windows(2).all(|w| w[1] >= w[0] - 1e-12), "monotonic");
        assert!(va[30] > 0.6 && va[30] < 0.9);
    }

    #[test]
    fn series_resistance_uses_an_internal_node() {
        let t = op("d\nV1 in 0 3\nD1 in 0 dm\n.model dm D(IS=1e-14 RS=50)\n");
        let i = -t.op_value("i(v1)").unwrap();
        assert!(i > 0.0 && i < 3.0 / 50.0, "{i}");
        assert_eq!(t.series.len(), 2, "internal nodes are not reported");
    }

    #[test]
    fn unsupported_model_parameters_are_rejected() {
        let c = parse("q\nQ1 c b 0 qn\nR1 c 0 1k\nR2 b 0 1k\n.model qn NPN(RB=100)\n").unwrap();
        let e = System::new(&c).err().expect("should reject");
        assert!(e.to_string().contains("`rb`"), "{e}");
    }

    #[test]
    fn nmos_saturation_matches_hand_calculation() {
        let t =
            op("m\nVdd d 0 5\nVg g 0 3\nM1 d g 0 0 nm W=10u L=1u\n.model nm NMOS(VTO=1 KP=100u)\n");
        // beta = 1 mA/V^2, vgst = 2, id = 0.5 * beta * vgst^2 = 2 mA
        assert!((t.op_value("i(vdd)").unwrap() + 2e-3).abs() < 1e-9);
    }
}
