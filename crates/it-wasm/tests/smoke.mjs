// Drives the built wasm module from Node the way the browser worker does.
// Usage: node smoke.mjs <path to the nodejs wasm-bindgen output>
import { createRequire } from 'node:module';
import assert from 'node:assert/strict';

const require = createRequire(import.meta.url);
const { Sim } = require(process.argv[2] ?? './pkg/it_wasm.js');

const near = (a, b, tol, msg) => assert.ok(Math.abs(a - b) <= tol, `${msg}: ${a} vs ${b}`);

const rc = 'rc\nV1 in 0 PULSE(0 5 0 1n 1n 1 2) AC 1\nR1 in out 1k\nC1 out 0 1u\n.tran 50u 5m\n.ac dec 5 10 100k\n';
const sim = new Sim(rc, 0);
assert.deepEqual(sim.node_names(), ['in', 'out']);
assert.deepEqual(sim.branch_names(), ['v1']);

// A render loop: 60 Hz wall frames, each advancing 1/60 s of simulated time scaled by 0.06.
const frame = 1 / 60;
const scale = 0.06;
const buf = new Float64Array(2);
let simulated = 0;
for (let k = 0; k < 60; k++) {
  simulated += sim.advance(frame * scale, 10_000);
  sim.copy_node_voltages(buf);
}
near(sim.time(), simulated, 1e-12, 'time accounting');
near(sim.time(), 0.06, 1e-9, 'one second of frames at 0.06x');
near(buf[1], 5 * (1 - Math.exp(-sim.time() / 1e-3)), 0.05, 'RC charge curve');

const currents = sim.element_currents();
assert.equal(currents.length, sim.element_names().length);
near(currents[0], (5 - buf[1]) / 1e3, 1e-6, 'resistor current');

// One-shot analyses come back as JSON tables.
const [tran, ac] = sim.run_cards().map(JSON.parse);
assert.equal(tran.kind, 'tran');
assert.equal(tran.axis.length, 101);
assert.equal(ac.kind, 'ac');
const out = ac.series.find((s) => s.name === 'v(out)');
const fc = 1 / (2 * Math.PI * 1e3 * 1e-6);
near(Math.hypot(out.re[0], out.im[0]), 1 / Math.sqrt(1 + (10 / fc) ** 2), 1e-6, 'gain at 10 Hz');

const op = new Sim('d\nV1 a 0 6\nR1 a b 1k\nR2 b 0 2k\n', 1e-3).op();
near(op[1], 4, 1e-9, 'divider operating point');

assert.throws(() => new Sim('bad\nR1 a 0 oops\n', 0), /line 2/);
console.log('wasm smoke test passed');
