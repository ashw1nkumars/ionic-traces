//! Waveform comparison with the tolerances the suite promises.
//!
//! Every comparison reports `ratio = error / tolerance`; a vector passes when
//! its worst ratio is at most 1.

use it_core::result::{Kind, Series, Table};

/// Absolute floor for voltages (1 mV for transients, 1 uV at DC).
pub const TRAN_ABS_V: f64 = 1e-3;
pub const DC_ABS_V: f64 = 1e-6;
pub const DC_REL: f64 = 1e-3;
pub const TRAN_REL_RANGE: f64 = 1e-2;
/// Current floors are the voltage floors scaled by 1 kohm.
pub const TRAN_ABS_I: f64 = 1e-6;
pub const DC_ABS_I: f64 = 1e-9;
pub const AC_DB: f64 = 0.1;
pub const AC_DEG: f64 = 1.0;

#[derive(Debug, Clone)]
pub struct VectorResult {
    pub name: String,
    pub points: usize,
    pub worst_ratio: f64,
    pub worst_at: f64,
    pub note: String,
}

impl VectorResult {
    pub fn pass(&self) -> bool {
        self.worst_ratio <= 1.0
    }
}

#[derive(Debug, Clone, Default)]
pub struct Comparison {
    pub vectors: Vec<VectorResult>,
    /// Vectors ngspice produced that ionic did not.
    pub missing: Vec<String>,
    pub error: Option<String>,
}

impl Comparison {
    pub fn failure(message: impl Into<String>) -> Self {
        Comparison {
            error: Some(message.into()),
            ..Comparison::default()
        }
    }

    pub fn pass(&self) -> bool {
        self.error.is_none()
            && self.missing.is_empty()
            && !self.vectors.is_empty()
            && self.vectors.iter().all(VectorResult::pass)
    }

    pub fn worst(&self) -> Option<&VectorResult> {
        self.vectors
            .iter()
            .max_by(|a, b| a.worst_ratio.total_cmp(&b.worst_ratio))
    }
}

fn is_current(name: &str) -> bool {
    name.starts_with("i(")
}

pub fn compare(reference: &Table, ours: &Table) -> Comparison {
    if reference.kind != ours.kind {
        return Comparison::failure("analysis kinds differ");
    }
    let mut out = Comparison::default();
    for r in &reference.series {
        let Some(o) = ours.get(&r.name) else {
            out.missing.push(r.name.clone());
            continue;
        };
        let res = match reference.kind {
            Kind::Op | Kind::Dc => compare_dc(reference, ours, r, o),
            Kind::Tran => compare_tran(reference, ours, r, o),
            Kind::Ac => compare_ac(reference, ours, r, o),
        };
        match res {
            Ok(v) => out.vectors.push(v),
            Err(e) => return Comparison::failure(format!("{}: {e}", r.name)),
        }
    }
    out
}

fn compare_dc(rt: &Table, ot: &Table, r: &Series, o: &Series) -> Result<VectorResult, String> {
    if rt.axis.len() != ot.axis.len() {
        return Err(format!(
            "ngspice has {} points, ionic {}",
            rt.axis.len(),
            ot.axis.len()
        ));
    }
    let floor = if is_current(&r.name) {
        DC_ABS_I
    } else {
        DC_ABS_V
    };
    let mut worst = (0.0f64, 0.0f64);
    for k in 0..r.re.len() {
        let tol = (DC_REL * r.re[k].abs().max(o.re[k].abs())).max(floor);
        let ratio = (r.re[k] - o.re[k]).abs() / tol;
        if ratio > worst.0 {
            worst = (ratio, rt.axis[k]);
        }
    }
    Ok(VectorResult {
        name: r.name.clone(),
        points: r.re.len(),
        worst_ratio: worst.0,
        worst_at: worst.1,
        note: String::new(),
    })
}

