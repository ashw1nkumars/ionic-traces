//! The browser-facing API in plain Rust, so it is testable without a wasm runtime.

use it_core::analysis;
use it_core::circuit::{AcSweep, Analysis, Circuit};
use it_core::live::Live;
use it_core::mna::System;
use it_core::netlist::parse;
use it_core::result::Table;
use serde::Serialize;

#[derive(Serialize)]
struct SeriesJson<'a> {
    name: &'a str,
    re: &'a [f64],
    #[serde(skip_serializing_if = "<[f64]>::is_empty")]
    im: &'a [f64],
}

#[derive(Serialize)]
struct TableJson<'a> {
    kind: &'static str,
    axis_name: &'a str,
    axis: &'a [f64],
    series: Vec<SeriesJson<'a>>,
}

pub fn table_json(t: &Table) -> String {
    use it_core::result::Kind;
    let kind = match t.kind {
        Kind::Op => "op",
        Kind::Dc => "dc",
        Kind::Tran => "tran",
        Kind::Ac => "ac",
    };
    let json = TableJson {
        kind,
        axis_name: &t.axis_name,
        axis: &t.axis,
        series: t
            .series
            .iter()
            .map(|s| SeriesJson {
                name: &s.name,
                re: &s.re,
                im: &s.im,
            })
            .collect(),
    };
    serde_json::to_string(&json).expect("tables serialize")
}

/// A live simulation plus the parsed circuit, for one-shot analyses.
pub struct SimCore {
    pub live: Live,
    circuit: Circuit,
}

impl SimCore {
    pub fn new(netlist: &str, hmax: f64) -> Result<SimCore, String> {
        let circuit = parse(netlist).map_err(|e| e.to_string())?;
        Ok(SimCore {
            live: Live::new(netlist, hmax)?,
            circuit,
        })
    }

    /// DC operating point as node voltages followed by branch currents.
    pub fn op(&self) -> Result<Vec<f64>, String> {
        let mut sys = System::new(&self.circuit).map_err(|e| e.to_string())?;
        let x = sys.op().map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        sys.outputs(&x, &mut out);
        Ok(out)
    }

    pub fn run_analysis(&self, a: &Analysis) -> Result<String, String> {
        analysis::run(&self.circuit, a)
            .map(|t| table_json(&t))
            .map_err(|e| e.to_string())
    }

    /// Runs every analysis card of the netlist; one JSON table each.
    pub fn run_cards(&self) -> Result<Vec<String>, String> {
        self.circuit
            .analyses
            .iter()
            .map(|a| self.run_analysis(a))
            .collect()
    }
}

pub fn parse_sweep(name: &str) -> Result<AcSweep, String> {
    match name {
        "dec" => Ok(AcSweep::Dec),
        "oct" => Ok(AcSweep::Oct),
        "lin" => Ok(AcSweep::Lin),
        other => Err(format!(
            "unknown AC sweep `{other}`, expected dec, oct or lin"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RC: &str = "rc\nV1 in 0 PULSE(0 5 0 1n 1n 1 2) AC 1\nR1 in out 1k\nC1 out 0 1u\n.tran 50u 5m\n.ac dec 5 10 100k\n";

    #[test]
    fn json_tables_round_trip() {
        let core = SimCore::new(RC, 0.0).unwrap();
        let cards = core.run_cards().unwrap();
        assert_eq!(cards.len(), 2);
        let v: serde_json::Value = serde_json::from_str(&cards[0]).unwrap();
        assert_eq!(v["kind"], "tran");
        assert_eq!(v["axis"].as_array().unwrap().len(), 101);
        assert!(v["series"][0].get("im").is_none(), "real series omit im");
        let ac: serde_json::Value = serde_json::from_str(&cards[1]).unwrap();
        assert_eq!(ac["kind"], "ac");
        assert!(ac["series"][0]["im"].as_array().is_some());
    }

    #[test]
    fn op_and_live_agree_at_dc() {
        let core = SimCore::new("d\nV1 a 0 6\nR1 a b 1k\nR2 b 0 2k\n", 1e-3).unwrap();
        let op = core.op().unwrap();
        assert!((op[1] - 4.0).abs() < 1e-9);
        assert!((core.live.node_voltages()[1] - 4.0).abs() < 1e-9);
    }

    #[test]
    fn errors_are_strings() {
        assert!(SimCore::new("t\nR1 a 0 oops\n", 0.0)
            .err()
            .unwrap()
            .contains("line 2"));
        assert!(parse_sweep("sideways").is_err());
    }
}
