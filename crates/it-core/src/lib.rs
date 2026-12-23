// Index loops read better than iterator chains in the numeric kernels.
#![allow(clippy::needless_range_loop)]

pub mod circuit;
pub mod lu;
pub mod netlist;
pub mod scalar;
pub mod sparse;
pub mod value;