/// Linear interpolation of `(xs, ys)` at `x`, clamped to the ends. `hint` is a
/// cursor that only moves forward, so a sorted sweep costs linear time.
fn interp(xs: &[f64], ys: &[f64], x: f64, hint: &mut usize) -> f64 {
    while *hint + 1 < xs.len() && xs[*hint + 1] < x {
        *hint += 1;
    }
    if *hint + 1 >= xs.len() {
        return ys[ys.len() - 1];
    }
    let (x0, x1) = (xs[*hint], xs[*hint + 1]);
    if x <= x0 || x1 <= x0 {
        return ys[*hint];
    }
    ys[*hint] + (ys[*hint + 1] - ys[*hint]) * (x - x0) / (x1 - x0)
}

fn compare_tran(rt: &Table, ot: &Table, r: &Series, o: &Series) -> Result<VectorResult, String> {
    let tend = rt
        .axis
        .last()
        .copied()
        .unwrap_or(0.0)
        .min(ot.axis.last().copied().unwrap_or(0.0));
    let mut grid: Vec<f64> = rt
        .axis
        .iter()
        .chain(ot.axis.iter())
        .copied()
        .filter(|t| *t <= tend)
        .collect();
    grid.sort_by(f64::total_cmp);
    grid.dedup();
    let lo = r.re.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = r.re.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let floor = if is_current(&r.name) {
        TRAN_ABS_I
    } else {
        TRAN_ABS_V
    };
    let tol = (TRAN_REL_RANGE * (hi - lo)).max(floor);
    let (mut hr, mut ho) = (0, 0);
    let mut worst = (0.0f64, 0.0f64);
    for &t in &grid {
        let a = interp(&rt.axis, &r.re, t, &mut hr);
        let b = interp(&ot.axis, &o.re, t, &mut ho);
        let ratio = (a - b).abs() / tol;
        if ratio > worst.0 {
            worst = (ratio, t);
        }
    }
    Ok(VectorResult {
        name: r.name.clone(),
        points: grid.len(),
        worst_ratio: worst.0,
        worst_at: worst.1,
        note: String::new(),
    })
}

fn compare_ac(rt: &Table, ot: &Table, r: &Series, o: &Series) -> Result<VectorResult, String> {
    if rt.axis.len() != ot.axis.len() {
        return Err(format!(
            "ngspice has {} frequencies, ionic {}",
            rt.axis.len(),
            ot.axis.len()
        ));
    }
    if r.im.is_empty() || o.im.is_empty() {
        return Err("expected complex data".to_string());
    }
    let mut worst = (0.0f64, 0.0f64);
    for k in 0..r.re.len() {
        let (ma, mb) = (r.re[k].hypot(r.im[k]), o.re[k].hypot(o.im[k]));
        if ma < 1e-12 && mb < 1e-12 {
            continue;
        }
        let db = (20.0 * (ma / mb).log10()).abs();
        let mut dph = (r.im[k].atan2(r.re[k]) - o.im[k].atan2(o.re[k]))
            .to_degrees()
            .abs();
        if dph > 180.0 {
            dph = 360.0 - dph;
        }
        let ratio = (db / AC_DB).max(dph / AC_DEG);
        if ratio.is_nan() {
            return Err(format!("not a number at {} Hz", rt.axis[k]));
        }
        if ratio > worst.0 {
            worst = (ratio, rt.axis[k]);
        }
    }
    Ok(VectorResult {
        name: r.name.clone(),
        points: r.re.len(),
        worst_ratio: worst.0,
        worst_at: worst.1,
        note: String::new(),
    })
}

/// Oscillators are compared by frequency and peak-to-peak amplitude, not
/// point by point: a tiny frequency difference between two correct simulators
/// accumulates into a large phase error after many cycles, so the waveforms
/// cannot match sample for sample even though both are right.
#[derive(Debug, Clone, PartialEq)]
pub struct OscSpec {
    pub vector: String,
    pub freq_tol: f64,
    pub amp_tol: f64,
}

