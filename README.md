# ionic-traces

A circuit simulator written from scratch and checked against ngspice, with a browser editor where the circuit runs the moment it has a source and a ground: wires take the color of their voltage, dots flow with the current, and a scope plots the waveforms while you edit.

<p align="center"><img src="docs/identity/reel.svg" alt="ionic-traces identity reel" width="100%"></p>

Identity reel, also as MP4 at [1920x1080](docs/identity/reel.mp4) and [2560x1440](docs/identity/reel-2560.mp4).

![The live editor: a common-emitter amplifier running, with the readout card of the transistor](docs/img/desktop-editor.png)

![A Sallen-Key low-pass: AC analysis on a log frequency axis, gain and phase](docs/img/desktop-analysis.png)

## The problem

SPICE-class simulators are usually black boxes: you hand over a netlist and get numbers back. This project builds the whole chain in the open, in Rust, with no linear algebra or simulation library: a netlist parser, modified nodal analysis, a sparse LU solver, Newton-Raphson for the nonlinear devices, and DC, transient and AC analyses. Correctness is not claimed but measured: a suite of 56 circuits runs through both ionic-traces and ngspice on every push, and the pass count is published in [`verification/REPORT.md`](verification/REPORT.md).

## How it works

### Modified nodal analysis

Every unknown is a node voltage (ground is dropped) or the current through a voltage source, inductor, VCVS or CCVS. Each element adds a few entries ("stamps") to a matrix `A` and a right-hand side `b`, and the circuit is the linear system `A x = b`. For

```
V1 in 0 DC 5
R1 in out 1k
R2 out 0 2k
```

the unknowns are `[v_in, v_out, i_V1]` and the system is

```
[  1/R1     -1/R1       1 ] [ v_in  ]   [ 0 ]
[ -1/R1   1/R1 + 1/R2   0 ] [ v_out ] = [ 0 ]
[    1        0         0 ] [ i_V1  ]   [ 5 ]
```

The first two rows are Kirchhoff's current law at `in` and `out`, the last row is the source's equation `v_in = 5`. `ionic run` gives `v(out) = 3.333333333` and `i(v1) = -1.666666667e-3` (SPICE sign: the current into the positive terminal, so a source that delivers power reads negative).

### The sparse LU

`crates/it-core/src/lu.rs`, written from scratch and generic over real and complex scalars (the complex one serves AC).

