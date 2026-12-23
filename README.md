# ionic-traces

A circuit simulator written from scratch and checked against ngspice, with a browser editor where the circuit runs live.

Status: under construction. The netlist number parser and the workspace are in place; the engine follows.

## Layout

- `crates/it-core` - netlist parser, circuit IR, MNA assembly, sparse LU, analyses
- `crates/it-cli` - the `ionic` binary