pub const OSC_FREQ_TOL: f64 = 0.02;
pub const OSC_AMP_TOL: f64 = 0.05;

struct OscMetrics {
    freq: f64,
    vpp: f64,
    cycles: usize,
}

/// Measures the second half of the run, after start-up. The amplitude is the
/// 5th to 95th percentile spread so ringing spikes at the edges do not count,
/// and cycles are counted with a Schmitt trigger at 30% and 70% of that range.
fn oscillation(t: &[f64], v: &[f64]) -> Option<OscMetrics> {
    let t_end = *t.last()?;
    let from = t.iter().position(|x| *x >= 0.5 * t_end)?;
    let (t, v) = (&t[from..], &v[from..]);
    let mut sorted = v.to_vec();
    sorted.sort_by(f64::total_cmp);
    let pick = |q: f64| sorted[((sorted.len() - 1) as f64 * q) as usize];
    let (lo, hi) = (pick(0.05), pick(0.95));
    if hi - lo < 1e-6 {
        return None;
    }
    let (low, high) = (lo + 0.3 * (hi - lo), lo + 0.7 * (hi - lo));
    let mut armed = v[0] < high;
    let mut crossings = Vec::new();
    for k in 1..v.len() {
        if armed && v[k] >= high && v[k - 1] < high {
            let f = (high - v[k - 1]) / (v[k] - v[k - 1]);
            crossings.push(t[k - 1] + f * (t[k] - t[k - 1]));
            armed = false;
        } else if !armed && v[k] <= low {
            armed = true;
        }
    }
    if crossings.len() < 3 {
        return None;
    }
    let cycles = crossings.len() - 1;
    let period = (crossings[cycles] - crossings[0]) / cycles as f64;
    Some(OscMetrics {
        freq: 1.0 / period,
        vpp: hi - lo,
        cycles,
    })
}

