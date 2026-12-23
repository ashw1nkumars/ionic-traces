//! Analysis dispatch: runs one `.op`, `.dc`, `.tran` or `.ac` request.

use crate::circuit::{Analysis, Circuit};
use crate::mna::{SimError, System};
use crate::result::Table;

pub fn run(circuit: &Circuit, analysis: &Analysis) -> Result<Table, SimError> {
    let mut sys = System::new(circuit)?;
    match analysis {
        Analysis::Op => {
            let x = sys.op()?;
            Ok(sys.table_from(&x))
        }
        Analysis::Dc {
            source,
            start,
            stop,
            step,
        } => sys.dc_sweep(source, *start, *stop, *step),
        other => Err(SimError::Invalid(format!(
            "analysis {other:?} is not supported yet"
        ))),
    }
}

/// Runs every analysis in the circuit, in netlist order.
pub fn run_all(circuit: &Circuit) -> Vec<Result<Table, SimError>> {
    circuit.analyses.iter().map(|a| run(circuit, a)).collect()
}
