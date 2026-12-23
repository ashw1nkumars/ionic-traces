import { describe, expect, it } from 'vitest';
import { extract, pinKey } from './extract';
import type { Doc, Part, PartKind, Pt, Rotation, Wire } from './types';
import { emptyDoc } from './types';

let n = 0;
function part(kind: PartKind, x: number, y: number, props: Record<string, string> = {}, rot: Rotation = 0): Part {
  n += 1;
  return { id: `p${n}`, kind, pos: { x, y }, rot, flip: false, props };
}
function wire(a: Pt, b: Pt): Wire {
  n += 1;
  return { id: `w${n}`, a, b };
}
function doc(parts: Part[], wires: Wire[]): Doc {
  return { ...emptyDoc(), parts, wires };
}
const P = (x: number, y: number): Pt => ({ x, y });

describe('net extraction', () => {
  it('joins pins through wires and names ground 0', () => {
    const v = part('V', 0, 0);
    const r = part('R', 6, 2);
    const g = part('GND', 0, 6);
    const d = doc(
      [v, r, g],
      [
        wire(P(0, -2), P(0, -4)),
        wire(P(0, -4), P(4, -4)),
        wire(P(4, -4), P(4, 2)),
        wire(P(4, 2), P(4, 2)),
        wire(P(8, 2), P(8, 4)),
        wire(P(8, 4), P(0, 4)),
        wire(P(0, 4), P(0, 2)),
        wire(P(0, 4), P(0, 6)),
      ],
    );
    const ex = extract(d);
    const net = (p: Part, i: number) => ex.netNames[ex.netOfPin.get(pinKey(p.id, i)) ?? -1];
    expect(net(v, 1)).toBe('0');
    expect(net(r, 1)).toBe('0');
    expect(net(g, 0)).toBe('0');
    expect(net(v, 0)).not.toBe('0');
    expect(net(r, 0)).toBe(net(v, 0));
    expect(ex.warnings).toEqual([]);
  });

  it('does not connect wires that only cross', () => {
    const top = part('R', 0, -4, {}, 1); // vertical: pins (0,-6) and (0,-2)
    const bot = part('R', 0, 4, {}, 1); // pins (0,2) and (0,6)
    const left = part('R', -4, 0); // pins (-6,0) (-2,0)
    const right = part('R', 4, 0); // pins (2,0) (6,0)
    // Vertical wire from top to bottom passes (0,0); horizontal from left to right too.
    const d = doc(
      [top, bot, left, right],
      [wire(P(0, -2), P(0, 2)), wire(P(-2, 0), P(2, 0))],
    );
    const ex = extract(d);
    const net = (p: Part, i: number) => ex.netOfPin.get(pinKey(p.id, i));
    expect(net(top, 1)).toBe(net(bot, 0));
    expect(net(left, 1)).toBe(net(right, 0));
    expect(net(top, 1)).not.toBe(net(left, 1));
  });

  it('connects a wire end that lands on the middle of another wire (T junction)', () => {
    const a = part('R', -4, -4); // pins (-6,-4) (-2,-4)
    const b = part('R', 6, 4); // pins (4,4) (8,4)
    const c = part('R', 0, 8, {}, 1); // pins (0,6) (0,10)
    const d = doc(
      [a, b, c],
      [
        wire(P(-2, -4), P(4, -4)), // long horizontal wire
        wire(P(4, -4), P(4, 4)),
        wire(P(0, -4), P(0, 6)), // starts in the middle of the horizontal wire
      ],
    );
    const ex = extract(d);
    const net = (p: Part, i: number) => ex.netOfPin.get(pinKey(p.id, i));
    expect(net(c, 0)).toBe(net(a, 1));
    expect(net(b, 0)).toBe(net(a, 1));
  });

  it('connects a pin that sits on a wire and overlapping collinear wires', () => {
    const r = part('R', 0, 0); // pins (-2,0) (2,0)
    const s = part('R', 8, 0); // pins (6,0) (10,0)
    const d = doc(
      [r, s],
      [wire(P(-6, 0), P(4, 0)), wire(P(3, 0), P(6, 0))],
    );
    const ex = extract(d);
    const net = (p: Part, i: number) => ex.netOfPin.get(pinKey(p.id, i));
    expect(net(r, 0)).toBe(net(r, 1));
    expect(net(r, 1)).toBe(net(s, 0));
    expect(net(s, 1)).not.toBe(net(s, 0));
  });

  it('joins labels with the same text and ground aliases', () => {
    const a = part('R', 0, 0);
    const b = part('R', 0, 10);
    const la = part('LABEL', -2, -2, { text: 'Out' });
    const lb = part('LABEL', -2, 12, { text: 'out' });
    const g = part('LABEL', 2, 2, { text: 'GND' });
    const d = doc(
      [a, b, la, lb, g],
      [wire(P(-2, 0), P(-2, -2)), wire(P(-2, 10), P(-2, 12)), wire(P(2, 0), P(2, 2))],
    );
    const ex = extract(d);
    const net = (p: Part, i: number) => ex.netNames[ex.netOfPin.get(pinKey(p.id, i)) ?? -1];
    expect(net(a, 0)).toBe('out');
    expect(net(b, 0)).toBe('out');
    expect(net(a, 1)).toBe('0');
    expect(ex.warnings).toEqual([]);
  });

  it('warns about a missing ground and conflicting labels', () => {
    const a = part('R', 0, 0);
    const l1 = part('LABEL', -2, -2, { text: 'x' });
    const l2 = part('LABEL', -2, -4, { text: 'y' });
    const ex = extract(doc([a, l1, l2], [wire(P(-2, 0), P(-2, -4))]));
    expect(ex.warnings.some((w) => w.includes('no ground'))).toBe(true);
    expect(ex.warnings.some((w) => w.includes('x, y'))).toBe(true);
  });

  it('respects rotation when finding pins', () => {
    const r = part('R', 0, 0, {}, 1); // vertical
    const g = part('GND', 0, 4);
    const ex = extract(doc([r, g], [wire(P(0, 2), P(0, 4))]));
    expect(ex.netNames[ex.netOfPin.get(pinKey(r.id, 1)) ?? -1]).toBe('0');
    expect(ex.netNames[ex.netOfPin.get(pinKey(r.id, 0)) ?? -1]).not.toBe('0');
  });
});