pub fn compare_oscillators(reference: &Table, ours: &Table, specs: &[OscSpec]) -> Comparison {
    let mut out = Comparison::default();
    for spec in specs {
        let (Some(r), Some(o)) = (reference.get(&spec.vector), ours.get(&spec.vector)) else {
            out.missing.push(spec.vector.clone());
            continue;
        };
        let (Some(mr), Some(mo)) = (
            oscillation(&reference.axis, &r.re),
            oscillation(&ours.axis, &o.re),
        ) else {
            return Comparison::failure(format!("{}: no steady oscillation found", spec.vector));
        };
        let df = (mo.freq - mr.freq).abs() / mr.freq;
        let da = (mo.vpp - mr.vpp).abs() / mr.vpp;
        out.vectors.push(VectorResult {
            name: spec.vector.clone(),
            points: mr.cycles.min(mo.cycles),
            worst_ratio: (df / spec.freq_tol).max(da / spec.amp_tol),
            worst_at: 0.0,
            note: format!(
                "frequency {:.4e} Hz vs {:.4e} Hz ({:.2}%), amplitude {:.4} V vs {:.4} V ({:.2}%)",
                mr.freq,
                mo.freq,
                100.0 * df,
                mr.vpp,
                mo.vpp,
                100.0 * da
            ),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(kind: Kind, axis: Vec<f64>, name: &str, re: Vec<f64>, im: Vec<f64>) -> Table {
        Table {
            kind,
            axis_name: "x".into(),
            axis,
            series: vec![Series {
                name: name.into(),
                re,
                im,
            }],
        }
    }

    #[test]
    fn dc_tolerance_is_relative_with_an_absolute_floor() {
        let a = table(Kind::Op, vec![0.0], "v(a)", vec![5.0], vec![]);
        let ok = table(Kind::Op, vec![0.0], "v(a)", vec![5.004], vec![]);
        let bad = table(Kind::Op, vec![0.0], "v(a)", vec![5.01], vec![]);
        assert!(compare(&a, &ok).pass());
        assert!(!compare(&a, &bad).pass());
        let tiny = table(Kind::Op, vec![0.0], "v(a)", vec![0.0], vec![]);
        let tiny2 = table(Kind::Op, vec![0.0], "v(a)", vec![0.5e-6], vec![]);
        assert!(compare(&tiny, &tiny2).pass());
    }

    #[test]
    fn missing_vector_fails() {
        let a = table(Kind::Op, vec![0.0], "v(a)", vec![1.0], vec![]);
        let b = table(Kind::Op, vec![0.0], "v(b)", vec![1.0], vec![]);
        let c = compare(&a, &b);
        assert!(!c.pass());
        assert_eq!(c.missing, vec!["v(a)".to_string()]);
    }

    #[test]
    fn transient_uses_a_merged_grid_with_interpolation() {
        let t1: Vec<f64> = (0..=100).map(|k| k as f64 * 1e-3).collect();
        let v1: Vec<f64> = t1.iter().map(|t| 2.0 * t).collect();
        let t2: Vec<f64> = (0..=37).map(|k| k as f64 * 100e-3 / 37.0).collect();
        let v2: Vec<f64> = t2.iter().map(|t| 2.0 * t).collect();
        let a = table(Kind::Tran, t1, "v(a)", v1, vec![]);
        let b = table(Kind::Tran, t2, "v(a)", v2, vec![]);
        let c = compare(&a, &b);
        assert!(c.pass(), "{:?}", c.worst());
        let shifted = table(
            Kind::Tran,
            b.axis.clone(),
            "v(a)",
            b.series[0].re.iter().map(|v| v + 0.01).collect(),
            vec![],
        );
        assert!(!compare(&a, &shifted).pass(), "range is 0.2 so 1% is 2 mV");
    }

    #[test]
    fn ac_checks_db_and_wrapped_phase() {
        let a = table(Kind::Ac, vec![1.0], "v(o)", vec![-1.0], vec![-1e-4]);
        let b = table(Kind::Ac, vec![1.0], "v(o)", vec![-1.0], vec![1e-4]);
        assert!(
            compare(&a, &b).pass(),
            "179.99 vs -179.99 degrees are close"
        );
        let c = table(Kind::Ac, vec![1.0], "v(o)", vec![0.98], vec![0.0]);
        let d = table(Kind::Ac, vec![1.0], "v(o)", vec![1.0], vec![0.0]);
        assert!(!compare(&c, &d).pass(), "0.175 dB off");
    }

    fn sine(f: f64, amp: f64, phase: f64, n: usize, tend: f64) -> Table {
        let axis: Vec<f64> = (0..n).map(|k| tend * k as f64 / (n - 1) as f64).collect();
        let re = axis
            .iter()
            .map(|t| amp * (2.0 * std::f64::consts::PI * f * t + phase).sin())
            .collect();
        Table {
            kind: Kind::Tran,
            axis_name: "time".into(),
            axis,
            series: vec![Series {
                name: "v(o)".into(),
                re,
                im: vec![],
            }],
        }
    }

    #[test]
    fn oscillators_compare_frequency_and_amplitude_not_phase() {
        let spec = OscSpec {
            vector: "v(o)".into(),
            freq_tol: OSC_FREQ_TOL,
            amp_tol: OSC_AMP_TOL,
        };
        let a = sine(1e6, 1.0, 0.0, 4001, 2e-5);
        let shifted = sine(1.004e6, 1.01, 2.0, 3001, 2e-5);
        let c = compare_oscillators(&a, &shifted, std::slice::from_ref(&spec));
        assert!(c.pass(), "{:?}", c.vectors);
        let off = sine(1.05e6, 1.0, 0.0, 4001, 2e-5);
        assert!(!compare_oscillators(&a, &off, std::slice::from_ref(&spec)).pass());
        let dead = Table {
            series: vec![Series {
                name: "v(o)".into(),
                re: vec![0.0; 4001],
                im: vec![],
            }],
            ..a.clone()
        };
        assert!(!compare_oscillators(&a, &dead, &[spec]).pass());
    }
}
