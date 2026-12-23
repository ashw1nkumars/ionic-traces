// Messages between the page and the simulation worker. See docs/PROTOCOL.md.

export type ToWorker =
  | { type: 'load'; netlist: string; hmax?: number }
  | { type: 'speed'; scale: number }
  | { type: 'stop' }
  | { type: 'pause' }
  | { type: 'resume' }
  | { type: 'probes'; nodes: string[] }
  | { type: 'analyze'; id: number };

export interface ReadyMessage {
  type: 'ready';
  nodes: string[];
  branches: string[];
  elements: string[];
  /** Start of each element's terminals in `snapshot.p`, plus the total. */
  pinOffsets: Uint32Array;
}

export interface SnapshotMessage {
  type: 'snapshot';
  /** Simulated time. */
  t: number;
  /** Node voltages in `ready.nodes` order. */
  v: Float64Array;
  /** Current into every terminal of every element. */
  p: Float64Array;
  /** True when the worker could not keep up with the requested speed. */
  behind: boolean;
  /** Probe voltages sampled during this frame, for the scope. */
  samples: { t: Float64Array; v: Float64Array[] };
}

export type FromWorker =
  | ReadyMessage
  | SnapshotMessage
  | { type: 'analysis'; id: number; tables: string[] }
  | { type: 'error'; message: string; fatal: boolean };

/** One analysis result, as the wasm module serializes it. */
export interface AnalysisTable {
  kind: 'op' | 'dc' | 'tran' | 'ac';
  axis_name: string;
  axis: number[];
  series: { name: string; re: number[]; im?: number[] }[];
}
