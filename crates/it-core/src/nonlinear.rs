//! Nonlinear device instances: Newton linearization, limiting and stamping.

use crate::devices::*;
use crate::mna::Idx;

pub type SlotFn<'a> = &'a mut dyn FnMut(Idx, Idx) -> Idx;

/// Integration coefficients: the charge current is
/// `i = a0 * (q - q_prev) - b * i_prev` (backward Euler has b = 0, trapezoidal 1).
#[derive(Clone, Copy)]
pub struct TranCoef {
    pub a0: f64,
    pub b: f64,
}

#[derive(Clone, Copy)]
pub struct LoadCtx {
    pub gmin: f64,
    pub reltol: f64,
    pub abstol: f64,
    /// First iteration of an operating point: use the initial junction guess.
    pub init: bool,
    pub tran: Option<TranCoef>,
}

/// Charge (or flux) bookkeeping for every storage element.
#[derive(Default, Clone)]
pub struct Charges {
    pub q_prev: Vec<f64>,
    pub i_prev: Vec<f64>,
    pub q_now: Vec<f64>,
    pub i_now: Vec<f64>,
}

impl Charges {
    pub fn new(n: usize) -> Self {
        Charges {
            q_prev: vec![0.0; n],
            i_prev: vec![0.0; n],
            q_now: vec![0.0; n],
            i_now: vec![0.0; n],
        }
    }

    /// Records charge `q` for element `k` and returns its companion current.
    pub fn companion(&mut self, k: usize, tc: &TranCoef, q: f64) -> f64 {
        let i = tc.a0 * (q - self.q_prev[k]) - tc.b * self.i_prev[k];
        self.q_now[k] = q;
        self.i_now[k] = i;
        i
    }
}

#[derive(Default, Clone, Copy)]
pub struct LoadOut {
    pub limited: bool,
    pub nonconv: bool,
}

/// Terminal unknown indices and the matrix slots between them.
pub struct Terms<const N: usize> {
    idx: [Idx; N],
    slots: [[Option<usize>; N]; N],
}

impl<const N: usize> Terms<N> {
    pub fn new(idx: [Idx; N], slot: SlotFn) -> Self {
        let mut slots = [[None; N]; N];
        for t in 0..N {
            for u in 0..N {
                slots[t][u] = slot(idx[t], idx[u]);
            }
        }
        Terms { idx, slots }
    }

    fn v(&self, x: &[f64], t: usize) -> f64 {
        self.idx[t].map_or(0.0, |i| x[i])
    }

    /// Stamps the linearization `i(v) = i0 + g (v - v0)` where `i[t]` is the
    /// current flowing into the device at terminal `t`. `v0` only has to be
    /// right up to a common offset.
    fn stamp(
        &self,
        g: &[[f64; N]; N],
        i0: &[f64; N],
        v0: &[f64; N],
        a: &mut [f64],
        rhs: &mut [f64],
    ) {
        for t in 0..N {
            let Some(row) = self.idx[t] else { continue };
            let mut ieq = i0[t];
            for u in 0..N {
                ieq -= g[t][u] * v0[u];
                if let Some(s) = self.slots[t][u] {
                    a[s] += g[t][u];
                }
            }
            rhs[row] -= ieq;
        }
    }
}

fn near(pred: f64, actual: f64, ctx: &LoadCtx) -> bool {
    (pred - actual).abs() <= ctx.reltol * pred.abs().max(actual.abs()) + ctx.abstol
}

pub struct DiodeDev {
    pub p: DiodeParams,
    t: Terms<2>,
    qk: usize,
    last_i: [f64; 2],
    vcrit: f64,
    v_old: f64,
    i_old: f64,
    g_old: f64,
}

impl DiodeDev {
    pub fn new(p: DiodeParams, anode: Idx, cathode: Idx, qk: usize, slot: SlotFn) -> Self {
        DiodeDev {
            vcrit: p.vcrit(),
            qk,
            last_i: [0.0; 2],
            p,
            t: Terms::new([anode, cathode], slot),
            v_old: 0.0,
            i_old: 0.0,
            g_old: 0.0,
        }
    }

    /// Takes the junction voltage straight from `x`, without limiting.
    pub fn seed(&mut self, x: &[f64], gmin: f64) {
        self.v_old = self.t.v(x, 0) - self.t.v(x, 1);
        let e = self.p.eval(self.v_old, gmin);
        self.i_old = e.i;
        self.g_old = e.g;
    }

