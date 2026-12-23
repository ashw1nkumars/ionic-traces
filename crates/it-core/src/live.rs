//! Open-ended transient stepping for interactive use.

use crate::circuit::Analysis;
use crate::mna::{SimError, System, TranRun};
use crate::netlist::parse;

/// A running simulation that is advanced in slices of simulated time.
pub struct Live {
    sys: System,
    run: TranRun,
    node_names: Vec<String>,
    branch_names: Vec<String>,
    element_names: Vec<String>,
    pin_offsets: Vec<u32>,
    currents: Vec<f64>,
    n_nodes: usize,
    branch_base: usize,
    hmax: f64,
}

impl Live {
    /// Parses `netlist` and starts a transient at t = 0. A non-positive
    /// `hmax` picks one from the `.tran` card or the fastest source.
    pub fn new(netlist: &str, hmax: f64) -> Result<Live, String> {
        let circuit = parse(netlist).map_err(|e| e.to_string())?;
        let card = circuit.analyses.iter().find_map(|a| match a {
            Analysis::Tran {
                tstep, tmax, uic, ..
            } => Some((*tstep, *tmax, *uic)),
            _ => None,
        });
        let hmax = if hmax > 0.0 {
            hmax
        } else {
            match card {
                Some((tstep, tmax, _)) => tmax.unwrap_or(tstep),
                None => auto_hmax(&circuit),
            }
        };
        let uic = card.is_some_and(|c| c.2);
        let mut sys = System::new(&circuit).map_err(|e| e.to_string())?;
        let run = sys.tran_start_live(hmax, uic).map_err(|e| e.to_string())?;
        let node_names = circuit.nodes.iter().skip(1).cloned().collect();
        let branch_names = sys.layout.branch_names.clone();
        let element_names = circuit.elements.iter().map(|e| e.name.clone()).collect();
        let mut pin_offsets = vec![0u32];
        for e in &circuit.elements {
            let last = pin_offsets.last().copied().unwrap_or(0);
            pin_offsets.push(last + System::pin_count(&e.kind) as u32);
        }
        let (n_nodes, branch_base) = (sys.layout.n_nodes, sys.layout.branch_base());
        Ok(Live {
            sys,
            run,
            node_names,
            branch_names,
            element_names,
            pin_offsets,
            currents: Vec::new(),
            n_nodes,
            branch_base,
            hmax,
        })
    }

    pub fn time(&self) -> f64 {
        self.run.t
    }

    pub fn hmax(&self) -> f64 {
        self.hmax
    }

    pub fn lu_stats(&self) -> crate::lu::LuStats {
        self.sys.lu_stats()
    }

    /// Internal steps taken and steps rejected so far.
    pub fn counters(&self) -> (usize, usize) {
        (self.run.steps, self.run.rejected)
    }

    pub fn node_names(&self) -> &[String] {
        &self.node_names
    }

    pub fn branch_names(&self) -> &[String] {
        &self.branch_names
    }

    pub fn element_names(&self) -> &[String] {
        &self.element_names
    }

    /// Node voltages in `node_names` order.
    pub fn node_voltages(&self) -> &[f64] {
        &self.run.x[..self.n_nodes]
    }

    /// Branch currents in `branch_names` order.
    pub fn branch_currents(&self) -> &[f64] {
        &self.run.x[self.branch_base..]
    }

    /// Start of each element's terminals in `pin_currents`, with the total
    /// as the last entry.
    pub fn pin_offsets(&self) -> &[u32] {
        &self.pin_offsets
    }

    /// Current into every terminal of every element, in `pin_offsets` layout.
    pub fn pin_currents(&mut self) -> &[f64] {
        self.sys
            .pin_currents(&self.run.x, self.run.t, &mut self.currents);
        &self.currents
    }

    /// Current through each element in `element_names` order: the current
    /// into its first terminal.
    pub fn element_currents(&mut self) -> Vec<f64> {
        let offsets = self.pin_offsets.clone();
        let pins = self.pin_currents();
        offsets[..offsets.len() - 1]
            .iter()
            .map(|&o| pins[o as usize])
            .collect()
    }

    /// Advances simulated time by up to `dt` seconds using at most
    /// `max_steps` internal steps. Returns the simulated time advanced, which
    /// is less than `dt` when the step cap is hit first. Does not allocate.
    pub fn advance(&mut self, dt: f64, max_steps: usize) -> Result<f64, SimError> {
        let start = self.run.t;
        let target = start + dt;
        let eps = 1e-6 * self.hmax;
        let mut steps = 0;
        while self.run.t < target - eps && steps < max_steps {
            self.sys.tran_step(&mut self.run, target)?;
            steps += 1;
        }
        Ok(self.run.t - start)
    }
}

