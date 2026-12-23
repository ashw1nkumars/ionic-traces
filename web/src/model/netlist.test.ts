import { describe, expect, it } from 'vitest';
import { exportNetlist, importNetlist } from './netlist';
import { extract } from './extract';
import { addPart, addWire } from './ops';
import type { Doc } from './types';
import { emptyDoc } from './types';

function build(): Doc {
  // V1 5 V across R1 + R2 divider, drawn with wires.
  let doc: Doc = emptyDoc();
  doc.title = 'divider';
  doc = addPart(doc, 'V', { x: 0, y: 0 }).doc;
  doc = addPart(doc, 'R', { x: 8, y: -4 }).doc;
  doc = addPart(doc, 'R', { x: 12, y: 0 }, 1).doc;
  doc = addPart(doc, 'GND', { x: 0, y: 6 }).doc;
  doc = addWire(doc, { x: 0, y: -2 }, { x: 0, y: -4 });
  doc = addWire(doc, { x: 0, y: -4 }, { x: 6, y: -4 });
  doc = addWire(doc, { x: 10, y: -4 }, { x: 12, y: -4 });
  doc = addWire(doc, { x: 12, y: -4 }, { x: 12, y: -2 });
  doc = addWire(doc, { x: 12, y: 2 }, { x: 12, y: 4 });
  doc = addWire(doc, { x: 12, y: 4 }, { x: 0, y: 4 });
  doc = addWire(doc, { x: 0, y: 2 }, { x: 0, y: 6 });
  return doc;
}

describe('netlist export', () => {
  it('writes elements with net names and ends the deck', () => {
    const { text, warnings } = exportNetlist(build());
    const lines = text.trim().split('\n');
    expect(lines[0]).toBe('divider');
    expect(lines).toContain('V1 n1 0 DC 5');
    expect(lines.some((l) => /^R1 n1 n2 1k$/.test(l))).toBe(true);
    expect(lines.some((l) => /^R2 n2 0 1k$/.test(l))).toBe(true);
    expect(lines[lines.length - 1]).toBe('.end');
    expect(warnings).toEqual([]);
  });

  it('adds default model cards when parts are placed and uses SPICE pin order', () => {
    let doc = emptyDoc();
    doc = addPart(doc, 'NPN', { x: 0, y: 0 }).doc;
    doc = addPart(doc, 'NMOS', { x: 10, y: 0 }).doc;
    expect(doc.models).toContain('.model qnpn NPN(');
    expect(doc.models).toContain('.model nmos1 NMOS(');
    const { text } = exportNetlist(doc);
    // Collector, base, emitter then the model.
    expect(text).toMatch(/^Q1 \S+ \S+ \S+ qnpn$/m);
    expect(text).toMatch(/^M1 \S+ \S+ \S+ \S+ nmos1 W=10u L=1u$/m);
  });

  it('ties a floating MOSFET bulk to the source', () => {
    let doc = emptyDoc();
    const placed = addPart(doc, 'NMOS', { x: 0, y: 0 });
    doc = placed.doc;
    // Label drain, gate and source; leave the bulk alone.
    for (const [text, x, y] of [
      ['d', 2, -2],
      ['g', -2, 0],
      ['s', 2, 2],
    ] as const) {
      doc = addPart(doc, 'LABEL', { x, y }).doc;
      doc.parts[doc.parts.length - 1]!.props['text'] = text;
    }
    const { text } = exportNetlist(doc);
    expect(text).toMatch(/^M1 d g s s nmos1 /m);
  });

  it('warns about a missing model, a lone pin and a missing ground', () => {
    let doc = emptyDoc();
    doc = addPart(doc, 'D', { x: 0, y: 0 }).doc;
    doc = { ...doc, models: '' };
    const { warnings } = exportNetlist(doc);
    expect(warnings.some((w) => w.includes('model dmod'))).toBe(true);
    expect(warnings.some((w) => w.includes('not connected'))).toBe(true);
    expect(warnings.some((w) => w.includes('no ground'))).toBe(true);
  });

  it('keeps names unique and prefixed with the element letter', () => {
    let doc = emptyDoc();
    doc = addPart(doc, 'R', { x: 0, y: 0 }).doc;
    doc = addPart(doc, 'R', { x: 8, y: 0 }).doc;
    doc.parts[0]!.props['name'] = 'load';
    doc.parts[1]!.props['name'] = 'Rload';
    const { text } = exportNetlist(doc);
    expect(text).toMatch(/^Rload /m);
    expect(text).toMatch(/^Rload_2 /m);
  });

  it('appends model cards and directives', () => {
    const doc = { ...build(), directives: '.tran 1u 1m\n.ic v(n2)=1' };
    const { text } = exportNetlist(doc);
    expect(text).toContain('.tran 1u 1m\n.ic v(n2)=1\n.end');
  });
});

const NETLIST = `common emitter
Vcc vcc 0 DC 12
Vin in 0 SIN(0 0.02 5k) AC 1
Cin in b 10u
R1 vcc b 47k
R2 b 0 10k
Rc vcc c 2.2k
Re e 0 1k IC=1
Q1 c b e qn
Mn out c 0 0 nm W=20u L=2u
Mp out c vcc vcc pm W=40u L=2u
E1 x 0 b 0 2
F1 y 0 Vcc 3
D1 out 0 dm
.model qn NPN(IS=2e-15 BF=150)
.model nm NMOS(VTO=0.8)
.model pm PMOS(VTO=-0.8)
.model dm D(IS=1e-14)
.tran 2u 1m
.end
`;

describe('netlist import', () => {
  it('places every element and keeps the model cards and directives', () => {
    const { doc, warnings } = importNetlist(NETLIST);
    expect(warnings).toEqual([]);
    expect(doc.title).toBe('common emitter');
    const kinds = doc.parts.filter((p) => !['LABEL', 'GND'].includes(p.kind)).map((p) => p.kind);
    expect(kinds).toEqual(['V', 'V', 'C', 'R', 'R', 'R', 'R', 'NPN', 'NMOS', 'PMOS', 'E', 'F', 'D']);
    expect(doc.models.split('\n')).toHaveLength(4);
    expect(doc.directives).toBe('.tran 2u 1m');
    const q = doc.parts.find((p) => p.kind === 'NPN');
    expect(q?.props['model']).toBe('qn');
  });

  it('round-trips through export with the same connections', () => {
    const { doc } = importNetlist(NETLIST);
    const out = exportNetlist(doc).text;
    const norm = (t: string) =>
      t
        .split('\n')
        .slice(1)
        .map((l) => l.trim().toLowerCase().replace(/\s+/g, ' '))
        .filter((l) => l !== '' && !l.startsWith('.'))
        .sort();
    expect(norm(out)).toEqual(norm(NETLIST));
    expect(extract(doc).warnings).toEqual([]);
  });

  it('reports lines it cannot import', () => {
    const { warnings } = importNetlist('t\nX1 a b sub\n.subckt sub a b\nR1 a b 1\n.ends\n');
    expect(warnings.length).toBeGreaterThan(0);
  });
});
