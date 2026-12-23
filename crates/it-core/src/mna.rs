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
use crate::scalar::{Complex, Scalar};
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

/// Conductance used to hold `.ic` nodes during the operating point.
const IC_CONDUCTANCE: f64 = 1e10;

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

/// Frequencies of an `.ac` card, following ngspice 47's sweep rules as
/// measured on it: octave and short decade sweeps are an exact geometric grid
/// from `fstart` that stops at the last point not above `fstop`; a decade sweep
/// that spans more than one decade is stretched so its last point is `fstop`.
pub fn ac_frequencies(sweep: AcSweep, points: usize, fstart: f64, fstop: f64) -> Vec<f64> {
    let n = points as f64;
    let ratio = fstop / fstart;
    match sweep {
        AcSweep::Lin => {
            if points == 1 {
                vec![fstart]
            } else {
                (0..points)
                    .map(|k| fstart + (fstop - fstart) * k as f64 / (n - 1.0))
                    .collect()
            }
        }
        AcSweep::Dec if ratio > 10.0 * (1.0 + 1e-9) => {
            let intervals = ((n * ratio.log10() + 0.005).floor() as usize).max(1);
            let delta = ratio.powf(1.0 / intervals as f64);
            let mut f: Vec<f64> = (0..=intervals)
                .map(|k| fstart * delta.powi(k as i32))
                .collect();
            f[intervals] = fstop;
            f
        }
        AcSweep::Dec | AcSweep::Oct => {
            let base = if sweep == AcSweep::Dec { 10f64 } else { 2f64 };
            let mut out = Vec::new();
            let mut k = 0;
            loop {
                let f = fstart * base.powf(k as f64 / n);
                if f > fstop * (1.0 + 1.5e-3) {
                    break;
                }
                out.push(f);
                k += 1;
            }
            out
        }
    }
}

/// ngspice defaults for local truncation error control.
const TRTOL: f64 = 7.0;
const CHGTOL: f64 = 1e-14;

/// State of a running transient, advanced by `System::tran_step`.
pub struct TranRun {
    pub t: f64,
    h: f64,
    pub x: Vec<f64>,
    x_new: Vec<f64>,
    /// Time tolerance for landing on breakpoints and the end of a step.
    eps: f64,
    tstop: f64,
    hmax: f64,
    hmin: f64,
    h_init: f64,
    /// Accepted points usable for divided differences, counting the latest.
    hist: usize,
    delta: [f64; 4],
    q1: Vec<f64>,
    q2: Vec<f64>,
    force_be: bool,
    pub steps: usize,
    pub rejected: usize,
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

struct CapDev {
    a: Idx,
    b: Idx,
    c: f64,
    ic: Option<f64>,
    slots: [[Option<usize>; 2]; 2],
    qk: usize,
}

struct IndDev {
    l: f64,
    ic: Option<f64>,
    br: usize,
    slot_brbr: Option<usize>,
    qk: usize,
}

pub struct System {
    pub circuit: Circuit,
    pub layout: Layout,
    pattern: Pattern,
    statics: Vec<f64>,
    sources: Vec<SourceDev>,
    nonlinear: Vec<Nonlinear>,
    caps: Vec<CapDev>,
    inds: Vec<IndDev>,
    charges: Charges,
    ic_nodes: Vec<(usize, f64)>,
    node_diag: Vec<usize>,
    mat: SparseMatrix<f64>,
    rhs: Vec<f64>,
    work: Vec<f64>,
    xn: Vec<f64>,
    lu: SparseLu<f64>,
    defaults: TimeDefaults,
    dc_ic_force: bool,
}

struct Built {
    statics: Vec<(usize, f64)>,
    sources: Vec<SourceDev>,
    nonlinear: Vec<Nonlinear>,
    caps: Vec<CapDev>,
    inds: Vec<IndDev>,
    n_charges: usize,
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
    let mut caps = Vec::new();
    let mut inds = Vec::new();
    let mut nq = 0usize;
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
            ElementKind::Capacitor { a, b, c: cap, ic } => {
                let (a, b) = (nx(*a), nx(*b));
                let idx = [a, b];
                let mut slots = [[None; 2]; 2];
                for t in 0..2 {
                    for u in 0..2 {
                        slots[t][u] = (st.slot)(idx[t], idx[u]);
                    }
                }
                caps.push(CapDev {
                    a,
                    b,
                    c: *cap,
                    ic: *ic,
                    slots,
                    qk: nq,
                });
                nq += 1;
            }
            ElementKind::Inductor { a, b, l, ic } => {
                let br = layout.branch(&e.name);
                let (a, b) = (nx(*a), nx(*b));
                st.add(a, br, 1.0);
                st.add(b, br, -1.0);
                st.add(br, a, 1.0);
                st.add(br, b, -1.0);
                inds.push(IndDev {
                    l: *l,
                    ic: *ic,
                    br: br.expect("inductor has a branch"),
                    slot_brbr: (st.slot)(br, br),
                    qk: nq,
                });
                nq += 1;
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
                nonlinear.push(Nonlinear::Diode(DiodeDev::new(
                    p,
                    inner,
                    k,
                    nq,
                    &mut *st.slot,
                )));
                nq += 1;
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
                    nq,
                    &mut *st.slot,
                )));
                nq += 2;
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
                    nq,
                    &mut *st.slot,
                )));
                nq += 3;
            }
        }
    }
    Ok(Built {
        statics: st.statics,
        sources,
        nonlinear,
        caps,
        inds,
        n_charges: nq,
    })
}