    pub fn load(
        &mut self,
        x: &[f64],
        ctx: &LoadCtx,
        ch: &mut Charges,
        a: &mut [f64],
        rhs: &mut [f64],
    ) -> LoadOut {
        let mut out = LoadOut::default();
        let raw = self.t.v(x, 0) - self.t.v(x, 1);
        let v = if ctx.init {
            out.nonconv = true;
            self.vcrit
        } else {
            let (v, lim) = pnjlim(raw, self.v_old, self.p.vte(), self.vcrit);
            out.limited = lim;
            v
        };
        let e = self.p.eval(v, ctx.gmin);
        if !ctx.init {
            let pred = self.i_old + self.g_old * (v - self.v_old);
            out.nonconv |= !near(pred, e.i, ctx);
        }
        self.v_old = v;
        self.i_old = e.i;
        self.g_old = e.g;
        let (mut g, mut i) = (e.g, e.i);
        if let Some(tc) = &ctx.tran {
            i += ch.companion(self.qk, tc, e.q);
            g += tc.a0 * e.c;
        }
        self.t
            .stamp(&[[g, -g], [-g, g]], &[i, -i], &[v, 0.0], a, rhs);
        out
    }
}

pub struct BjtDev {
    pub p: BjtParams,
    t: Terms<3>,
    qk: usize,
    last_i: [f64; 3],
    vbe_old: f64,
    vbc_old: f64,
    prev: BjtEval,
}

impl BjtDev {
    pub fn new(p: BjtParams, c: Idx, b: Idx, e: Idx, qk: usize, slot: SlotFn) -> Self {
        BjtDev {
            qk,
            last_i: [0.0; 3],
            p,
            t: Terms::new([c, b, e], slot),
            vbe_old: 0.0,
            vbc_old: 0.0,
            prev: BjtEval::default(),
        }
    }

    pub fn seed(&mut self, x: &[f64], gmin: f64) {
        let pol = self.p.polarity;
        let (vc, vb, ve) = (self.t.v(x, 0), self.t.v(x, 1), self.t.v(x, 2));
        self.vbe_old = pol * (vb - ve);
        self.vbc_old = pol * (vb - vc);
        self.prev = self.p.eval(self.vbe_old, self.vbc_old, gmin);
    }

    pub fn load(
        &mut self,
        x: &[f64],
        ctx: &LoadCtx,
        ch: &mut Charges,
        a: &mut [f64],
        rhs: &mut [f64],
    ) -> LoadOut {
        let mut out = LoadOut::default();
        let pol = self.p.polarity;
        let (vc, vb, ve) = (self.t.v(x, 0), self.t.v(x, 1), self.t.v(x, 2));
        let (vbe, vbc) = if ctx.init {
            out.nonconv = true;
            (self.p.vcrit_f(), 0.0)
        } else {
            let (vbe, l1) = pnjlim(
                pol * (vb - ve),
                self.vbe_old,
                self.p.vte_f(),
                self.p.vcrit_f(),
            );
            let (vbc, l2) = pnjlim(
                pol * (vb - vc),
                self.vbc_old,
                self.p.vte_r(),
                self.p.vcrit_r(),
            );
            out.limited = l1 || l2;
            (vbe, vbc)
        };
        let e = self.p.eval(vbe, vbc, ctx.gmin);
        if !ctx.init {
            let (dbe, dbc) = (vbe - self.vbe_old, vbc - self.vbc_old);
            let pv = &self.prev;
            let ic = pv.ic + pv.ic_vbe * dbe + pv.ic_vbc * dbc;
            let ib = pv.ib + pv.ib_vbe * dbe + pv.ib_vbc * dbc;
            out.nonconv |= !near(ic, e.ic, ctx) || !near(ib, e.ib, ctx);
        }
        self.vbe_old = vbe;
        self.vbc_old = vbc;
        self.prev = e;
        let (ic, ib) = (pol * e.ic, pol * e.ib);
        let (cb, bb) = (e.ic_vbe + e.ic_vbc, e.ib_vbe + e.ib_vbc);
        let gc = [-e.ic_vbc, cb, -e.ic_vbe];
        let gb = [-e.ib_vbc, bb, -e.ib_vbe];
        let ge = [-(gc[0] + gb[0]), -(gc[1] + gb[1]), -(gc[2] + gb[2])];
        let mut g = [gc, gb, ge];
        let mut i0 = [ic, ib, -(ic + ib)];
        if let Some(tc) = &ctx.tran {
            // Base-emitter charge moves current from the base to the emitter,
            // base-collector charge from the base to the collector.
            let ie = pol * ch.companion(self.qk, tc, e.qbe);
            let icc = pol * ch.companion(self.qk + 1, tc, e.qbc);
            let (ge_, gc_) = (tc.a0 * e.cbe, tc.a0 * e.cbc);
            i0[1] += ie + icc;
            i0[2] -= ie;
            i0[0] -= icc;
            g[1][1] += ge_ + gc_;
            g[1][2] -= ge_;
            g[1][0] -= gc_;
            g[2][2] += ge_;
            g[2][1] -= ge_;
            g[0][0] += gc_;
            g[0][1] -= gc_;
        }
        let vb0 = pol * vbe;
        let v0 = [vb0 - pol * vbc, vb0, 0.0];
        self.last_i = i0;
        self.t.stamp(&g, &i0, &v0, a, rhs);
        out
    }
}

