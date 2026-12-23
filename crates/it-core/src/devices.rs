//! Semiconductor device equations: diode, Ebers-Moll BJT with Early effect
//! and a level 1 MOSFET, plus the junction limiting functions.
//!
//! The formulas and default parameter values follow ngspice so the two
//! simulators agree on the same model cards. Voltages here are already
//! polarity-normalized (as for an NMOS or NPN); the callers apply the sign.

use crate::circuit::{Model, ModelKind};

/// Boltzmann constant and electron charge as used by ngspice (CODATA 2014).
pub const BOLTZMANN: f64 = 1.380_648_52e-23;
pub const CHARGE: f64 = 1.602_176_620_8e-19;
/// Default simulation and nominal temperature: 27 C.
pub const TEMP_K: f64 = 300.15;
pub const VT: f64 = BOLTZMANN * TEMP_K / CHARGE;

const SQRT2: f64 = std::f64::consts::SQRT_2;
const E: f64 = std::f64::consts::E;

/// Junction voltage above which the exponential is considered critical.
pub fn vcrit(vte: f64, is: f64) -> f64 {
    vte * (vte / (SQRT2 * is)).ln()
}

/// SPICE3 junction voltage limiter. Returns the limited voltage and whether
/// it changed the value.
pub fn pnjlim(vnew: f64, vold: f64, vt: f64, vcrit: f64) -> (f64, bool) {
    if vnew > vcrit && (vnew - vold).abs() > 2.0 * vt {
        let v = if vold > 0.0 {
            let arg = (vnew - vold) / vt;
            if arg > 0.0 {
                vold + vt * (2.0 + (arg - 2.0).ln())
            } else {
                vold - vt * (2.0 + (2.0 - arg).ln())
            }
        } else {
            vt * (vnew / vt).ln()
        };
        (v, true)
    } else if vnew < 0.0 {
        let arg = if vold > 0.0 {
            -vold - 1.0
        } else {
            2.0 * vold - 1.0
        };
        if vnew < arg {
            (arg, true)
        } else {
            (vnew, false)
        }
    } else {
        (vnew, false)
    }
}

/// SPICE3 gate-source voltage limiter for MOSFETs.
pub fn fetlim(vnew: f64, vold: f64, vto: f64) -> f64 {
    let vtsthi = (2.0 * (vold - vto)).abs() + 2.0;
    let vtstlo = vtsthi / 2.0 + 2.0;
    let vtox = vto + 3.5;
    let delv = vnew - vold;
    let mut v = vnew;
    if vold >= vto {
        if vold >= vtox {
            if delv <= 0.0 {
                if vnew >= vtox {
                    if -delv > vtstlo {
                        v = vold - vtstlo;
                    }
                } else {
                    v = vnew.max(vto + 2.0);
                }
            } else if delv >= vtsthi {
                v = vold + vtsthi;
            }
        } else if delv <= 0.0 {
            v = vnew.max(vto - 0.5);
        } else {
            v = vnew.min(vto + 4.0);
        }
    } else if delv <= 0.0 {
        if -delv > vtsthi {
            v = vold - vtsthi;
        }
    } else {
        let vtemp = vto + 0.5;
        if vnew <= vtemp {
            if delv > vtstlo {
                v = vold + vtstlo;
            }
        } else {
            v = vtemp;
        }
    }
    v
}

/// SPICE3 drain-source voltage limiter.
pub fn limvds(vnew: f64, vold: f64) -> f64 {
    if vold >= 3.5 {
        if vnew > vold {
            vnew.min(3.0 * vold + 2.0)
        } else if vnew < 3.5 {
            vnew.max(2.0)
        } else {
            vnew
        }
    } else if vnew > vold {
        vnew.min(4.0)
    } else {
        vnew.max(-0.5)
    }
}

