import { describe, expect, it } from 'vitest';
import { extract } from '../model/extract';
import { addPart, addWire } from '../model/ops';
import type { Doc, Part } from '../model/types';
import { emptyDoc } from '../model/types';
import { FlowNetwork } from './flow';

/** V1 at left, R1 on top, R2 on the right, ground at the bottom left. */
function loop(): { doc: Doc; v: Part; r1: Part; r2: Part } {
  let doc = emptyDoc();
  const v = addPart(doc, 'V', { x: 6, y: 10 });
  doc = v.doc;
  const r1 = addPart(doc, 'R', { x: 14, y: 4 });
  doc = r1.doc;
  const r2 = addPart(doc, 'R', { x: 20, y: 10 }, 1);
  doc = r2.doc;
  doc = addPart(doc, 'GND', { x: 6, y: 16 }).doc;
  const w = (ax: number, ay: number, bx: number, by: number) => {
    doc = addWire(doc, { x: ax, y: ay }, { x: bx, y: by });
  };
  w(6, 8, 6, 4);
  w(6, 4, 12, 4);
  w(16, 4, 20, 4);
  w(20, 4, 20, 8);
  w(20, 12, 20, 14);
  w(20, 14, 6, 14);
  w(6, 12, 6, 16);
  const find = (id: string) => doc.parts.find((p) => p.id === id) as Part;
  return { doc, v: find(v.id), r1: find(r1.id), r2: find(r2.id) };
}

describe('flow network', () => {
  it('spreads a loop current along the wires with the right direction', () => {
    const { doc } = loop();
    const net = new FlowNetwork(doc, extract(doc));
    // 5 V across 2 kohm: 2.5 mA leaves the source at its + pin and returns at -.
    const into = (part: Part, pin: number): number => {
      const i = 2.5e-3;
      if (part.kind === 'V') return pin === 0 ? -i : i;
      if (part.kind === 'R') return pin === 0 ? i : -i;
      return 0;
    };
    const flows = new Float64Array(net.edges.length);
    net.solve(into, flows);
    expect(flows.length).toBeGreaterThan(5);
    for (const [k, e] of net.edges.entries()) {
      // Current rises on the source wire, runs left to right on top, down on the right.
      const f = flows[k] as number;
      // The stub down to the ground symbol carries nothing in a closed loop.
      if (e.a.y === 16 || e.b.y === 16) {
        expect(f).toBeCloseTo(0, 15);
        continue;
      }
      expect(Math.abs(f)).toBeCloseTo(2.5e-3, 12);
      if (e.a.x === 6 && e.b.x === 6 && e.a.y >= 4 && e.b.y <= 8) {
        const upward = e.b.y < e.a.y;
        expect(f > 0).toBe(upward);
      }
      if (e.a.y === 4 && e.b.y === 4 && e.a.x < e.b.x) expect(f).toBeGreaterThan(0);
      if (e.a.x === 20 && e.b.x === 20 && e.a.y < e.b.y && e.b.y <= 8) expect(f).toBeGreaterThan(0);
    }
  });

  it('splits current at a junction and recombines it', () => {
    let doc = emptyDoc();
    const a = addPart(doc, 'R', { x: 8, y: 4 }); // pins (6,4) (10,4)
    doc = a.doc;
    const b = addPart(doc, 'R', { x: 14, y: 8 }, 1); // pins (14,6) (14,10)
    doc = b.doc;
    const c = addPart(doc, 'R', { x: 20, y: 8 }, 1); // pins (20,6) (20,10)
    doc = c.doc;
    doc = addPart(doc, 'GND', { x: 14, y: 14 }).doc;
    const w = (ax: number, ay: number, bx: number, by: number) => {
      doc = addWire(doc, { x: ax, y: ay }, { x: bx, y: by });
    };
    w(10, 4, 20, 4); // top rail: tap to b at (14,4)
    w(14, 4, 14, 6);
    w(20, 4, 20, 6);
    w(14, 10, 14, 12);
    w(20, 10, 20, 12);
    w(14, 12, 20, 12);
    w(14, 12, 14, 14);
    const net = new FlowNetwork(doc, extract(doc));
    const into = (part: Part, pin: number): number => {
      if (part.id === a.id) return pin === 0 ? 3e-3 : -3e-3; // 3 mA enters R1 at its left pin
      if (part.id === b.id) return pin === 0 ? 1e-3 : -1e-3;
      if (part.id === c.id) return pin === 0 ? 2e-3 : -2e-3;
      return 0;
    };
    // R1 drives its current into the rail at pin 1: rail edges carry 3 mA then 2 mA.
    const flows = new Float64Array(net.edges.length);
    net.solve(into, flows);
    const edge = (ax: number, ay: number, bx: number, by: number) =>
      net.edges.findIndex((e) => e.a.x === ax && e.a.y === ay && e.b.x === bx && e.b.y === by);
    expect(flows[edge(10, 4, 14, 4)]).toBeCloseTo(3e-3, 12);
    expect(flows[edge(14, 4, 20, 4)]).toBeCloseTo(2e-3, 12);
    expect(flows[edge(14, 4, 14, 6)]).toBeCloseTo(1e-3, 12);
  });

  it('assigns nets to wires and leaves loose wiring unassigned', () => {
    const { doc } = loop();
    const lone = addWire(doc, { x: 30, y: 30 }, { x: 34, y: 30 });
    const ex = extract(lone);
    const net = new FlowNetwork(lone, ex);
    const wireNets = [...net.netOfWire.values()];
    expect(wireNets.filter((n) => n >= 0).length).toBe(lone.wires.length - 1);
    expect(wireNets.filter((n) => n < 0).length).toBe(1);
  });
});
