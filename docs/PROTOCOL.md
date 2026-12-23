# Worker protocol

The browser runs the simulator in a Web Worker so the page never blocks on a
solve. The main thread owns the schematic and the drawing; the worker owns one
`Sim` (see `crates/it-wasm`) and a clock. All messages are plain objects
posted with `postMessage`; numeric arrays travel as `Float64Array` and are
transferred, not copied.

## Main thread to worker

| `type` | Fields | Meaning |
|---|---|---|
| `load` | `netlist: string`, `hmax?: number` | Replace the simulation. Parses the netlist, solves the operating point and starts a transient at t = 0. An edit to the schematic is a new `load`. |
| `stop` | | Drop the simulation, for a drawing that cannot run yet. |
| `speed` | `scale: number` | Simulated seconds per wall-clock second. 1 is real time. |
| `pause` | | Stop advancing; the last snapshot stays valid. |
| `resume` | | Continue from the current time. |
| `probes` | `nodes: string[]` | Net names the scope samples (at most four). Sent after each `ready`. |
| `analyze` | `id: number` | Run every analysis card in the loaded netlist (`.op`, `.dc`, `.tran`, `.ac`) once. |

## Worker to main thread

| `type` | Fields | Meaning |
|---|---|---|
| `ready` | `nodes: string[]`, `branches: string[]`, `elements: string[]`, `pinOffsets: Uint32Array` | A `load` succeeded. Names fix the order of every array that follows; `pinOffsets[e]` is where element `e` starts in `snapshot.p` and the last entry is the total. |
| `snapshot` | `t`, `v: Float64Array`, `p: Float64Array`, `behind: boolean`, `samples: {t: Float64Array, v: Float64Array[]}` | At simulated time `t`: node voltages (in `nodes` order) and the current flowing into every terminal of every element (in `pinOffsets` layout). Sent at most 60 times per second. `samples` holds the probe voltages taken at up to 48 instants inside the frame, so the scope is not limited to the frame rate. `behind` is true when the worker could not keep up with the requested speed this frame. |
| `analysis` | `id: number`, `tables: string[]` | One JSON table per analysis card; each table is `{kind, axis_name, axis, series: [{name, re, im?}]}`. |
| `error` | `message: string`, `fatal: boolean` | A parse or solver error. A fatal error stops the simulation until the next `load`. |

## The frame loop

The worker runs a timer at about 60 Hz. For each frame it computes the
simulated time to cover, `dt = wall_dt * scale`, and calls
`sim.advance(dt, max_steps)`. The step cap bounds the work per frame: when it is
reached before `dt` is covered, the worker posts the snapshot with
`behind: true` and carries on from where it stopped instead of letting the frame
run long. After each frame it fills two preallocated buffers with
`copy_node_voltages` and `copy_pin_currents` and posts them.

The page turns the terminal currents into wire currents: the wires are split
into elementary edges, each connected piece gets a spanning tree, and the
current on an edge is the sum of the terminal currents behind it (Kirchhoff's
current law, see `web/src/live/flow.ts`). That is what the moving dots show.

Edits cost one `load`: the circuit is re-parsed, its operating point is solved
again and time restarts at zero. That keeps the protocol small; for the circuit
sizes an editor draws, a load takes well under a frame.

## Rust API behind it

`Sim::new(netlist, hmax)`, `op()`, `step(dt)`, `advance(dt, max_steps)`,
`time()`, `node_names()`, `branch_names()`, `element_names()`,
`node_voltages()`, `branch_currents()`, `element_currents()`,
`copy_node_voltages(buf)`, `copy_pin_currents(buf)`, `pin_offsets()`, `run_cards()`,
`run_tran(...)`, `run_ac(...)`, `run_dc(...)`. After setup and a short warm-up
the stepping path does not allocate (checked by `crates/it-core/tests/no_alloc.rs`).