pub struct MosDev {
    pub p: MosParams,
    /// Drain, gate, source, bulk.
    t: Terms<4>,
    qk: usize,
    last_i: [f64; 4],
    vcrit: f64,
    vgs_old: f64,
    vds_old: f64,
    vbs_old: f64,
    mode: f64,
    prev: (f64, f64, MosEval),
    bs_old: (f64, f64),
    bd_old: (f64, f64),
}

impl MosDev {
    pub fn new(p: MosParams, d: Idx, g: Idx, s: Idx, b: Idx, qk: usize, slot: SlotFn) -> Self {
        MosDev {
            qk,
            last_i: [0.0; 4],
            vcrit: vcrit(VT, p.is),
            p,
            t: Terms::new([d, g, s, b], slot),
            vgs_old: 0.0,
            vds_old: 0.0,
            vbs_old: 0.0,
            mode: 1.0,
            prev: (0.0, 0.0, MosEval::default()),
            bs_old: (0.0, 0.0),
            bd_old: (0.0, 0.0),
        }
    }

    pub fn seed(&mut self, x: &[f64], gmin: f64) {
        let pol = self.p.polarity;
        let (vd, vg, vs, vb) = (
            self.t.v(x, 0),
            self.t.v(x, 1),
            self.t.v(x, 2),
            self.t.v(x, 3),
        );
        self.vgs_old = pol * (vg - vs);
        self.vds_old = pol * (vd - vs);
        self.vbs_old = pol * (vb - vs);
        self.mode = if self.vds_old >= 0.0 { 1.0 } else { -1.0 };
        let (g, d) = if self.mode > 0.0 {
            (self.vgs_old, self.vds_old)
        } else {
            (self.vgs_old - self.vds_old, -self.vds_old)
        };
        self.prev = (g, d, self.p.eval(g, d));
        self.bs_old = diode_iv(self.vbs_old, self.p.is, VT, gmin);
        self.bd_old = diode_iv(self.vbs_old - self.vds_old, self.p.is, VT, gmin);
    }

