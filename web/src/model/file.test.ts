import { describe, expect, it } from 'vitest';
import { loadText, parseSchematic, saveSchematic } from './file';
import { addPart, addWire } from './ops';
import { emptyDoc } from './types';

describe('schematic files', () => {
  it('round-trips a drawing through JSON', () => {
    let doc = emptyDoc();
    doc.title = 'rt';
    doc = addPart(doc, 'R', { x: 0, y: 0 }, 1, true).doc;
    doc = addWire(doc, { x: 2, y: 0 }, { x: 5, y: 3 });
    const back = parseSchematic(saveSchematic(doc));
    expect(back).toEqual(doc);
  });

  it('rejects things that are not schematics', () => {
    expect(parseSchematic('not json')).toBeNull();
    expect(parseSchematic('{"parts": 1, "wires": []}')).toBeNull();
    expect(parseSchematic('{"parts": [{"id": "a"}], "wires": []}')).toBeNull();
    expect(loadText('{"x": 1}').warnings).toHaveLength(1);
  });

  it('sends anything else to the netlist importer', () => {
    const { doc } = loadText('t\nR1 a 0 1k\n');
    expect(doc.parts.some((p) => p.kind === 'R')).toBe(true);
  });
});
