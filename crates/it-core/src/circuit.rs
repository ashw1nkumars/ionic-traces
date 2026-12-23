//! The circuit intermediate representation produced by the netlist parser.

use std::collections::BTreeMap;

pub type NodeId = usize;
pub const GROUND: NodeId = 0;

#[derive(Debug, Clone, PartialEq)]
pub enum Waveform {
    /// `None` fields take the SPICE defaults at analysis time: rise and fall
    /// default to the print step, width and period to the stop time.
    Pulse {
        v1: f64,
        v2: f64,
        td: f64,
        tr: Option<f64>,
        tf: Option<f64>,
        pw: Option<f64>,
        per: Option<f64>,
    },
    /// `freq` defaults to 1 / tstop when absent.
    Sin {
        vo: f64,
        va: f64,
        freq: Option<f64>,
        td: f64,
        theta: f64,
        phase_deg: f64,
    },
    Pwl(Vec<(f64, f64)>),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Source {
    pub dc: Option<f64>,
    pub ac_mag: f64,
    pub ac_phase_deg: f64,
    pub wave: Option<Waveform>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelKind {
    Diode,
    Npn,
    Pnp,
    Nmos,
    Pmos,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    pub name: String,
    pub kind: ModelKind,
    pub params: BTreeMap<String, f64>,
}

impl Model {
    pub fn get(&self, key: &str, default: f64) -> f64 {
        self.params.get(key).copied().unwrap_or(default)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ElementKind {
    Resistor {
        a: NodeId,
        b: NodeId,
        r: f64,
    },
    Capacitor {
        a: NodeId,
        b: NodeId,
        c: f64,
        ic: Option<f64>,
    },
    Inductor {
        a: NodeId,
        b: NodeId,
        l: f64,
        ic: Option<f64>,
    },
    VoltageSource {
        p: NodeId,
        n: NodeId,
        src: Source,
    },
    CurrentSource {
        p: NodeId,
        n: NodeId,
        src: Source,
    },
    /// Voltage-controlled voltage source.
    Vcvs {
        p: NodeId,
        n: NodeId,
        cp: NodeId,
        cn: NodeId,
        gain: f64,
    },
    /// Voltage-controlled current source.
    Vccs {
        p: NodeId,
        n: NodeId,
        cp: NodeId,
        cn: NodeId,
        gm: f64,
    },
    /// Current-controlled current source; `ctrl` names a voltage source.
    Cccs {
        p: NodeId,
        n: NodeId,
        ctrl: String,
        gain: f64,
    },
    /// Current-controlled voltage source; `ctrl` names a voltage source.
    Ccvs {
        p: NodeId,
        n: NodeId,
        ctrl: String,
        rm: f64,
    },
    Diode {
        a: NodeId,
        k: NodeId,
        model: String,
        area: f64,
    },
    Bjt {
        c: NodeId,
        b: NodeId,
        e: NodeId,
        model: String,
        area: f64,
    },
    Mosfet {
        d: NodeId,
        g: NodeId,
        s: NodeId,
        b: NodeId,
        model: String,
        w: f64,
        l: f64,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Element {
    /// Lowercase, with the instance path for elements inside subcircuits (`x1.r1`).
    pub name: String,
    pub kind: ElementKind,
    pub line: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AcSweep {
    Dec,
    Oct,
    Lin,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Analysis {
    Op,
    Dc {
        source: String,
        start: f64,
        stop: f64,
        step: f64,
    },
    Tran {
        tstep: f64,
        tstop: f64,
        tstart: f64,
        tmax: Option<f64>,
        uic: bool,
    },
    Ac {
        sweep: AcSweep,
        points: usize,
        fstart: f64,
        fstop: f64,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    pub reltol: f64,
    pub abstol: f64,
    pub vntol: f64,
    pub gmin: f64,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            reltol: 1e-3,
            abstol: 1e-12,
            vntol: 1e-6,
            gmin: 1e-12,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Circuit {
    pub title: String,
    /// Node names, index 0 is ground (`0`). Names inside subcircuits are `x1.n`.
    pub nodes: Vec<String>,
    pub elements: Vec<Element>,
    pub models: BTreeMap<String, Model>,
    pub analyses: Vec<Analysis>,
    pub initial_conditions: Vec<(NodeId, f64)>,
    pub options: Options,
}

impl Circuit {
    pub fn node_id(&self, name: &str) -> Option<NodeId> {
        let name = name.to_ascii_lowercase();
        if is_ground(&name) {
            return Some(GROUND);
        }
        self.nodes.iter().position(|n| *n == name)
    }

    pub fn element(&self, name: &str) -> Option<&Element> {
        let name = name.to_ascii_lowercase();
        self.elements.iter().find(|e| e.name == name)
    }
}

pub fn is_ground(name: &str) -> bool {
    name == "0" || name == "gnd"
}
