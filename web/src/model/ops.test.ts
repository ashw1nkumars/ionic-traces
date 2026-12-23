import { describe, expect, it } from 'vitest';
import { worldPins } from './geometry';
import { extract, pinKey } from './extract';
import { addPart, addWire, deleteSelection, flipPart, moveSelection, nextName, orthogonal, rotatePart } from './ops';
import { emptyDoc } from './types';

describe('geometry', () => {
  it('rotates pins clockwise and mirrors before rotating', () => {
    const { doc, id } = addPart(emptyDoc(), 'NPN', { x: 10, y: 10 });
    const p = doc.parts.find((x) => x.id === id)!;
    expect(worldPins(p).map((q) => [q.x, q.y])).toEqual([
      [12, 8],
      [8, 10],
      [12, 12],
    ]);
    const quarter = { ...p, rot: 1 as const };
    expect(worldPins(quarter).map((q) => [q.x, q.y])).toEqual([
      [12, 12],
      [10, 8],
      [8, 12],
    ]);
    const flipped = { ...p, flip: true };
    expect(worldPins(flipped).map((q) => [q.x, q.y])).toEqual([
      [8, 8],
      [12, 10],
      [8, 12],
    ]);
  });
});

describe('editing operations', () => {
  it('names parts uniquely', () => {
    let doc = emptyDoc();
    doc = addPart(doc, 'R', { x: 0, y: 0 }).doc;
    doc = addPart(doc, 'R', { x: 8, y: 0 }).doc;
    expect(doc.parts.map((p) => p.props['name'])).toEqual(['R1', 'R2']);
    doc = deleteSelection(doc, { parts: [doc.parts[0]!.id], wires: [] });
    expect(nextName(doc, 'R')).toBe('R1');
    expect(nextName(doc, 'NPN')).toBe('Q1');
  });

  it('splits diagonal wires into two orthogonal segments', () => {
    expect(orthogonal({ x: 0, y: 0 }, { x: 4, y: 3 })).toEqual([
      [{ x: 0, y: 0 }, { x: 4, y: 0 }],
      [{ x: 4, y: 0 }, { x: 4, y: 3 }],
    ]);
    expect(orthogonal({ x: 0, y: 0 }, { x: 0, y: 3 })).toHaveLength(1);
    expect(orthogonal({ x: 1, y: 1 }, { x: 1, y: 1 })).toHaveLength(0);
    const doc = addWire(emptyDoc(), { x: 0, y: 0 }, { x: 4, y: 3 });
    expect(doc.wires).toHaveLength(2);
    expect(addWire(doc, { x: 0, y: 0 }, { x: 4, y: 3 }).wires).toHaveLength(2);
  });

  it('drags wires along when a part moves and keeps them orthogonal', () => {
    let doc = emptyDoc();
    const placed = addPart(doc, 'R', { x: 0, y: 0 });
    doc = placed.doc;
    doc = addWire(doc, { x: 2, y: 0 }, { x: 8, y: 0 });
    const moved = moveSelection(doc, { parts: [placed.id], wires: [] }, 0, 3);
    for (const w of moved.wires) expect(w.a.x === w.b.x || w.a.y === w.b.y).toBe(true);
    // The wire still touches the moved resistor's pin.
    const r = moved.parts[0]!;
    const pin = worldPins(r)[1]!;
    expect(
      moved.wires.some((w) => (w.a.x === pin.x && w.a.y === pin.y) || (w.b.x === pin.x && w.b.y === pin.y)),
    ).toBe(true);
    // And it still reaches the far end.
    expect(moved.wires.some((w) => w.b.x === 8 && w.b.y === 0)).toBe(true);
  });

  it('keeps connectivity through a rotation', () => {
    let doc = emptyDoc();
    const a = addPart(doc, 'R', { x: 0, y: 0 });
    doc = a.doc;
    const g = addPart(doc, 'GND', { x: 6, y: 0 });
    doc = g.doc;
    doc = addWire(doc, { x: 2, y: 0 }, { x: 6, y: 0 });
    const before = extract(doc);
    expect(before.netNames[before.netOfPin.get(pinKey(a.id, 1)) ?? -1]).toBe('0');
    const rotated = rotatePart(doc, a.id);
    const after = extract(rotated);
    expect(after.netNames[after.netOfPin.get(pinKey(a.id, 1)) ?? -1]).toBe('0');
    const flipped = flipPart(rotated, a.id);
    const again = extract(flipped);
    expect(again.netNames[again.netOfPin.get(pinKey(a.id, 1)) ?? -1]).toBe('0');
  });

  it('moves selected wires with the parts', () => {
    let doc = emptyDoc();
    doc = addWire(doc, { x: 0, y: 0 }, { x: 4, y: 0 });
    const moved = moveSelection(doc, { parts: [], wires: [doc.wires[0]!.id] }, 2, 1);
    expect(moved.wires[0]).toMatchObject({ a: { x: 2, y: 1 }, b: { x: 6, y: 1 } });
  });
});
