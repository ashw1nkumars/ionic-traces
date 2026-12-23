/// <reference lib="webworker" />
import init, { Sim } from '../wasm/it_wasm.js';
import type { FromWorker, ToWorker } from './protocol';

const ctx = self as unknown as DedicatedWorkerGlobalScope;

/** Frames per second the page is sent, and the work allowed per frame. */
const FRAME_MS = 1000 / 60;
const BUDGET_MS = 11;
/** The simulated time of a frame is sampled this many times for the scope. */
const SLICES = 48;
const STEPS_PER_SLICE = 4000;

let sim: Sim | null = null;
let scale = 1;
let paused = false;
let fatal = false;
let last = performance.now();
let nodeNames: string[] = [];
let probeIdx: number[] = [];
let vbuf = new Float64Array(0);
let pbuf = new Float64Array(0);
const ready = init();

function post(msg: FromWorker, transfer: Transferable[] = []): void {
  ctx.postMessage(msg, transfer);
}

function fail(message: string, isFatal: boolean): void {
  fatal = fatal || isFatal;
  post({ type: 'error', message, fatal: isFatal });
}

function message(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

function load(netlist: string, hmax: number): void {
  sim?.free();
  sim = null;
  fatal = false;
  try {
    sim = new Sim(netlist, hmax);
  } catch (e) {
    fail(message(e), true);
    return;
  }
  nodeNames = sim.node_names();
  const pinOffsets = sim.pin_offsets();
  vbuf = new Float64Array(nodeNames.length);
  pbuf = new Float64Array(pinOffsets[pinOffsets.length - 1] ?? 0);
  probeIdx = [];
  last = performance.now();
  post({
    type: 'ready',
    nodes: nodeNames,
    branches: sim.branch_names(),
    elements: sim.element_names(),
    pinOffsets,
  });
}

function setProbes(nodes: string[]): void {
  probeIdx = nodes.map((n) => nodeNames.indexOf(n.toLowerCase()));
}

function tick(): void {
  const now = performance.now();
  const wall = Math.min((now - last) / 1000, 0.1);
  last = now;
  if (sim === null || paused || fatal) return;
  const target = wall * scale;
  if (!(target > 0)) return;
  const started = performance.now();
  const slice = target / SLICES;
  const times = new Float64Array(SLICES);
  const probes = probeIdx.map(() => new Float64Array(SLICES));
  let n = 0;
  let behind = false;
  try {
    for (let k = 0; k < SLICES; k++) {
      const adv = sim.advance(slice, STEPS_PER_SLICE);
      sim.copy_node_voltages(vbuf);
      times[n] = sim.time();
      probeIdx.forEach((idx, j) => {
        const arr = probes[j];
        if (arr !== undefined) arr[n] = idx >= 0 ? (vbuf[idx] ?? 0) : 0;
      });
      n += 1;
      if (adv < slice * 0.999) {
        behind = true;
        // The step cap was hit: carry on next frame rather than stall this one.
        break;
      }
      if (performance.now() - started > BUDGET_MS) {
        behind = k + 1 < SLICES;
        break;
      }
    }
    sim.copy_pin_currents(pbuf);
  } catch (e) {
    fail(message(e), true);
    return;
  }
  const v = vbuf.slice();
  const p = pbuf.slice();
  const samples = { t: times.slice(0, n), v: probes.map((a) => a.slice(0, n)) };
  post(
    { type: 'snapshot', t: sim.time(), v, p, behind, samples },
    [v.buffer, p.buffer, samples.t.buffer, ...samples.v.map((a) => a.buffer)],
  );
}

ctx.addEventListener('message', (ev: MessageEvent<ToWorker>) => {
  const msg = ev.data;
  void ready.then(() => {
    switch (msg.type) {
      case 'load':
        load(msg.netlist, msg.hmax ?? 0);
        break;
      case 'stop':
        sim?.free();
        sim = null;
        break;
      case 'speed':
        scale = msg.scale;
        break;
      case 'pause':
        paused = true;
        break;
      case 'resume':
        paused = false;
        last = performance.now();
        break;
      case 'probes':
        setProbes(msg.nodes);
        break;
      case 'analyze':
        if (sim === null) {
          fail('nothing is loaded', false);
          break;
        }
        try {
          post({ type: 'analysis', id: msg.id, tables: sim.run_cards() });
        } catch (e) {
          fail(message(e), false);
        }
        break;
    }
  });
});

setInterval(tick, FRAME_MS);