#[derive(Clone, Copy)]
struct NewtonCfg {
    src_scale: f64,
    gshunt: f64,
    init: bool,
    max_iter: usize,
    /// Source evaluation time; `None` means the DC value.
    time: Option<f64>,
    tran: Option<TranCoef>,
    /// Hold `.ic` nodes at their values (operating point before a transient).
    ic_force: bool,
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
            caps: built.caps,
            inds: built.inds,
            charges: Charges::new(built.n_charges),
            ic_nodes: circuit
                .initial_conditions
                .iter()
                .filter_map(|(id, v)| layout.node(*id).map(|i| (i, *v)))
                .collect(),
            node_diag,
            pattern,
            layout,
            defaults,
            dc_ic_force: false,
        })
    }

    pub fn size(&self) -> usize {
        self.layout.size()
    }

    /// How the sparse LU has been used so far: full factorizations, numeric
    /// refactors and refactors that had to re-pivot.
    pub fn lu_stats(&self) -> crate::lu::LuStats {
        self.lu.stats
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

    fn load_sources(&mut self, scale: f64, time: Option<f64>) {
        for s in &self.sources {
            let raw = match (s.dc_override, time) {
                (Some(v), _) => v,
                (None, Some(t)) => s.src.value_at(t, self.defaults),
                (None, None) => s.src.dc_value(self.defaults),
            };
            let v = scale * raw;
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
            self.load_sources(cfg.src_scale, cfg.time);
            if cfg.ic_force {
                for &(i, v) in &self.ic_nodes {
                    self.mat.vals[self.node_diag[i]] += IC_CONDUCTANCE;
                    self.rhs[i] += IC_CONDUCTANCE * v;
                }
            }
            let ctx = LoadCtx {
                gmin,
                reltol,
                abstol,
                init: cfg.init && iter == 1,
                tran: cfg.tran,
            };
            let mut limited = false;
            let mut nonconv = false;
            for d in &mut self.nonlinear {
                let o = d.load(
                    x,
                    &ctx,
                    &mut self.charges,
                    &mut self.mat.vals,
                    &mut self.rhs,
                );
                limited |= o.limited;
                nonconv |= o.nonconv;
            }
            if let Some(tc) = &cfg.tran {
                self.load_reactive(x, tc);
            }
            if let Err(e) = self.lu.factor(&self.mat) {
                return Err(self.singular(e));
            }
            self.xn.copy_from_slice(&self.rhs);
            self.lu.solve(&mut self.xn, &mut self.work);
            // A transient needs a second pass even for linear circuits so the
            // stored charges belong to the solution, not to the previous iterate.
            if self.nonlinear.is_empty() && cfg.tran.is_none() {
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

    fn base_cfg(&self) -> NewtonCfg {
        NewtonCfg {
            src_scale: 1.0,
            gshunt: 0.0,
            init: true,
            max_iter: 100,
            time: None,
            tran: None,
            ic_force: self.dc_ic_force,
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
                ..self.base_cfg()
            };
            self.newton(x, cfg)?;
            if g <= self.circuit.options.gmin {
                break;
            }
            g /= 10.0;
        }
        let cfg = NewtonCfg {
            init: false,
            ..self.base_cfg()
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
                ..self.base_cfg()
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
        let first_err = match self.newton(x, self.base_cfg()) {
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

    /// Number of terminals of an element, in SPICE order.
    pub fn pin_count(kind: &ElementKind) -> usize {
        match kind {
            ElementKind::Bjt { .. } => 3,
            ElementKind::Mosfet { .. } | ElementKind::Vcvs { .. } | ElementKind::Vccs { .. } => 4,
            _ => 2,
        }
    }

    /// Current flowing into every terminal of every element, elements in
    /// netlist order and terminals in SPICE order, at solution `x` and time
    /// `t`. A two-terminal part reports `[i, -i]` with `i` from the first
    /// terminal through the part to the second. Semiconductor and capacitor
    /// currents come from the last transient load.
    pub fn pin_currents(&self, x: &[f64], t: f64, out: &mut Vec<f64>) {
        out.clear();
        let v = |id: NodeId| self.layout.node(id).map_or(0.0, |i| x[i]);
        let (mut ci, mut li, mut ni) = (0, 0, 0);
        for e in &self.circuit.elements {
            let pair = |i: f64, out: &mut Vec<f64>| {
                out.push(i);
                out.push(-i);
            };
            match &e.kind {
                ElementKind::Resistor { a, b, r } => pair((v(*a) - v(*b)) / r, out),
                ElementKind::Capacitor { .. } => {
                    let k = self.caps[ci].qk;
                    ci += 1;
                    pair(self.charges.i_now[k], out);
                }
                ElementKind::Inductor { .. } => {
                    li += 1;
                    pair(x[self.inds[li - 1].br], out);
                }
                ElementKind::VoltageSource { .. } | ElementKind::Ccvs { .. } => {
                    pair(self.layout.branch(&e.name).map_or(0.0, |b| x[b]), out)
                }
                ElementKind::Vcvs { .. } => {
                    pair(self.layout.branch(&e.name).map_or(0.0, |b| x[b]), out);
                    out.extend([0.0, 0.0]);
                }
                ElementKind::CurrentSource { .. } => {
                    let s = self.sources.iter().find(|s| s.name == e.name);
                    pair(
                        s.map_or(0.0, |s| {
                            s.dc_override
                                .unwrap_or_else(|| s.src.value_at(t, self.defaults))
                        }),
                        out,
                    );
                }
                ElementKind::Vccs { cp, cn, gm, .. } => {
                    pair(gm * (v(*cp) - v(*cn)), out);
                    out.extend([0.0, 0.0]);
                }
                ElementKind::Cccs { ctrl, gain, .. } => {
                    pair(gain * self.layout.branch(ctrl).map_or(0.0, |b| x[b]), out)
                }
                ElementKind::Diode { .. }
                | ElementKind::Bjt { .. }
                | ElementKind::Mosfet { .. } => {
                    ni += 1;
                    self.nonlinear[ni - 1].terminal_currents(out);
                }
            }
        }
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

    /// Evaluates every storage element at `x` and makes it the integration
    /// history: charges become `q_prev`, currents are zero.
    fn init_charges(&mut self, x: &[f64]) {
        let opts = &self.circuit.options;
        let ctx = LoadCtx {
            gmin: opts.gmin,
            reltol: opts.reltol,
            abstol: opts.abstol,
            init: false,
            tran: Some(TranCoef { a0: 0.0, b: 0.0 }),
        };
        self.rhs.fill(0.0);
        for d in &mut self.nonlinear {
            d.load(
                x,
                &ctx,
                &mut self.charges,
                &mut self.mat.vals,
                &mut self.rhs,
            );
        }
        for c in &self.caps {
            let v = c.a.map_or(0.0, |i| x[i]) - c.b.map_or(0.0, |i| x[i]);
            self.charges.q_now[c.qk] = c.c * v;
        }
        for l in &self.inds {
            self.charges.q_now[l.qk] = l.l * x[l.br];
        }
        self.charges.q_prev.copy_from_slice(&self.charges.q_now);
        self.charges.i_prev.fill(0.0);
    }

    /// Initial state of a transient: operating point (or the initial
    /// conditions with `uic`) and the integration history.
    fn tran_init(&mut self, uic: bool) -> Result<Vec<f64>, SimError> {
        let n = self.size();
        let mut x = vec![0.0; n];
        if uic {
            for &(i, v) in &self.ic_nodes {
                x[i] = v;
            }
            // Start every junction from the initial node voltages; limiting
            // against zero would turn on the wrong side of a latch.
            let gmin = self.circuit.options.gmin;
            for d in &mut self.nonlinear {
                d.seed(&x, gmin);
            }
        } else {
            self.dc_ic_force = !self.ic_nodes.is_empty();
            let r = self.solve_dc_from_scratch(&mut x);
            self.dc_ic_force = false;
            r?;
        }
        self.init_charges(&x);
        if uic {
            for c in &self.caps {
                if let Some(v) = c.ic {
                    self.charges.q_prev[c.qk] = c.c * v;
                }
            }
            for l in &self.inds {
                if let Some(i) = l.ic {
                    self.charges.q_prev[l.qk] = l.l * i;
                }
            }
        }
        Ok(x)
    }

    fn make_run(&self, x: Vec<f64>, tstop: f64, hmax: f64, hmin: f64, h_init: f64) -> TranRun {
        TranRun {
            t: 0.0,
            h: h_init,
            x_new: x.clone(),
            x,
            eps: 1e-12 * tstop.min(1e3 * hmax).max(1e-30),
            tstop,
            hmax,
            hmin,
            h_init,
            hist: 1,
            delta: [0.0; 4],
            q1: self.charges.q_prev.clone(),
            q2: self.charges.q_prev.clone(),
            force_be: true,
            steps: 0,
            rejected: 0,
        }
    }

    /// Prepares a transient run for a `.tran tstep tstop [tmax]` request.
    pub fn tran_start(
        &mut self,
        tstep: f64,
        tstop: f64,
        tmax: Option<f64>,
        uic: bool,
    ) -> Result<TranRun, SimError> {
        self.defaults = TimeDefaults { tstep, tstop };
        let x = self.tran_init(uic)?;
        let hmax = tmax.unwrap_or(tstep).min(tstop / 50.0).max(tstop * 1e-9);
        let h_init = (tstop / 100.0).min(tstep) / 10.0;
        Ok(self.make_run(x, tstop, hmax, tstop * 1e-13, h_init))
    }

    /// Prepares an open-ended run for live stepping: steps never exceed
    /// `hmax` and there is no stop time.
    pub fn tran_start_live(&mut self, hmax: f64, uic: bool) -> Result<TranRun, SimError> {
        self.defaults = TimeDefaults {
            tstep: hmax,
            tstop: 1.0,
        };
        let x = self.tran_init(uic)?;
        Ok(self.make_run(x, f64::INFINITY, hmax, hmax * 1e-9, hmax / 10.0))
    }

    /// Distance to the next waveform corner after `t`.
    fn next_breakpoint(&self, t: f64) -> Option<f64> {
        self.sources
            .iter()
            .filter(|s| s.dc_override.is_none())
            .filter_map(|s| s.src.wave.as_ref()?.next_breakpoint(t, self.defaults))
            .min_by(f64::total_cmp)
    }

    /// Advances one accepted internal step, never past `t_limit`.
    pub fn tran_step(&mut self, run: &mut TranRun, t_limit: f64) -> Result<(), SimError> {
        let (reltol, abstol) = (self.circuit.options.reltol, self.circuit.options.abstol);
        let limit = t_limit.min(run.tstop);
        // A step that would stop a sliver short of a breakpoint or the limit
        // is stretched to reach it; the sliver step itself would be ill-conditioned.
        let sliver = run.eps.max(1e-6 * run.hmax);
        loop {
            let mut h = run.h.min(run.hmax).min(limit - run.t);
            let mut at_bp = false;
            let mut t_end = run.t + h;
            if let Some(bp) = self.next_breakpoint(run.t) {
                if t_end >= bp - sliver {
                    h = bp - run.t;
                    t_end = bp;
                    at_bp = true;
                }
            }
            if t_end >= limit - sliver {
                h = limit - run.t;
                t_end = limit;
                at_bp = false;
            }
            if h < run.hmin {
                if h > 0.0 && run.h <= run.hmin {
                    return Err(SimError::NoConvergence(format!(
                        "timestep too small at t = {:e} s",
                        run.t
                    )));
                }
                if h <= 0.0 {
                    return Ok(());
                }
            }
            let use_be = run.force_be;
            let tc = if use_be {
                TranCoef {
                    a0: 1.0 / h,
                    b: 0.0,
                }
            } else {
                TranCoef {
                    a0: 2.0 / h,
                    b: 1.0,
                }
            };
            run.x_new.copy_from_slice(&run.x);
            let cfg = NewtonCfg {
                init: false,
                max_iter: 20,
                time: Some(run.t + h),
                tran: Some(tc),
                ..self.base_cfg()
            };
            if self.newton(&mut run.x_new, cfg).is_err() {
                run.rejected += 1;
                run.h = h / 8.0;
                if run.h < run.hmin {
                    return Err(SimError::NoConvergence(format!(
                        "timestep too small at t = {:e} s",
                        run.t
                    )));
                }
                continue;
            }
            // Local truncation error from divided differences of the charges.
            let order = if use_be { 1 } else { 2 };
            let mut new_h = 2.0 * h;
            if run.hist > order {
                let mut dt = [h, run.delta[0], run.delta[1], run.delta[2]];
                if run.hist < 3 {
                    dt[2] = 0.0;
                }
                let factor = if use_be { 0.5 } else { 1.0 / 12.0 };
                let mut best = f64::INFINITY;
                for k in 0..self.charges.q_now.len() {
                    let ch = &self.charges;
                    let volttol = abstol + reltol * ch.i_now[k].abs().max(ch.i_prev[k].abs());
                    let chargetol =
                        reltol * ch.q_now[k].abs().max(ch.q_prev[k].abs()).max(CHGTOL) / h;
                    let tol = volttol.max(chargetol);
                    let mut diff = [ch.q_now[k], ch.q_prev[k], run.q1[k], run.q2[k], 0.0];
                    let mut dtmp = [dt[0], dt[1], dt[2], dt[3], 0.0];
                    let mut j = order as isize;
                    loop {
                        for i in 0..=(j as usize) {
                            diff[i] = (diff[i] - diff[i + 1]) / dtmp[i];
                        }
                        j -= 1;
                        if j < 0 {
                            break;
                        }
                        for i in 0..=(j as usize) {
                            dtmp[i] = dtmp[i + 1] + dt[i];
                        }
                    }
                    let mut del = TRTOL * tol / abstol.max(factor * diff[0].abs());
                    if order == 2 {
                        del = del.sqrt();
                    }
                    best = best.min(del);
                }
                new_h = best.min(2.0 * h);
                if new_h < 0.9 * h && h > run.hmin * 4.0 {
                    run.rejected += 1;
                    run.h = new_h;
                    continue;
                }
            }
            // Accept.
            run.delta = [h, run.delta[0], run.delta[1], run.delta[2]];
            run.q2.copy_from_slice(&run.q1);
            run.q1.copy_from_slice(&self.charges.q_prev);
            self.charges.q_prev.copy_from_slice(&self.charges.q_now);
            self.charges.i_prev.copy_from_slice(&self.charges.i_now);
            run.x.copy_from_slice(&run.x_new);
            run.t = t_end;
            run.steps += 1;
            run.hist += 1;
            run.force_be = false;
            run.h = new_h.min(run.hmax);
            if at_bp {
                run.force_be = true;
                run.hist = 1;
                run.h = run.h.min(run.h_init);
            }
            return Ok(());
        }
    }

    /// Full transient returning every accepted internal step.
    pub fn tran_raw(
        &mut self,
        tstep: f64,
        tstop: f64,
        tmax: Option<f64>,
        uic: bool,
    ) -> Result<Table, SimError> {
        let hmax_user = tmax.unwrap_or(tstep);
        let mut run = self.tran_start(tstep, tstop, Some(hmax_user), uic)?;
        let names = self.output_names();
        let mut axis = Vec::new();
        let mut series: Vec<Vec<f64>> = vec![Vec::new(); names.len()];
        let mut row = Vec::new();
        // With `uic` there is no consistent solution at t = 0 (ngspice does not
        // report one either), so the first row is the first solved step.
        if !uic {
            self.outputs(&run.x, &mut row);
            axis.push(0.0);
            for (s, v) in series.iter_mut().zip(&row) {
                s.push(*v);
            }
        }
        while run.t < tstop * (1.0 - 1e-12) {
            self.tran_step(&mut run, tstop)?;
            self.outputs(&run.x, &mut row);
            axis.push(run.t);
            for (s, v) in series.iter_mut().zip(&row) {
                s.push(*v);
            }
        }
        Ok(Table {
            kind: Kind::Tran,
            axis_name: "time".to_string(),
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

    /// Transient resampled by linear interpolation onto the `tstep` grid
    /// from `tstart` to `tstop`.
    pub fn tran(
        &mut self,
        tstep: f64,
        tstop: f64,
        tstart: f64,
        tmax: Option<f64>,
        uic: bool,
    ) -> Result<Table, SimError> {
        let raw = self.tran_raw(tstep, tstop, tmax, uic)?;
        let n_out = (((tstop - tstart) / tstep) + 1e-9).floor() as usize + 1;
        let mut axis = Vec::with_capacity(n_out);
        let mut series: Vec<Vec<f64>> = vec![Vec::with_capacity(n_out); raw.series.len()];
        let times = &raw.axis;
        let mut k = 0;
        for m in 0..n_out {
            let t = (tstart + m as f64 * tstep).min(tstop);
            while k + 2 < times.len() && times[k + 1] < t {
                k += 1;
            }
            let k1 = (k + 1).min(times.len() - 1);
            let (t0, t1) = (times[k], times[k1]);
            let f = if t1 > t0 {
                ((t - t0) / (t1 - t0)).clamp(0.0, 1.0)
            } else {
                0.0
            };
            for (out, src) in series.iter_mut().zip(&raw.series) {
                out.push(src.re[k] + (src.re[k1] - src.re[k]) * f);
            }
            axis.push(t);
        }
        Ok(Table {
            kind: Kind::Tran,
            axis_name: raw.axis_name,
            axis,
            series: raw
                .series
                .into_iter()
                .zip(series)
                .map(|(s, re)| Series {
                    name: s.name,
                    re,
                    im: Vec::new(),
                })
                .collect(),
        })
    }

    /// Stamps capacitors and inductors for the given integration coefficients.
    fn load_reactive(&mut self, x: &[f64], tc: &TranCoef) {
        for c in &self.caps {
            let v = c.a.map_or(0.0, |i| x[i]) - c.b.map_or(0.0, |i| x[i]);
            let ic = self.charges.companion(c.qk, tc, c.c * v);
            let g = tc.a0 * c.c;
            let ieq = ic - g * v;
            for (t, row) in [c.a, c.b].into_iter().enumerate() {
                let sign = if t == 0 { 1.0 } else { -1.0 };
                if let Some(r) = row {
                    self.rhs[r] -= sign * ieq;
                }
                for (u, s) in c.slots[t].iter().enumerate() {
                    if let Some(s) = s {
                        let su = if u == 0 { 1.0 } else { -1.0 };
                        self.mat.vals[*s] += sign * su * g;
                    }
                }
            }
        }
        for l in &self.inds {
            let i_l = x[l.br];
            self.charges.companion(l.qk, tc, l.l * i_l);
            if let Some(s) = l.slot_brbr {
                self.mat.vals[s] -= tc.a0 * l.l;
            }
            self.rhs[l.br] += -tc.a0 * self.charges.q_prev[l.qk] - tc.b * self.charges.i_prev[l.qk];
        }
    }

    /// Jacobian of the circuit at `x` with the integration coefficient `a0`
    /// (zero gives the conductance matrix, one conductance plus capacitance).
    fn small_signal_matrix(&mut self, x: &[f64], a0: f64) -> Vec<f64> {
        let opts = &self.circuit.options;
        let ctx = LoadCtx {
            gmin: opts.gmin,
            reltol: opts.reltol,
            abstol: opts.abstol,
            init: false,
            tran: Some(TranCoef { a0, b: 0.0 }),
        };
        self.mat.vals.copy_from_slice(&self.statics);
        self.rhs.fill(0.0);
        for d in &mut self.nonlinear {
            d.load(
                x,
                &ctx,
                &mut self.charges,
                &mut self.mat.vals,
                &mut self.rhs,
            );
        }
        self.load_reactive(x, &TranCoef { a0, b: 0.0 });
        self.mat.vals.clone()
    }

    /// AC sweep: linearize at the operating point and solve `(G + jwC) x = b`.
    pub fn ac(
        &mut self,
        sweep: AcSweep,
        points: usize,
        fstart: f64,
        fstop: f64,
    ) -> Result<Table, SimError> {
        let freqs = ac_frequencies(sweep, points, fstart, fstop);
        self.ac_at(&freqs)
    }

    /// AC response at the given frequencies.
    pub fn ac_at(&mut self, freqs: &[f64]) -> Result<Table, SimError> {
        let x0 = self.op()?;
        let g = self.small_signal_matrix(&x0, 0.0);
        let gc = self.small_signal_matrix(&x0, 1.0);
        let n = self.size();
        let mut b = vec![Complex::zero(); n];
        let mut any = false;
        for s in &self.sources {
            if s.src.ac_mag == 0.0 {
                continue;
            }
            any = true;
            let ph = s.src.ac_phase_deg.to_radians();
            let v = Complex::new(s.src.ac_mag * ph.cos(), s.src.ac_mag * ph.sin());
            match s.branch {
                Some(br) => b[br] += v,
                None => {
                    if let Some(p) = s.p {
                        b[p] -= v;
                    }
                    if let Some(q) = s.n {
                        b[q] += v;
                    }
                }
            }
        }
        if !any {
            return Err(SimError::Invalid(
                "`.ac` needs at least one source with an AC magnitude".to_string(),
            ));
        }
        let mut a = SparseMatrix::<Complex>::new(&self.pattern);
        let mut lu = SparseLu::<Complex>::new();
        let names = self.output_names();
        let mut re: Vec<Vec<f64>> = vec![Vec::with_capacity(freqs.len()); names.len()];
        let mut im = re.clone();
        let mut sol = vec![Complex::zero(); n];
        let mut work = vec![Complex::zero(); n];
        for &f in freqs {
            let w = 2.0 * std::f64::consts::PI * f;
            for k in 0..a.vals.len() {
                a.vals[k] = Complex::new(g[k], w * (gc[k] - g[k]));
            }
            if let Err(e) = lu.factor(&a) {
                return Err(self.singular(e));
            }
            sol.copy_from_slice(&b);
            lu.solve(&mut sol, &mut work);
            let base = self.layout.branch_base();
            let picks = (0..self.layout.n_nodes).chain(base..n);
            for (k, idx) in picks.enumerate() {
                re[k].push(sol[idx].re);
                im[k].push(sol[idx].im);
            }
        }
        Ok(Table {
            kind: Kind::Ac,
            axis_name: "frequency".to_string(),
            axis: freqs.to_vec(),
            series: names
                .into_iter()
                .zip(re.into_iter().zip(im))
                .map(|(name, (re, im))| Series { name, re, im })
                .collect(),
        })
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
            init: false,
            max_iter: 50,
            ..self.base_cfg()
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

    fn tran(text: &str) -> Table {
        let c = parse(text).unwrap();
        let mut s = System::new(&c).unwrap();
        let Analysis::Tran {
            tstep,
            tstop,
            tstart,
            tmax,
            uic,
        } = c.analyses[0].clone()
        else {
            panic!("no .tran")
        };
        s.tran(tstep, tstop, tstart, tmax, uic).unwrap()
    }

    #[test]
    fn rc_step_matches_the_exponential() {
        let t =
            tran("rc\nV1 in 0 PULSE(0 5 0 1n 1n 1 2)\nR1 in out 1k\nC1 out 0 1u\n.tran 50u 5m\n");
        let v = &t.get("v(out)").unwrap().re;
        assert_eq!(t.axis.len(), 101);
        for (k, tk) in t.axis.iter().enumerate().skip(1) {
            let want = 5.0 * (1.0 - (-tk / 1e-3).exp());
            assert!((v[k] - want).abs() < 0.01, "t {tk}: {} vs {want}", v[k]);
        }
    }

    #[test]
    fn lc_tank_rings_at_the_resonant_frequency() {
        let t = tran("lc\nL1 a 0 1m\nC1 a 0 1u IC=1\n.tran 0.5u 400u uic\n");
        let v = &t.get("v(a)").unwrap().re;
        // f0 = 1 / (2 pi sqrt(LC)) = 5033 Hz, period 198.7 us.
        let mut crossings = Vec::new();
        for k in 1..v.len() {
            if v[k - 1] > 0.0 && v[k] <= 0.0 {
                let f = v[k - 1] / (v[k - 1] - v[k]);
                crossings.push(t.axis[k - 1] + f * (t.axis[k] - t.axis[k - 1]));
            }
        }
        assert!(crossings.len() >= 2, "{crossings:?}");
        let period = crossings[1] - crossings[0];
        assert!((period - 198.69e-6).abs() < 0.01 * 198.69e-6, "{period}");
    }

    #[test]
    fn steps_land_on_waveform_corners() {
        let c =
            parse("p\nV1 in 0 PULSE(0 1 10u 1u 1u 20u 100u)\nR1 in 0 1k\n.tran 1u 100u\n").unwrap();
        let mut s = System::new(&c).unwrap();
        let mut run = s.tran_start(1e-6, 100e-6, None, false).unwrap();
        let mut times = Vec::new();
        while run.t < 100e-6 * (1.0 - 1e-12) {
            s.tran_step(&mut run, 100e-6).unwrap();
            times.push(run.t);
        }
        for corner in [10e-6, 11e-6, 31e-6, 32e-6] {
            assert!(
                times.iter().any(|t| (t - corner).abs() < 1e-15),
                "no step at {corner}"
            );
        }
    }

    #[test]
    fn step_size_grows_when_nothing_happens() {
        let c =
            parse("rc\nV1 in 0 PULSE(0 1 0 1n 1n 1 2)\nR1 in out 1k\nC1 out 0 1u\n.tran 1u 20m\n")
                .unwrap();
        let mut s = System::new(&c).unwrap();
        let mut run = s.tran_start(1e-6, 20e-3, Some(1e-3), false).unwrap();
        while run.t < 20e-3 * (1.0 - 1e-12) {
            s.tran_step(&mut run, 20e-3).unwrap();
        }
        assert!(run.steps < 400, "{} steps for a settled RC", run.steps);
    }

    #[test]
    fn dot_ic_sets_the_starting_point_without_uic() {
        let t = tran("ic\nR1 a 0 1k\nC1 a 0 1u\n.ic v(a)=2\n.tran 20u 3m\n");
        let v = &t.get("v(a)").unwrap().re;
        assert!((v[0] - 2.0).abs() < 1e-3, "{}", v[0]);
        let want = 2.0 * (-t.axis[50] / 1e-3).exp();
        assert!((v[50] - want).abs() < 0.01);
    }

    #[test]
    fn diode_capacitance_slows_the_edge() {
        let slow = tran("d\nV1 in 0 PULSE(0 5 1u 1n 1n 100u 200u)\nR1 in a 10k\nD1 0 a dm\n.model dm D(IS=1e-14 CJO=100p VJ=0.7)\n.tran 0.1u 20u\n");
        let fast = tran("d\nV1 in 0 PULSE(0 5 1u 1n 1n 100u 200u)\nR1 in a 10k\nD1 0 a dm\n.model dm D(IS=1e-14)\n.tran 0.1u 20u\n");
        let at = |t: &Table| t.get("v(a)").unwrap().re[13];
        assert!(
            at(&slow) < 0.6 * at(&fast),
            "{} vs {}",
            at(&slow),
            at(&fast)
        );
    }

    #[test]
    fn ac_grids_follow_ngspice() {
        use AcSweep::*;
        let g = |s, n, a, b| ac_frequencies(s, n, a, b);
        assert_eq!(g(Dec, 10, 1.0, 100.0).len(), 21);
        assert_eq!(g(Dec, 100, 1e5, 2e7).len(), 231);
        assert_eq!(*g(Dec, 100, 1e5, 2e7).last().unwrap(), 2e7);
        assert!((g(Dec, 100, 1e5, 2e7)[1] / 1e5 - 1.023304).abs() < 1e-6);
        assert_eq!(g(Dec, 7, 10.0, 12345.0).len(), 22);
        assert_eq!(g(Dec, 10, 1.0, 9.0).len(), 10);
        assert_eq!(g(Dec, 10, 1.0, 9.98).len(), 10);
        assert_eq!(g(Dec, 10, 1.0, 9.99).len(), 11);
        assert_eq!(g(Dec, 10, 1.0, 50.0).len(), 17);
        assert_eq!(g(Oct, 5, 1.0, 9.0).len(), 16);
        assert_eq!(g(Lin, 5, 1.0, 9.0), vec![1.0, 3.0, 5.0, 7.0, 9.0]);
    }

    #[test]
    fn rc_low_pass_corner_is_minus_three_db() {
        let c = parse("rc\nV1 in 0 DC 0 AC 1\nR1 in out 1k\nC1 out 0 159.1549n\n").unwrap();
        let mut s = System::new(&c).unwrap();
        let t = s.ac_at(&[1000.0]).unwrap();
        let v = t.get("v(out)").unwrap();
        let mag = v.re[0].hypot(v.im[0]);
        assert!(
            (mag - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-6,
            "{mag}"
        );
        assert!((v.im[0].atan2(v.re[0]).to_degrees() + 45.0).abs() < 1e-3);
    }

    #[test]
    fn ac_without_a_source_is_an_error() {
        let c = parse("rc\nV1 in 0 1\nR1 in 0 1k\n").unwrap();
        let mut s = System::new(&c).unwrap();
        let e = s.ac_at(&[1.0]).unwrap_err();
        assert!(e.to_string().contains("AC magnitude"), "{e}");
    }

    #[test]
    fn bjt_amplifier_has_gain_at_midband() {
        let text = "ce\nVcc vcc 0 12\nVin in 0 DC 0 AC 1\nCin in b 10u\nR1 vcc b 47k\nR2 b 0 10k\nRc vcc c 2.2k\nRe e 0 1k\nCe e 0 100u\nQ1 c b e qn\n.model qn NPN(IS=2e-15 BF=150)\n";
        let c = parse(text).unwrap();
        let mut s = System::new(&c).unwrap();
        let t = s.ac_at(&[10e3]).unwrap();
        let v = t.get("v(c)").unwrap();
        let gain = v.re[0].hypot(v.im[0]);
        assert!(gain > 20.0 && gain < 400.0, "{gain}");
        assert!(v.re[0] < 0.0, "inverting stage");
    }
}
