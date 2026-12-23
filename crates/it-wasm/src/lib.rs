//! WebAssembly bindings: a live simulation that the browser steps in slices
//! of simulated time, plus one-shot analyses that return JSON tables.

pub mod api;

use api::{parse_sweep, SimCore};
use it_core::circuit::Analysis;
use wasm_bindgen::prelude::*;

fn js<E: Into<String>>(e: E) -> JsError {
    JsError::new(&e.into())
}

#[wasm_bindgen]
pub struct Sim {
    core: SimCore,
}

#[wasm_bindgen]
impl Sim {
    /// Parses the netlist and starts a transient at t = 0. `hmax <= 0` picks
    /// a step bound from the `.tran` card or the fastest source.
    #[wasm_bindgen(constructor)]
    pub fn new(netlist: &str, hmax: f64) -> Result<Sim, JsError> {
        Ok(Sim {
            core: SimCore::new(netlist, hmax).map_err(js)?,
        })
    }

    /// DC operating point: node voltages followed by branch currents.
    pub fn op(&self) -> Result<Vec<f64>, JsError> {
        self.core.op().map_err(js)
    }

    /// Advances simulated time by `dt_target` seconds and returns the time
    /// advanced.
    pub fn step(&mut self, dt_target: f64) -> Result<f64, JsError> {
        self.core
            .live
            .advance(dt_target, usize::MAX)
            .map_err(|e| js(e.to_string()))
    }

    /// Like `step`, but takes at most `max_steps` internal steps, so a slow
    /// frame cannot block the worker. Returns the simulated time advanced.
    pub fn advance(&mut self, dt_target: f64, max_steps: u32) -> Result<f64, JsError> {
        self.core
            .live
            .advance(dt_target, max_steps as usize)
            .map_err(|e| js(e.to_string()))
    }

    pub fn time(&self) -> f64 {
        self.core.live.time()
    }

    pub fn hmax(&self) -> f64 {
        self.core.live.hmax()
    }

    pub fn node_names(&self) -> Vec<String> {
        self.core.live.node_names().to_vec()
    }

    pub fn branch_names(&self) -> Vec<String> {
        self.core.live.branch_names().to_vec()
    }

    pub fn element_names(&self) -> Vec<String> {
        self.core.live.element_names().to_vec()
    }

    pub fn node_voltages(&self) -> Vec<f64> {
        self.core.live.node_voltages().to_vec()
    }

    pub fn branch_currents(&self) -> Vec<f64> {
        self.core.live.branch_currents().to_vec()
    }

    pub fn element_currents(&mut self) -> Vec<f64> {
        self.core.live.element_currents()
    }

    /// Start of each element's terminals in `pin_currents`, plus the total.
    pub fn pin_offsets(&self) -> Vec<u32> {
        self.core.live.pin_offsets().to_vec()
    }

    /// Current into every terminal of every element.
    pub fn pin_currents(&mut self) -> Vec<f64> {
        self.core.live.pin_currents().to_vec()
    }

    /// Copies the node voltages into `buf` without allocating.
    pub fn copy_node_voltages(&self, buf: &mut [f64]) {
        let v = self.core.live.node_voltages();
        let n = v.len().min(buf.len());
        buf[..n].copy_from_slice(&v[..n]);
    }

    /// Copies the terminal currents into `buf` without allocating.
    pub fn copy_pin_currents(&mut self, buf: &mut [f64]) {
        let c = self.core.live.pin_currents();
        let n = c.len().min(buf.len());
        buf[..n].copy_from_slice(&c[..n]);
    }

    /// Runs every analysis card in the netlist; one JSON table per card.
    pub fn run_cards(&self) -> Result<Vec<String>, JsError> {
        self.core.run_cards().map_err(js)
    }

    /// Transient resampled onto the print grid, as a JSON table.
    pub fn run_tran(
        &self,
        tstep: f64,
        tstop: f64,
        tstart: f64,
        tmax: f64,
        uic: bool,
    ) -> Result<String, JsError> {
        self.core
            .run_analysis(&Analysis::Tran {
                tstep,
                tstop,
                tstart,
                tmax: (tmax > 0.0).then_some(tmax),
                uic,
            })
            .map_err(js)
    }

    /// AC sweep (`dec`, `oct` or `lin`), as a JSON table.
    pub fn run_ac(
        &self,
        sweep: &str,
        points: u32,
        fstart: f64,
        fstop: f64,
    ) -> Result<String, JsError> {
        self.core
            .run_analysis(&Analysis::Ac {
                sweep: parse_sweep(sweep).map_err(js)?,
                points: points as usize,
                fstart,
                fstop,
            })
            .map_err(js)
    }

    /// DC sweep of one source, as a JSON table.
    pub fn run_dc(
        &self,
        source: &str,
        start: f64,
        stop: f64,
        step: f64,
    ) -> Result<String, JsError> {
        self.core
            .run_analysis(&Analysis::Dc {
                source: source.to_ascii_lowercase(),
                start,
                stop,
                step,
            })
            .map_err(js)
    }
}
