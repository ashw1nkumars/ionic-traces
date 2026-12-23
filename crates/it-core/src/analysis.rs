//! Analysis dispatch: runs one `.op`, `.dc`, `.tran` or `.ac` request.

use crate::circuit::{Analysis, Circuit};
use crate::mna::{SimError, System};
use crate::result::Table;

/// Runs one analysis. A transient is returned on the requested print grid.
pub fn run(circuit: &Circuit, analysis: &Analysis) -> Result<Table, SimError> {
    run_with(circuit, analysis, false)
}

/// Like `run`, but a transient keeps every accepted internal step, which is
/// the accurate waveform (the print grid is a resampling of it).
pub fn run_internal(circuit: &Circuit, analysis: &Analysis) -> Result<Table, SimError> {
    run_with(circuit, analysis, true)
}

fn run_with(circuit: &Circuit, analysis: &Analysis, raw: bool) -> Result<Table, SimError> {
    let mut sys = System::new(circuit)?;
    match analysis {
        Analysis::Op => {
            let x = sys.op()?;
            Ok(sys.table_from(&x))
        }
        Analysis::Tran {
            tstep,
            tstop,
            tstart,
            tmax,
            uic,
        } if raw => sys.tran_raw(*tstep, *tstop, *tmax, *uic),
        Analysis::Tran {
            tstep,
            tstop,
            tstart,
            tmax,
            uic,
        } => sys.tran(*tstep, *tstop, *tstart, *tmax, *uic),
        Analysis::Ac {
            sweep,
            points,
            fstart,
            fstop,
        } => sys.ac(*sweep, *points, *fstart, *fstop),
        Analysis::Dc {
            source,
            start,
            stop,
            step,
        } => sys.dc_sweep(source, *start, *stop, *step),
    }
}

/// Runs every analysis in the circuit, in netlist order.
pub fn run_all(circuit: &Circuit) -> Vec<Result<Table, SimError>> {
    circuit.analyses.iter().map(|a| run(circuit, a)).collect()
}

/// AC response at explicit frequencies (used to compare on a reference grid).
pub fn run_ac_at(circuit: &Circuit, freqs: &[f64]) -> Result<Table, SimError> {
    System::new(circuit)?.ac_at(freqs)
}
