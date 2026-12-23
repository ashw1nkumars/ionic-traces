//! Time-domain source waveforms with the SPICE default rules.

use crate::circuit::{Source, Waveform};
use std::f64::consts::PI;

/// Defaults for waveform parameters that depend on the transient request.
#[derive(Debug, Clone, Copy)]
pub struct TimeDefaults {
    pub tstep: f64,
    pub tstop: f64,
}

impl Waveform {
    pub fn value_at(&self, t: f64, d: TimeDefaults) -> f64 {
        match self {
            Waveform::Pulse {
                v1,
                v2,
                td,
                tr,
                tf,
                pw,
                per,
            } => {
                let pick = |o: &Option<f64>, default: f64| match o {
                    Some(x) if *x > 0.0 => *x,
                    _ => default,
                };
                let tr = pick(tr, d.tstep);
                let tf = pick(tf, d.tstep);
                let pw = pw.unwrap_or(d.tstop);
                let per = pick(per, d.tstop);
                let mut x = t - td;
                if x < 0.0 {
                    return *v1;
                }
                x -= (x / per).floor() * per;
                if x < tr {
                    v1 + (v2 - v1) * x / tr
                } else if x < tr + pw {
                    *v2
                } else if x < tr + pw + tf {
                    v2 - (v2 - v1) * (x - tr - pw) / tf
                } else {
                    *v1
                }
            }
            Waveform::Sin {
                vo,
                va,
                freq,
                td,
                theta,
                phase_deg,
            } => {
                let freq = freq.filter(|f| *f > 0.0).unwrap_or(1.0 / d.tstop);
                let ph = phase_deg / 360.0;
                if t <= *td {
                    vo + va * (2.0 * PI * ph).sin()
                } else {
                    let x = t - td;
                    vo + va * (2.0 * PI * (freq * x + ph)).sin() * (-x * theta).exp()
                }
            }
            Waveform::Pwl(pts) => {
                let (t0, v0) = pts[0];
                if t <= t0 {
                    return v0;
                }
                for w in pts.windows(2) {
                    let ((ta, va), (tb, vb)) = (w[0], w[1]);
                    if t <= tb {
                        return if tb > ta {
                            va + (vb - va) * (t - ta) / (tb - ta)
                        } else {
                            vb
                        };
                    }
                }
                pts[pts.len() - 1].1
            }
        }
    }

    /// The first corner of the waveform strictly after `t`, if any.
    pub fn next_breakpoint(&self, t: f64, d: TimeDefaults) -> Option<f64> {
        let eps = 1e-12 * t.abs().max(d.tstep);
        match self {
            Waveform::Pulse {
                td,
                tr,
                tf,
                pw,
                per,
                ..
            } => {
                let pick = |o: &Option<f64>, default: f64| match o {
                    Some(x) if *x > 0.0 => *x,
                    _ => default,
                };
                let tr = pick(tr, d.tstep);
                let tf = pick(tf, d.tstep);
                let pw = pw.unwrap_or(d.tstop);
                let per = pick(per, d.tstop);
                let k0 = (((t - td) / per).floor()).max(0.0);
                for k in [k0, k0 + 1.0] {
                    let start = td + k * per;
                    for c in [0.0, tr, tr + pw, tr + pw + tf] {
                        if start + c > t + eps {
                            return Some(start + c);
                        }
                    }
                }
                None
            }
            Waveform::Sin { td, .. } => (*td > t + eps).then_some(*td),
            Waveform::Pwl(pts) => pts.iter().map(|p| p.0).find(|x| *x > t + eps),
        }
    }
}

impl Source {
    /// Value used by DC analyses: the DC value if given, otherwise the
    /// waveform at time zero.
    pub fn dc_value(&self, d: TimeDefaults) -> f64 {
        match (self.dc, &self.wave) {
            (Some(v), _) => v,
            (None, Some(w)) => w.value_at(0.0, d),
            (None, None) => 0.0,
        }
    }

    pub fn value_at(&self, t: f64, d: TimeDefaults) -> f64 {
        match &self.wave {
            Some(w) => w.value_at(t, d),
            None => self.dc.unwrap_or(0.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const D: TimeDefaults = TimeDefaults {
        tstep: 1e-9,
        tstop: 1e-3,
    };

    #[test]
    fn pulse_shape_and_period() {
        let w = Waveform::Pulse {
            v1: 0.0,
            v2: 5.0,
            td: 1e-6,
            tr: Some(1e-6),
            tf: Some(1e-6),
            pw: Some(3e-6),
            per: Some(10e-6),
        };
        assert_eq!(w.value_at(0.0, D), 0.0);
        assert!((w.value_at(1.5e-6, D) - 2.5).abs() < 1e-9);
        assert_eq!(w.value_at(3e-6, D), 5.0);
        assert!((w.value_at(5.5e-6, D) - 2.5).abs() < 1e-9);
        assert_eq!(w.value_at(8e-6, D), 0.0);
        assert_eq!(w.value_at(13e-6, D), 5.0, "second period");
    }

    #[test]
    fn pwl_and_sin() {
        let w = Waveform::Pwl(vec![(0.0, 0.0), (1.0, 2.0), (3.0, 0.0)]);
        assert_eq!(w.value_at(-1.0, D), 0.0);
        assert_eq!(w.value_at(0.5, D), 1.0);
        assert_eq!(w.value_at(2.0, D), 1.0);
        assert_eq!(w.value_at(9.0, D), 0.0);
        let s = Waveform::Sin {
            vo: 1.0,
            va: 2.0,
            freq: Some(1.0),
            td: 0.0,
            theta: 0.0,
            phase_deg: 0.0,
        };
        assert!((s.value_at(0.25, D) - 3.0).abs() < 1e-12);
    }

    #[test]
    fn breakpoints_walk_through_periods() {
        let w = Waveform::Pulse {
            v1: 0.0,
            v2: 1.0,
            td: 1e-6,
            tr: Some(1e-7),
            tf: Some(1e-7),
            pw: Some(2e-6),
            per: Some(1e-5),
        };
        let mut t = 0.0;
        let mut seen = Vec::new();
        while let Some(b) = w.next_breakpoint(t, D) {
            if b > 1.2e-5 {
                break;
            }
            seen.push(b);
            t = b;
        }
        let want = [1e-6, 1.1e-6, 3.1e-6, 3.2e-6, 11e-6, 11.1e-6];
        assert_eq!(seen.len(), want.len(), "{seen:?}");
        for (a, b) in seen.iter().zip(want) {
            assert!((a - b).abs() < 1e-15, "{a} vs {b}");
        }
        let pwl = Waveform::Pwl(vec![(0.0, 0.0), (1e-3, 1.0), (2e-3, 0.0)]);
        assert_eq!(pwl.next_breakpoint(1e-3, D), Some(2e-3));
        assert_eq!(pwl.next_breakpoint(2e-3, D), None);
    }

    #[test]
    fn dc_value_falls_back_to_waveform_at_zero() {
        let src = Source {
            wave: Some(Waveform::Pulse {
                v1: 2.0,
                v2: 5.0,
                td: 0.0,
                tr: None,
                tf: None,
                pw: None,
                per: None,
            }),
            ..Source::default()
        };
        assert_eq!(src.dc_value(D), 2.0);
    }
}
