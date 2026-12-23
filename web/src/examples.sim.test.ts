import { createRequire } from 'node:module';
import { describe, expect, it } from 'vitest';
import { EXAMPLES } from './examples';
import { suggestScale } from './live/units';
import { exportNetlist } from './model/netlist';

interface WasmSim {
  node_voltages(): Float64Array;
  node_names(): string[];
  pin_currents(): Float64Array;
  pin_offsets(): Uint32Array;
  element_names(): string[];
  advance(dt: number, steps: number): number;
  time(): number;
  run_cards(): string[];
  free(): void;
}
const require = createRequire(import.meta.url);
const { Sim } = require('../.wasm-node/it_wasm.js') as { Sim: new (n: string, h: number) => WasmSim };

describe('example layouts run in the wasm simulator', () => {
  for (const ex of EXAMPLES) {
    it(`${ex.title}: steps, conserves current and runs its analysis cards`, () => {
      const { text } = exportNetlist(ex.build());
      const sim = new Sim(text, 0);
      const span = suggestScale(text) * 0.3;
      const adv = sim.advance(span, 2_000_000);
      expect(adv).toBeCloseTo(span, 9);
      expect(sim.node_voltages().every(Number.isFinite)).toBe(true);
      const off = sim.pin_offsets();
      const pins = sim.pin_currents();
      for (let e = 0; e + 1 < off.length; e++) {
        let sum = 0;
        let mag = 1e-9;
        for (let k = off[e] as number; k < (off[e + 1] as number); k++) {
          sum += pins[k] as number;
          mag = Math.max(mag, Math.abs(pins[k] as number));
        }
        expect(Math.abs(sum)).toBeLessThan(1e-6 * mag + 1e-9);
      }
      const tables = sim.run_cards().map((t) => JSON.parse(t) as { kind: string; axis: number[] });
      expect(tables.length).toBeGreaterThan(0);
      for (const t of tables) expect(t.axis.length).toBeGreaterThan(5);
      sim.free();
    });
  }
});