    pub fn load(
        &mut self,
        x: &[f64],
        ctx: &LoadCtx,
        cs: &mut Charges,
        a: &mut [f64],
        rhs: &mut [f64],
    ) -> LoadOut {
        let mut out = LoadOut::default();
        let pol = self.p.polarity;
        let (vd, vg, vs, vb) = (
            self.t.v(x, 0),
            self.t.v(x, 1),
            self.t.v(x, 2),
            self.t.v(x, 3),
        );
        let (vgs, vds, vbs);
        if ctx.init {
            out.nonconv = true;
            vgs = self.p.vto;
            vds = 0.0;
            vbs = -1.0;
        } else {
            let g_raw = pol * (vg - vs);
            let d_raw = pol * (vd - vs);
            let bs_raw = pol * (vb - vs);
            let gd_raw = g_raw - d_raw;
            let bd_raw = bs_raw - d_raw;
            let (gold, dold) = (self.vgs_old, self.vds_old);
            let (g, d);
            // Recompute from the other voltage only when limiting moved it, so
            // an unlimited step is bit-identical to the raw one.
            if dold >= 0.0 {
                g = fetlim(g_raw, gold, self.p.vto);
                let dt = if g == g_raw { d_raw } else { g - gd_raw };
                d = limvds(dt, dold);
            } else {
                let gd = fetlim(gd_raw, gold - dold, self.p.vto);
                let dt = if gd == gd_raw { d_raw } else { g_raw - gd };
                d = -limvds(-dt, -dold);
                g = if gd == gd_raw && d == d_raw {
                    g_raw
                } else {
                    gd + d
                };
            }
            let bs = if d >= 0.0 {
                pnjlim(bs_raw, self.vbs_old, VT, self.vcrit).0
            } else {
                pnjlim(bd_raw, self.vbs_old - self.vds_old, VT, self.vcrit).0 + d
            };
            let lim = g != g_raw || d != d_raw || bs != bs_raw;
            out.limited = lim;
            vgs = g;
            vds = d;
            vbs = bs;
        }
        let vbd = vbs - vds;
        let mode = if vds >= 0.0 { 1.0 } else { -1.0 };
        let (vgs_e, vds_e) = if mode > 0.0 {
            (vgs, vds)
        } else {
            (vgs - vds, -vds)
        };
        let ch = self.p.eval(vgs_e, vds_e);
        let (cbs, gbs) = diode_iv(vbs, self.p.is, VT, ctx.gmin);
        let (cbd, gbd) = diode_iv(vbd, self.p.is, VT, ctx.gmin);
        if !ctx.init {
            let (pv_ge, pv_de, pe) = self.prev;
            if mode == self.mode {
                let pred = pe.id + pe.gm * (vgs_e - pv_ge) + pe.gds * (vds_e - pv_de);
                out.nonconv |= !near(pred, ch.id, ctx);
            } else {
                out.nonconv = true;
            }
            let ps = self.bs_old.0 + self.bs_old.1 * (vbs - self.vbs_old);
            let pd = self.bd_old.0 + self.bd_old.1 * (vbd - (self.vbs_old - self.vds_old));
            out.nonconv |= !near(ps, cbs, ctx) || !near(pd, cbd, ctx);
        }
        self.vgs_old = vgs;
        self.vds_old = vds;
        self.vbs_old = vbs;
        self.mode = mode;
        self.prev = (vgs_e, vds_e, ch);
        self.bs_old = (cbs, gbs);
        self.bd_old = (cbd, gbd);

        // Terminal order d, g, s, b. Channel current flows from the effective
        // drain to the effective source.
        let (di, si) = if mode > 0.0 { (0, 2) } else { (2, 0) };
        let mut g = [[0.0; 4]; 4];
        let mut i0 = [0.0; 4];
        let idrain = pol * ch.id;
        i0[di] += idrain;
        i0[si] -= idrain;
        for (row, sign) in [(di, 1.0), (si, -1.0)] {
            g[row][1] += sign * ch.gm;
            g[row][di] += sign * ch.gds;
            g[row][si] -= sign * (ch.gm + ch.gds);
        }
        // Bulk junctions: bulk-source and bulk-drain diodes.
        i0[3] += pol * (cbs + cbd);
        i0[2] -= pol * cbs;
        i0[0] -= pol * cbd;
        g[3][3] += gbs + gbd;
        g[3][2] -= gbs;
        g[3][0] -= gbd;
        g[2][2] += gbs;
        g[2][3] -= gbs;
        g[0][0] += gbd;
        g[0][3] -= gbd;
        let v0 = [pol * vds, pol * vgs, 0.0, pol * vbs];
        if let Some(tc) = &ctx.tran {
            // Constant overlap capacitances from the gate to source, drain
            // and bulk. `v0` holds actual voltages up to a common offset.
            let (d, gt, so, bu) = (v0[0], v0[1], v0[2], v0[3]);
            for (k, (cap, other, o)) in
                [(self.p.cgs, so, 2), (self.p.cgd, d, 0), (self.p.cgb, bu, 3)]
                    .into_iter()
                    .enumerate()
            {
                let ic = cs.companion(self.qk + k, tc, cap * (gt - other));
                let gc = tc.a0 * cap;
                i0[1] += ic;
                i0[o] -= ic;
                g[1][1] += gc;
                g[1][o] -= gc;
                g[o][o] += gc;
                g[o][1] -= gc;
            }
        }
        self.last_i = i0;
        self.t.stamp(&g, &i0, &v0, a, rhs);
        out
    }
}

pub enum Nonlinear {
    Diode(DiodeDev),
    Bjt(BjtDev),
    Mos(MosDev),
}

impl Nonlinear {
    /// Appends the current into each terminal at the last load, including
    /// the displacement current of the device charges.
    pub fn terminal_currents(&self, out: &mut Vec<f64>) {
        match self {
            Nonlinear::Diode(d) => out.extend_from_slice(&d.last_i),
            Nonlinear::Bjt(d) => out.extend_from_slice(&d.last_i),
            Nonlinear::Mos(d) => out.extend_from_slice(&d.last_i),
        }
    }

    /// Sets the stored junction voltages from `x` so the first Newton
    /// iteration of a `uic` run starts exactly at the initial conditions.
    pub fn seed(&mut self, x: &[f64], gmin: f64) {
        match self {
            Nonlinear::Diode(d) => d.seed(x, gmin),
            Nonlinear::Bjt(d) => d.seed(x, gmin),
            Nonlinear::Mos(d) => d.seed(x, gmin),
        }
    }

    pub fn load(
        &mut self,
        x: &[f64],
        ctx: &LoadCtx,
        ch: &mut Charges,
        a: &mut [f64],
        rhs: &mut [f64],
    ) -> LoadOut {
        match self {
            Nonlinear::Diode(d) => d.load(x, ctx, ch, a, rhs),
            Nonlinear::Bjt(d) => d.load(x, ctx, ch, a, rhs),
            Nonlinear::Mos(d) => d.load(x, ctx, ch, a, rhs),
        }
    }
}