- **First factorization**: right-looking elimination with Markowitz pivot ordering (pick the entry with the smallest `(row count - 1) * (column count - 1)`) among entries that pass a threshold test against their column maximum (0.1). Fill-in is created in place.
- **Replay**: the first factorization records its elimination as a program (which rows each pivot touches and the exact storage positions). Every later factorization of a matrix with the same pattern only replays that program on the new values.
- **Re-pivot**: while replaying, a pivot below 1e-3 of the largest candidate in its column rejects the refactor and the matrix is factored again from scratch.
- The structure follows the sparsity pattern, not the values, so an entry that is zero now (a cut-off transistor's gm) and nonzero later is still in the program. A bug found exactly there is pinned by a regression test.
- A dense Gaussian elimination lives only in the tests, as the oracle: random sparse real and complex systems must match it, refactors must reuse the ordering, a bad pivot must trigger a re-pivot and a singular matrix must be reported.

### Newton-Raphson

Nonlinear devices (diode, Ebers-Moll BJT with Early effect, level 1 MOSFET) stamp their linearization `i(v) = i0 + g (v - v0)` each iteration, with SPICE's convergence tests (`reltol` 1e-3, `vntol` 1 uV, `abstol` 1 pA, at least two iterations, plus a per-device check that the predicted current matches the evaluated one). Junction voltages are limited with the SPICE3 functions (`pnjlim`, `fetlim`, `limvds`) and every junction carries `gmin`. If the operating point does not converge from the initial junction guess, gmin stepping (a shunt on every node, relaxed by decades) and then source stepping (sources ramped up from zero) take over. Model equations and default parameter values follow ngspice, including 27 C and its physical constants.

### Transient

Capacitors, inductors and the device charges become companion models, `i = a0 (q - q_prev) - b i_prev`: backward Euler (`b = 0`) on the first step and after each breakpoint, trapezoidal otherwise. The step size comes from a local truncation error estimate built from divided differences of the stored charges. PULSE, PWL and SIN corners are breakpoints the step lands on exactly, `tmax` is respected, `.ic` holds nodes during the initial operating point and `uic` skips it. A step that would stop a sliver short of a breakpoint is stretched to reach it, because a 1e-17 s step is ill-conditioned.

### AC

The same device code that does the transient provides the small-signal matrix: loading with integration coefficient 0 gives the conductance matrix `G`, with 1 gives `G + C`, so `A(jw) = G + jw C` needs no separate AC stamps. One complex solve per frequency, reusing the complex LU's pivot order.

### Verification against ngspice

`crates/it-verify` runs each netlist in ngspice batch mode (analysis cards rewritten, ASCII rawfile written), parses the rawfile, and compares every node voltage and branch current ngspice saved:

- DC and operating point: 0.1% or 1 uV (1 nA for currents).
- Transient: 1 mV or 1% of the signal's range, on the merged time grid of both simulators with linear interpolation, using ionic's internal steps rather than a resampled grid.
- AC: 0.1 dB and 1 degree, at ngspice's own frequency points.
- Oscillators (the five-stage CMOS ring and the BJT astable multivibrator): frequency within 2% and amplitude within 5%, not point by point, because a tiny frequency difference between two correct simulators accumulates into a large phase error. The circuit declares this with a comment line, `* verify: osc v(out)`, which ngspice ignores.

### The live view

The page runs the wasm build of the simulator in a Web Worker (see [`docs/PROTOCOL.md`](docs/PROTOCOL.md)). Each frame the worker advances simulated time by `wall time x speed`, bounded by a step cap and a time budget, and posts the node voltages and the current into every terminal of every element. The page cuts the wires into elementary edges, builds a spanning tree per connected piece and sums terminal currents toward the root, which is Kirchhoff's current law applied wire by wire; that gives the current on every wire, drawn as dots moving with log-scaled speed in the direction of the flow. Net extraction (which wires and pins form one node) is a union-find in `web/src/model/extract.ts`: a wire end that lands on another wire connects, two wires that only cross do not.

## Run it

Needs Rust (edition 2021 toolchain with the `wasm32-unknown-unknown` target), ngspice for verification, and Node 20 for the web app.

```sh
# command line
cargo run --release -p it-cli -- run examples/rc_charge.cir
cargo run --release -p it-cli -- verify verification/circuits     # writes verification/REPORT.md
cargo run --release -p it-cli -- bench examples/*.cir --seconds 2

# tests
cargo test --workspace

# browser editor (dev server on http://localhost:5182)
cargo install wasm-bindgen-cli --version 0.2.130 --locked        # once
cd web && npm ci && npm run dev
npm test && npm run lint && npm run typecheck && npm run build
```

In the editor: `1` to `0` and `G`, `P`, `N` place parts (resistor, capacitor, inductor, voltage source, current source, diode, NPN, PNP, NMOS, PMOS, ground, probe, net label), `W` draws wires, `Space` rotates, `F` flips, `Esc` backs out, `Ctrl+Z` undoes, `R` runs the analysis cards from the circuit settings. The Examples menu has eight circuits with hand-placed layouts: RC charging, RLC ringing, half-wave rectifier, common-emitter amplifier, CMOS inverter, ring oscillator, astable multivibrator and a Sallen-Key low-pass. Netlists and schematics import and export from the top bar.

## Measured results

All numbers below come from runs on an Apple M4 and are reproducible with the commands above.

**Verification** ([`verification/REPORT.md`](verification/REPORT.md), ngspice 47): **56 of 56 analyses pass**, comparing 274 vectors.

| Analysis | Circuits passed | Worst error as a fraction of the tolerance |
|---|---|---|
| operating point | 22 of 22 | 0.005 |
| DC sweep | 6 of 6 | 0.88 |
| transient | 16 of 16 | 0.84 |
| AC | 12 of 12 | 0.22 |

The suite covers dividers, bridges, every controlled source, RC, RL and three RLC damping cases, rectifiers and clippers, a BJT common-emitter stage (OP, AC gain and transient), a current mirror, a differential pair, a CMOS inverter (DC sweep and transient), a five-stage CMOS ring oscillator, a BJT astable multivibrator, RC and Sallen-Key filters, an LC tank and a varactor. The eight shipped examples are checked against ngspice the same way in `cargo test`. The Ubuntu ngspice that CI installs passes the same suite.

**Speed** ([`docs/BENCHMARKS.md`](docs/BENCHMARKS.md)): simulated time per second of wall time while stepping live, release build, on this machine.

| circuit | native | WebAssembly (Node) |
|---|---|---|
| RC charging | 129.89 s | 68.29 s |
| common-emitter amplifier | 3.53 s | 1.88 s |
| half-wave rectifier | 749.79 ms | 402.78 ms |
| astable multivibrator | 197.10 ms | 97.13 ms |
| CMOS inverter | 24.56 us | 13.96 us |
| ring oscillator | 5.92 us | 3.35 us |

Across the timed native runs the sparse LU did 0 full factorizations and 0 re-pivots; every one of millions of factorizations was a numeric replay of the first pivot order. After a short warm-up the per-step path allocates nothing (a counting allocator test checks this for linear, diode and BJT-plus-MOSFET circuits).

**Tests**: 89 Rust tests and 53 web tests, all run in CI together with `cargo fmt`, `clippy -D warnings`, `tsc --strict`, `eslint` and the production build.

## Repository layout

| Path | What |
|---|---|
| `crates/it-core` | netlist parser, circuit IR, devices, MNA, sparse LU, Newton, DC/transient/AC, live stepping |
| `crates/it-verify` | ngspice runner, rawfile parser, waveform comparison, report generator |
| `crates/it-cli` | the `ionic` binary: `run`, `verify`, `bench` |
| `crates/it-wasm` | wasm-bindgen bindings and the Node smoke test |
| `web/` | Vite and TypeScript editor, worker, live view, scope and charts |
| `verification/` | the 56 netlists and the generated report |
| `examples/` | the eight shipped circuits (also verified against ngspice) |
| `docs/` | worker protocol, benchmarks, screenshots |

## Limitations

- **Device models are a subset.** Diode, Ebers-Moll BJT with Early effect and junction capacitances, level 1 MOSFET. No temperature dependence (everything is at 27 C), no breakdown, no BJT parasitic resistances or high-injection effects, no MOSFET body effect, and the MOSFET gate capacitances are the constant overlap capacitances `CGSO*W`, `CGDO*W`, `CGBO*L` (what ngspice uses when `TOX` is not given), not Meyer capacitances. A model card that uses an unsupported parameter is rejected by name rather than silently simulated differently.
- **Netlist subset.** One source in `.dc`, no subcircuit parameters, no `.nodeset`, no behavioral sources, no `.step` or `.meas`. Subcircuits flatten but are not imported into the editor.
- **Trapezoidal ringing.** Like ngspice, the integrator can ring after a regenerative edge when the step is large. The astable multivibrator only agrees with ngspice at `tmax = 0.2u`; with `2u` both simulators chatter and their frequencies disagree. Netlists that need this say so in their `.tran` card.
- **Agreement is a tolerance, not equality.** Both programs converge with `reltol` 1e-3, so currents can differ by about that much. The worst measured fractions above leave room, but a different ngspice build could shift them. The AC sweep grid follows what ngspice 47 does (I measured it; it is not documented), so AC is compared at ngspice's own frequency points.
- **Multistable circuits** can settle in a different state from ngspice's. The astable and the ring oscillator are therefore started from `.ic` with `uic`.
- **The editor is small.** One drawing at a time, orthogonal wires only, touch works but is basic, net import uses labels instead of routed wires. The live view re-parses and restarts on every edit. It was exercised in Chromium and Node, not in Safari or Firefox.
- **Speed.** The pivot search scans all active entries, which is fine at the circuit sizes an editor draws (tens of unknowns) and would not scale to thousands. Circuits with picosecond dynamics run far slower than real time, as the table shows.