/// Shockley current and conductance with gmin, ngspice's diode form.
pub fn diode_iv(v: f64, isat: f64, vte: f64, gmin: f64) -> (f64, f64) {
    if v >= -3.0 * vte {
        let ev = (v / vte).exp();
        (isat * (ev - 1.0) + gmin * v, isat * ev / vte + gmin)
    } else {
        let arg = 3.0 * vte / (v * E);
        let arg = arg * arg * arg;
        (-isat * (1.0 + arg) + gmin * v, isat * 3.0 * arg / v + gmin)
    }
}

/// Reverse-bias form used by the BJT junctions in ngspice.
pub fn bjt_junction_iv(v: f64, isat: f64, vte: f64, gmin: f64) -> (f64, f64) {
    if v > -5.0 * vte {
        let ev = (v / vte).exp();
        (isat * (ev - 1.0) + gmin * v, isat * ev / vte + gmin)
    } else {
        let g = -isat / v + gmin;
        (g * v, g)
    }
}

/// Depletion charge and capacitance of a junction with grading `m`.
pub fn depletion(v: f64, cj0: f64, vj: f64, m: f64, fc: f64) -> (f64, f64) {
    if cj0 == 0.0 {
        return (0.0, 0.0);
    }
    let depl = fc * vj;
    if v < depl {
        let arg = 1.0 - v / vj;
        let sarg = (-m * arg.ln()).exp();
        (vj * cj0 * (1.0 - arg * sarg) / (1.0 - m), cj0 * sarg)
    } else {
        let f1 = vj * (1.0 - (1.0 - fc).powf(1.0 - m)) / (1.0 - m);
        let f2 = (1.0 - fc).powf(1.0 + m);
        let f3 = 1.0 - fc * (1.0 + m);
        let cz2 = cj0 / f2;
        (
            cj0 * f1 + cz2 * (f3 * (v - depl) + (m / (vj + vj)) * (v * v - depl * depl)),
            cz2 * (f3 + m * v / vj),
        )
    }
}

#[derive(Debug, Clone, Copy)]
pub struct DiodeParams {
    pub is: f64,
    pub n: f64,
    pub rs: f64,
    pub cjo: f64,
    pub vj: f64,
    pub m: f64,
    pub tt: f64,
    pub fc: f64,
}

impl DiodeParams {
    pub fn from_model(m: &Model, area: f64) -> DiodeParams {
        DiodeParams {
            is: m.get("is", 1e-14) * area,
            n: m.get("n", 1.0),
            rs: if m.get("rs", 0.0) == 0.0 {
                0.0
            } else {
                m.get("rs", 0.0) / area
            },
            cjo: m.get("cjo", m.get("cj0", 0.0)) * area,
            vj: m.get("vj", 1.0),
            m: m.get("m", 0.5),
            tt: m.get("tt", 0.0),
            fc: m.get("fc", 0.5),
        }
    }

    pub fn vte(&self) -> f64 {
        self.n * VT
    }

    pub fn vcrit(&self) -> f64 {
        vcrit(self.vte(), self.is)
    }

