import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { EXAMPLES, EXAMPLE_FILES } from './examples';
import { exportNetlist } from './model/netlist';

const PINS: Record<string, number> = { r: 2, c: 2, l: 2, v: 2, i: 2, d: 2, q: 3, m: 4, e: 4, g: 4, f: 2, h: 2 };

/** Inlines `.subckt` instances so a hierarchical netlist can be compared with a flat one. */
function flatten(text: string): string {
  const lines = text.split('\n');
  const subs = new Map<string, { ports: string[]; body: string[] }>();
  const top: string[] = [lines[0] as string];
  let open: { name: string; ports: string[]; body: string[] } | null = null;
  for (const raw of lines.slice(1)) {
    const t = raw.trim().toLowerCase();
    if (t.startsWith('.subckt')) {
      const w = t.split(/\s+/);
      open = { name: w[1] as string, ports: w.slice(2), body: [] };
    } else if (t.startsWith('.ends') && open !== null) {
      subs.set(open.name, open);
      open = null;
    } else if (open !== null) {
      if (t !== '' && !t.startsWith('*')) open.body.push(t);
    } else top.push(t);
  }
  const out: string[] = [top[0] as string];
  for (const line of top.slice(1)) {
    if (!line.startsWith('x')) {
      out.push(line);
      continue;
    }
    const w = line.split(/\s+/);
    const sub = subs.get(w[w.length - 1] as string);
    if (sub === undefined) continue;
    const map = new Map(sub.ports.map((p, i) => [p, w[1 + i] as string]));
    for (const b of sub.body) {
      const t = b.split(/\s+/);
      const n = PINS[(t[0] as string)[0] as string] ?? 2;
      const nets = t.slice(1, 1 + n).map((x) => (x === '0' ? '0' : map.get(x) ?? `${w[0]}.${x}`));
      out.push([`${t[0]}.${w[0]}`, ...nets, ...t.slice(1 + n)].join(" "));
    }
  }
  return out.join('\n');
}

interface Element {
  letter: string;
  nets: string[];
  detail: string;
}

const SYMMETRIC = new Set(['r', 'c', 'l']);

function parseElements(text: string): Element[] {
  const out: Element[] = [];
  for (const raw of flatten(text).split('\n').slice(1)) {
    const line = raw.trim().toLowerCase();
    if (line === '' || line.startsWith('*') || line.startsWith('.')) continue;
    const t = line.split(/\s+/);
    const letter = (t[0] as string)[0] as string;
    const pins = PINS[letter] ?? 2;
    out.push({ letter, nets: t.slice(1, 1 + pins), detail: t.slice(1 + pins).join(' ') });
  }
  return out;
}

/**
 * A name-free fingerprint of a netlist: colors of elements and nets are
 * refined together until they stop changing, so two netlists that differ only
 * in node and element names get the same fingerprint.
 */
function fingerprint(text: string): string {
  const els = parseElements(text);
  const nets = new Set<string>();
  els.forEach((e) => e.nets.forEach((n) => nets.add(n === 'gnd' ? '0' : n)));
  const norm = (n: string) => (n === 'gnd' ? '0' : n);
  let netColor = new Map([...nets].map((n) => [n, n === '0' ? 'ground' : 'net']));
  let elColor = els.map((e) => `${e.letter}:${e.detail}`);
  for (let round = 0; round < 8; round++) {
    elColor = els.map((e, i) => {
      const pins = e.nets.map((n) => netColor.get(norm(n)) ?? '?');
      const used = SYMMETRIC.has(e.letter) ? [...pins].sort() : pins;
      return `${elColor[i]}(${used.join(',')})`;
    });
    const next = new Map<string, string>();
    for (const n of nets) {
      const seen: string[] = [];
      els.forEach((e, i) => {
        e.nets.forEach((p, k) => {
          if (norm(p) === n) seen.push(`${elColor[i]}@${SYMMETRIC.has(e.letter) ? 0 : k}`);
        });
      });
      next.set(n, `${netColor.get(n)}[${seen.sort().join(';')}]`);
    }
    netColor = next;
    // Rename long colors by their sorted order so the names do not depend on
    // the order the nets were found in.
    const netNames = [...new Set(netColor.values())].sort();
    netColor = new Map([...netColor].map(([n, c]) => [n, n === '0' ? 'ground' : `c${netNames.indexOf(c)}`]));
    const elNames = [...new Set(elColor)].sort();
    elColor = elColor.map((c) => `e${elNames.indexOf(c)}`);
  }
  // Colors are renamed by first use, so compare the sorted structure itself.
  const structure = els
    .map((e, i) => {
      const pins = e.nets.map((n) => netColor.get(norm(n)) ?? '?');
      return `${e.letter}|${e.detail}|${(SYMMETRIC.has(e.letter) ? [...pins].sort() : pins).join(',')}|${elColor[i]}`;
    })
    .sort();
  return structure.join('\n');
}

function directivesOf(text: string): string[] {
  return text
    .split('\n')
    .map((l) => l.trim().toLowerCase().replace(/\s+/g, ' '))
    .filter((l) => l.startsWith('.') && !/^\.(model|subckt|ends|end)\b/.test(l));
}

function modelsOf(text: string): string[] {
  return text
    .split('\n')
    .map((l) => l.trim().toLowerCase().replace(/\s+/g, ' '))
    .filter((l) => l.startsWith('.model'))
    .map((l) => l.replace(/^\.model \S+ /, ''))
    .sort();
}

describe('shipped example layouts', () => {
  for (const ex of EXAMPLES) {
    const file = EXAMPLE_FILES[ex.id] as string;
    const shipped = readFileSync(new URL(`../../examples/${file}.cir`, import.meta.url), 'utf8');
    it(`${ex.title} draws the same circuit as examples/${file}.cir`, () => {
      const { text, warnings } = exportNetlist(ex.build());
      expect(warnings).toEqual([]);
      expect(fingerprint(text)).toEqual(fingerprint(shipped));
      expect(directivesOf(text)).toEqual(directivesOf(shipped));
      expect(modelsOf(text)).toEqual(modelsOf(shipped));
    });
  }

  it('the fingerprint tells different circuits apart', () => {
    const a = 't\nR1 a 0 1k\nR2 a b 1k\nC1 b 0 1u\n';
    const swapped = 't\nR1 a 0 1k\nR2 a b 1k\nC1 a 0 1u\n';
    expect(fingerprint(a)).toEqual(fingerprint('t\nR9 x 0 1k\nR8 x y 1k\nC7 0 y 1u\n'));
    expect(fingerprint(a)).not.toEqual(fingerprint(swapped));
  });
});