/// Step bound when nothing else is known: a fraction of the fastest source
/// period, or a millisecond for a circuit with only DC sources.
fn auto_hmax(c: &crate::circuit::Circuit) -> f64 {
    use crate::circuit::{ElementKind, Waveform};
    let mut shortest = f64::INFINITY;
    for e in &c.elements {
        let src = match &e.kind {
            ElementKind::VoltageSource { src, .. } | ElementKind::CurrentSource { src, .. } => src,
            _ => continue,
        };
        match &src.wave {
            Some(Waveform::Sin { freq: Some(f), .. }) if *f > 0.0 => {
                shortest = shortest.min(1.0 / f)
            }
            Some(Waveform::Pulse { per: Some(p), .. }) if *p > 0.0 => shortest = shortest.min(*p),
            _ => {}
        }
    }
    if shortest.is_finite() {
        shortest / 50.0
    } else {
        1e-3
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RC: &str = "rc\nV1 in 0 PULSE(0 5 0 1n 1n 1 2)\nR1 in out 1k\nC1 out 0 1u\n";

    #[test]
    fn rc_charges_while_stepping() {
        let mut s = Live::new(RC, 0.0).unwrap();
        assert_eq!(s.node_names(), ["in", "out"]);
        let adv = s.advance(1e-3, usize::MAX).unwrap();
        assert!((adv - 1e-3).abs() < 1e-15);
        let v = s.node_voltages()[1];
        assert!((v - 5.0 * (1.0 - (-1.0f64).exp())).abs() < 0.05, "{v}");
        s.advance(4e-3, usize::MAX).unwrap();
        assert!((s.node_voltages()[1] - 5.0 * (1.0 - (-5.0f64).exp())).abs() < 0.05);
        assert!((s.time() - 5e-3).abs() < 1e-12);
    }

    #[test]
    fn step_cap_limits_the_work_per_call() {
        let mut s = Live::new(RC, 1e-6).unwrap();
        let adv = s.advance(1.0, 10).unwrap();
        assert!(adv < 1.0);
        assert_eq!(s.counters().0, 10);
        assert!((s.time() - adv).abs() < 1e-18);
    }

    #[test]
    fn element_currents_follow_the_circuit() {
        let mut s = Live::new(RC, 0.0).unwrap();
        s.advance(1e-3, usize::MAX).unwrap();
        let names: Vec<String> = s.element_names().to_vec();
        let cur = s.element_currents();
        let at = |n: &str| cur[names.iter().position(|x| x == n).unwrap()];
        let expected = (5.0 - s.node_voltages()[1]) / 1e3;
        assert!((at("r1") - expected).abs() < 1e-9);
        assert!(
            (at("c1") - expected).abs() < 1e-5,
            "{} vs {expected}",
            at("c1")
        );
        assert!((at("v1") + expected).abs() < 1e-9);
    }

    #[test]
    fn pin_currents_conserve_charge_at_every_node() {
        let text = "ce\nVcc vcc 0 12\nR1 vcc b 47k\nR2 b 0 10k\nRc vcc c 2.2k\nRe e 0 1k\nQ1 c b e qn\n.model qn NPN(IS=2e-15 BF=150)\n";
        let mut s = Live::new(text, 1e-3).unwrap();
        s.advance(1e-3, usize::MAX).unwrap();
        let offsets = s.pin_offsets().to_vec();
        assert_eq!(offsets, vec![0, 2, 4, 6, 8, 10, 13]);
        let pins = s.pin_currents().to_vec();
        // Every element's terminal currents sum to zero.
        for w in offsets.windows(2) {
            let sum: f64 = pins[w[0] as usize..w[1] as usize].iter().sum();
            assert!(sum.abs() < 1e-9, "{sum}");
        }
        // The transistor's collector current is positive into the collector.
        assert!(pins[10] > 1e-4);
    }

    #[test]
    fn dot_tran_card_supplies_uic_and_step_bound() {
        let text = "osc\nL1 a 0 1m\nC1 a 0 1u IC=1\n.tran 1u 1m 0 2u uic\n";
        let mut s = Live::new(text, 0.0).unwrap();
        assert_eq!(s.hmax(), 2e-6);
        s.advance(50e-6, usize::MAX).unwrap();
        let v = s.node_voltages()[0];
        let want = (2.0 * std::f64::consts::PI * 50e-6
            / (2.0 * std::f64::consts::PI * (1e-3f64 * 1e-6).sqrt()))
        .cos();
        assert!((v - want).abs() < 0.02, "{v} vs {want}");
    }

    #[test]
    fn bad_netlists_report_errors() {
        assert!(Live::new("t\nR1 a 0 abc\n", 0.0).is_err());
        assert!(Live::new("t\nV1 a 0 1\nC1 a b 1u\n", 0.0).is_err());
    }
}