    /// Current, conductance, charge and capacitance at junction voltage `v`.
    pub fn eval(&self, v: f64, gmin: f64) -> DiodeEval {
        let (i, g) = diode_iv(v, self.is, self.vte(), gmin);
        let (qd, cd) = depletion(v, self.cjo, self.vj, self.m, self.fc);
        DiodeEval {
            i,
            g,
            q: qd + self.tt * i,
            c: cd + self.tt * g,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct DiodeEval {
    pub i: f64,
    pub g: f64,
    pub q: f64,
    pub c: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct BjtParams {
    pub is: f64,
    pub bf: f64,
    pub br: f64,
    pub nf: f64,
    pub nr: f64,
    /// Inverse forward Early voltage, 0 when VAF is absent.
    pub inv_vaf: f64,
    pub cje: f64,
    pub vje: f64,
    pub mje: f64,
    pub cjc: f64,
    pub vjc: f64,
    pub mjc: f64,
    pub tf: f64,
    pub tr: f64,
    pub fc: f64,
    /// +1 for NPN, -1 for PNP.
    pub polarity: f64,
}

impl BjtParams {
    pub fn from_model(m: &Model, area: f64) -> BjtParams {
        let vaf = m.get("vaf", m.get("va", 0.0));
        BjtParams {
            is: m.get("is", 1e-16) * area,
            bf: m.get("bf", 100.0),
            br: m.get("br", 1.0),
            nf: m.get("nf", 1.0),
            nr: m.get("nr", 1.0),
            inv_vaf: if vaf == 0.0 { 0.0 } else { 1.0 / vaf },
            cje: m.get("cje", 0.0) * area,
            vje: m.get("vje", 0.75),
            mje: m.get("mje", 0.33),
            cjc: m.get("cjc", 0.0) * area,
            vjc: m.get("vjc", 0.75),
            mjc: m.get("mjc", 0.33),
            tf: m.get("tf", 0.0),
            tr: m.get("tr", 0.0),
            fc: m.get("fc", 0.5),
            polarity: if m.kind == ModelKind::Pnp { -1.0 } else { 1.0 },
        }
    }

    pub fn vte_f(&self) -> f64 {
        self.nf * VT
    }
    pub fn vte_r(&self) -> f64 {
        self.nr * VT
    }
    pub fn vcrit_f(&self) -> f64 {
        vcrit(self.vte_f(), self.is)
    }
    pub fn vcrit_r(&self) -> f64 {
        vcrit(self.vte_r(), self.is)
    }

    /// Terminal currents and their derivatives with respect to the
    /// normalized junction voltages `vbe` and `vbc`.
    pub fn eval(&self, vbe: f64, vbc: f64, gmin: f64) -> BjtEval {
        let (cbe, gbe) = bjt_junction_iv(vbe, self.is, self.vte_f(), gmin);
        let (cbc, gbc) = bjt_junction_iv(vbc, self.is, self.vte_r(), gmin);
        let q1 = 1.0 / (1.0 - self.inv_vaf * vbc);
        let qb = q1;
        let dqb_dvbc = q1 * q1 * self.inv_vaf;
        let ic = (cbe - cbc) / qb - cbc / self.br;
        let ib = cbe / self.bf + cbc / self.br;
        let ic_vbe = gbe / qb;
        let ic_vbc = -gbc / qb - (cbe - cbc) * dqb_dvbc / (qb * qb) - gbc / self.br;
        let (qbe_dep, cbe_dep) = depletion(vbe, self.cje, self.vje, self.mje, self.fc);
        let (qbc_dep, cbc_dep) = depletion(vbc, self.cjc, self.vjc, self.mjc, self.fc);
        BjtEval {
            ic,
            ib,
            ic_vbe,
            ic_vbc,
            ib_vbe: gbe / self.bf,
            ib_vbc: gbc / self.br,
            qbe: qbe_dep + self.tf * cbe / qb,
            cbe: cbe_dep + self.tf * gbe / qb,
            qbc: qbc_dep + self.tr * cbc,
            cbc: cbc_dep + self.tr * gbc,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct BjtEval {
    pub ic: f64,
    pub ib: f64,
    pub ic_vbe: f64,
    pub ic_vbc: f64,
    pub ib_vbe: f64,
    pub ib_vbc: f64,
    pub qbe: f64,
    pub cbe: f64,
    pub qbc: f64,
    pub cbc: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct MosParams {
    pub vto: f64,
    pub beta: f64,
    pub lambda: f64,
    pub cgs: f64,
    pub cgd: f64,
    pub cgb: f64,
    /// Bulk junction saturation current.
    pub is: f64,
    /// +1 for NMOS, -1 for PMOS.
    pub polarity: f64,
}

impl MosParams {
    pub fn from_model(m: &Model, w: f64, l: f64) -> MosParams {
        let polarity = if m.kind == ModelKind::Pmos { -1.0 } else { 1.0 };
        MosParams {
            // Normalized threshold: positive for enhancement devices of either type.
            vto: polarity * m.get("vto", m.get("vt0", 0.0)),
            beta: m.get("kp", 2e-5) * w / l,
            lambda: m.get("lambda", 0.0),
            cgs: m.get("cgso", 0.0) * w,
            cgd: m.get("cgdo", 0.0) * w,
            cgb: m.get("cgbo", 0.0) * l,
            is: m.get("is", 1e-14),
            polarity,
        }
    }

    pub fn eval(&self, vgs: f64, vds: f64) -> MosEval {
        let vgst = vgs - self.vto;
        if vgst <= 0.0 {
            return MosEval::default();
        }
        let betap = self.beta * (1.0 + self.lambda * vds);
        if vgst <= vds {
            MosEval {
                id: 0.5 * betap * vgst * vgst,
                gm: betap * vgst,
                gds: self.lambda * self.beta * vgst * vgst * 0.5,
            }
        } else {
            MosEval {
                id: betap * vds * (vgst - 0.5 * vds),
                gm: betap * vds,
                gds: betap * (vgst - vds) + self.lambda * self.beta * vds * (vgst - 0.5 * vds),
            }
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct MosEval {
    pub id: f64,
    pub gm: f64,
    pub gds: f64,
}

/// Parameters each model kind understands. Anything else is rejected so a
/// card never silently simulates something other than what it says.
pub fn supported_params(kind: ModelKind) -> &'static [&'static str] {
    match kind {
        ModelKind::Diode => &["is", "n", "rs", "cjo", "cj0", "vj", "m", "tt", "fc"],
        ModelKind::Npn | ModelKind::Pnp => &[
            "is", "bf", "br", "nf", "nr", "vaf", "va", "cje", "vje", "mje", "cjc", "vjc", "mjc",
            "tf", "tr", "fc",
        ],
        ModelKind::Nmos | ModelKind::Pmos => &[
            "level", "vto", "vt0", "kp", "lambda", "cgso", "cgdo", "cgbo", "is",
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn model(kind: ModelKind, params: &[(&str, f64)]) -> Model {
        Model {
            name: "m".into(),
            kind,
            params: params
                .iter()
                .map(|(k, v)| (k.to_string(), *v))
                .collect::<BTreeMap<_, _>>(),
        }
    }

    fn fd(f: impl Fn(f64) -> f64, x: f64) -> f64 {
        let h = 1e-7 * (1.0 + x.abs());
        (f(x + h) - f(x - h)) / (2.0 * h)
    }

    #[test]
    fn thermal_voltage_at_27c() {
        assert!((VT - 0.025865).abs() < 1e-5);
    }

    #[test]
    fn diode_derivative_matches_finite_difference() {
        let vte = VT;
        for v in [-1.0, -0.3, -0.05, 0.0, 0.3, 0.6, 0.7] {
            let (_, g) = diode_iv(v, 1e-14, vte, 1e-12);
            let n = fd(|x| diode_iv(x, 1e-14, vte, 1e-12).0, v);
            assert!((g - n).abs() <= 1e-5 * g.abs() + 1e-15, "v {v}: {g} vs {n}");
        }
    }

    #[test]
    fn bjt_jacobian_matches_finite_difference() {
        let p = BjtParams::from_model(
            &model(
                ModelKind::Npn,
                &[("is", 1e-15), ("bf", 120.0), ("br", 2.0), ("vaf", 60.0)],
            ),
            1.0,
        );
        for (vbe, vbc) in [
            (0.65, -3.0),
            (0.7, 0.5),
            (0.0, 0.0),
            (-0.2, -1.0),
            (0.72, 0.6),
        ] {
            let e = p.eval(vbe, vbc, 1e-12);
            let tol = |g: f64| 1e-4 * g.abs() + 1e-14;
            assert!((e.ic_vbe - fd(|x| p.eval(x, vbc, 1e-12).ic, vbe)).abs() < tol(e.ic_vbe));
            assert!((e.ic_vbc - fd(|x| p.eval(vbe, x, 1e-12).ic, vbc)).abs() < tol(e.ic_vbc));
            assert!((e.ib_vbe - fd(|x| p.eval(x, vbc, 1e-12).ib, vbe)).abs() < tol(e.ib_vbe));
            assert!((e.ib_vbc - fd(|x| p.eval(vbe, x, 1e-12).ib, vbc)).abs() < tol(e.ib_vbc));
        }
    }

    #[test]
    fn bjt_forward_active_gain_and_early_effect() {
        let p = BjtParams::from_model(&model(ModelKind::Npn, &[("bf", 100.0), ("vaf", 50.0)]), 1.0);
        let lo = p.eval(0.65, -1.0, 0.0);
        let hi = p.eval(0.65, -6.0, 0.0);
        assert!((lo.ic / lo.ib - 100.0 * (1.0 + 1.0 / 50.0)).abs() < 0.5);
        assert!(hi.ic > lo.ic, "collector current rises with Vce");
    }

    #[test]
    fn mos_regions_and_continuity() {
        let p = MosParams::from_model(
            &model(
                ModelKind::Nmos,
                &[("vto", 1.0), ("kp", 1e-4), ("lambda", 0.02)],
            ),
            10e-6,
            1e-6,
        );
        assert_eq!(p.eval(0.5, 3.0).id, 0.0);
        let sat = p.eval(3.0, 5.0);
        assert!((sat.id - 0.5 * 1e-3 * 4.0 * (1.0 + 0.02 * 5.0)).abs() < 1e-12);
        let at = p.eval(3.0, 2.0 - 1e-9);
        let just = p.eval(3.0, 2.0 + 1e-9);
        assert!((at.id - just.id).abs() < 1e-9 * at.id);
        for (vgs, vds) in [(3.0, 0.5), (3.0, 4.0), (1.5, 0.2)] {
            let e = p.eval(vgs, vds);
            assert!((e.gm - fd(|x| p.eval(x, vds).id, vgs)).abs() < 1e-5 * e.gm.abs() + 1e-12);
            assert!((e.gds - fd(|x| p.eval(vgs, x).id, vds)).abs() < 1e-5 * e.gds.abs() + 1e-12);
        }
    }

    #[test]
    fn pmos_threshold_is_normalized() {
        let p = MosParams::from_model(&model(ModelKind::Pmos, &[("vto", -1.0)]), 1e-4, 1e-4);
        assert_eq!(p.vto, 1.0);
        assert_eq!(p.polarity, -1.0);
    }

    #[test]
    fn limiters_bound_the_step() {
        let vc = vcrit(VT, 1e-14);
        let (v, limited) = pnjlim(5.0, 0.6, VT, vc);
        assert!(limited && v < 1.0, "{v}");
        let (v, limited) = pnjlim(0.62, 0.6, VT, vc);
        assert!(!limited && v == 0.62);
        assert!(fetlim(20.0, 1.0, 1.0) <= 1.0 + 4.0);
        assert!(limvds(30.0, 1.0) <= 4.0);
    }

    #[test]
    fn depletion_is_continuous_at_fc() {
        let (cj0, vj, m, fc) = (1e-12, 0.8, 0.4, 0.5);
        let edge = fc * vj;
        let (q1, c1) = depletion(edge - 1e-9, cj0, vj, m, fc);
        let (q2, c2) = depletion(edge + 1e-9, cj0, vj, m, fc);
        assert!((q1 - q2).abs() < 1e-18 && (c1 - c2).abs() < 1e-18);
        let (_, c0) = depletion(0.0, cj0, vj, m, fc);
        assert!((c0 - cj0).abs() < 1e-20);
    }
}
