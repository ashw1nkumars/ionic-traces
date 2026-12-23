import { DEFAULT_PROPS, PART_LETTER, hasModel } from './defaults';
import { extract, pinKey } from './extract';
import { localToWorldOffset, PIN_DEFS } from './geometry';
import type { Doc, Part, PartKind, Rotation, Wire } from './types';
import { emptyDoc } from './types';

export interface NetlistResult {
  text: string;
  warnings: string[];
  /** Net name of each part pin, keyed `partId:pinIndex`, for probes and readouts. */
  netOfPin: Map<string, string>;
  /** SPICE element name of each part, keyed by part id. */
  elementName: Map<string, string>;
}

const SPICE_KINDS: PartKind[] = ['R', 'C', 'L', 'V', 'I', 'D', 'NPN', 'PNP', 'NMOS', 'PMOS', 'E', 'G', 'F', 'H'];

export function isElement(kind: PartKind): boolean {
  return SPICE_KINDS.includes(kind);
}

function clean(v: string | undefined, fallback: string): string {
  const t = (v ?? '').trim();
  return t === '' ? fallback : t;
}

/** Element name with the letter SPICE needs for the part kind. */
function spiceName(part: Part, taken: Set<string>): string {
  const letter = PART_LETTER[part.kind];
  let base = clean(part.props['name'], letter + '1').replace(/\s+/g, '_');
  if (!base.toUpperCase().startsWith(letter)) base = letter + base;
  let name = base;
  let n = 2;
  while (taken.has(name.toLowerCase())) name = `${base}_${n++}`;
  taken.add(name.toLowerCase());
  return name;
}

export function exportNetlist(doc: Doc): NetlistResult {
  const ex = extract(doc);
  const warnings = [...ex.warnings];
  const netOfPin = new Map<string, string>();
  const elementName = new Map<string, string>();
  const net = (part: Part, index: number): string => {
    const i = ex.netOfPin.get(pinKey(part.id, index));
    return i === undefined ? '0' : (ex.netNames[i] ?? '0');
  };
  for (const part of doc.parts) {
    PIN_DEFS[part.kind].forEach((_, i) => netOfPin.set(pinKey(part.id, i), net(part, i)));
  }

  const lines: string[] = [];
  const taken = new Set<string>();
  const missing = new Set<string>();
  const needModel = (m: string) => {
    if (!hasModel(doc.models, m)) missing.add(m);
  };
  for (const part of doc.parts) {
    if (!isElement(part.kind)) continue;
    const name = spiceName(part, taken);
    elementName.set(part.id, name);
    const n = (i: number) => net(part, i);
    const p = (k: string) => clean(part.props[k], DEFAULT_PROPS[part.kind][k] ?? '');
    switch (part.kind) {
      case 'R':
      case 'L':
        lines.push(`${name} ${n(0)} ${n(1)} ${p('value')}${part.props['ic'] ? ` IC=${part.props['ic']}` : ''}`);
        break;
      case 'C':
        lines.push(`${name} ${n(0)} ${n(1)} ${p('value')}${part.props['ic'] ? ` IC=${part.props['ic']}` : ''}`);
        break;
      case 'V':
      case 'I':
        lines.push(`${name} ${n(0)} ${n(1)} ${p('src')}`);
        break;
      case 'D':
        needModel(p('model'));
        lines.push(`${name} ${n(0)} ${n(1)} ${p('model')}`);
        break;
      case 'NPN':
      case 'PNP':
        needModel(p('model'));
        lines.push(`${name} ${n(0)} ${n(1)} ${n(2)} ${p('model')}`);
        break;
      case 'NMOS':
      case 'PMOS': {
        needModel(p('model'));
        const bulkIdx = ex.netOfPin.get(pinKey(part.id, 3));
        // A bulk pin nothing else touches follows the source, like a 3-pin symbol.
        const floating = bulkIdx !== undefined && (ex.pinCount[bulkIdx] ?? 0) <= 1;
        const bulk = floating ? n(2) : n(3);
        lines.push(`${name} ${n(0)} ${n(1)} ${n(2)} ${bulk} ${p('model')} W=${p('w')} L=${p('l')}`);
        break;
      }
      case 'E':
      case 'G':
        lines.push(`${name} ${n(0)} ${n(1)} ${n(2)} ${n(3)} ${p('value')}`);
        break;
      case 'F':
      case 'H':
        lines.push(`${name} ${n(0)} ${n(1)} ${p('ctrl')} ${p('value')}`);
        break;
      default:
        break;
    }
  }
  for (const m of missing) warnings.push(`model ${m} has no .model card`);
  for (const part of doc.parts) {
    if (!isElement(part.kind)) continue;
    PIN_DEFS[part.kind].forEach((pin, i) => {
      const idx = ex.netOfPin.get(pinKey(part.id, i));
      const lone = idx !== undefined && (ex.pinCount[idx] ?? 0) === 1 && ex.netNames[idx] !== '0';
      const bulk = (part.kind === 'NMOS' || part.kind === 'PMOS') && pin.role === 'b';
      if (lone && !bulk) {
        warnings.push(`${elementName.get(part.id) ?? part.kind} pin ${pin.role} is not connected`);
      }
    });
  }

  const title = clean(doc.title, 'schematic').replace(/\s+/g, ' ');
  const out = [title, ...lines];
  const models = doc.models.trim();
  if (models !== '') out.push(models);
  const directives = doc.directives.trim();
  if (directives !== '') out.push(directives);
  out.push('.end');
  return { text: out.join('\n') + '\n', warnings, netOfPin, elementName };
}

// ---------------------------------------------------------------- import

export interface ImportResult {
  doc: Doc;
  warnings: string[];
}

const IMPORT_KINDS: Record<string, PartKind | undefined> = {
  r: 'R',
  c: 'C',
  l: 'L',
  v: 'V',
  i: 'I',
  d: 'D',
  e: 'E',
  g: 'G',
  f: 'F',
  h: 'H',
};

function logicalLines(text: string): string[] {
  const out: string[] = [];
  const lines = text.split(/\r?\n/);
  for (const raw of lines.slice(1)) {
    const line = raw.replace(/;.*$/, '').trim();
    if (line === '' || line.startsWith('*')) continue;
    if (line.startsWith('+') && out.length > 0) out[out.length - 1] += ' ' + line.slice(1).trim();
    else out.push(line);
  }
  return out;
}

/**
 * Reads a SPICE netlist into a schematic. There is no layout in a netlist, so
 * parts are placed on a grid and every pin gets a short stub ending in a net
 * label (or a ground symbol), which keeps the connections without drawing
 * wires between distant parts.
 */
export function importNetlist(text: string): ImportResult {
  const warnings: string[] = [];
  const doc = emptyDoc();
  doc.title = (text.split(/\r?\n/)[0] ?? '').trim() || 'imported';
  const models: string[] = [];
  const directives: string[] = [];
  const parsed: { kind: PartKind; props: Record<string, string>; nets: string[] }[] = [];
  const addPart = (
    kind: PartKind,
    name: string,
    nets: string[],
    props: Record<string, string>,
  ) => parsed.push({ kind, props: { name, ...props }, nets });

  for (const line of logicalLines(text)) {
    const t = line.split(/\s+/);
    const head = (t[0] ?? '').toLowerCase();
    if (head === '.end') break;
    if (head.startsWith('.')) {
      if (head === '.model') models.push(line);
      else if (head === '.subckt' || head === '.ends') warnings.push(`subcircuits are not imported: ${line}`);
      else directives.push(line);
      continue;
    }
    const letter = head[0] ?? '';
    const name = t[0] ?? '';
    const need = (n: number) => t.length >= n;
    switch (letter) {
      case 'r':
      case 'c':
      case 'l': {
        if (!need(4)) { warnings.push(`skipped: ${line}`); break; }
        const props: Record<string, string> = { value: t[3] ?? '' };
        const ic = t.slice(4).find((x) => /^ic=/i.test(x));
        if (ic) props['ic'] = ic.slice(3);
        addPart(IMPORT_KINDS[letter] as PartKind, name, [t[1] ?? '', t[2] ?? ''], props);
        break;
      }
      case 'v':
      case 'i':
        if (!need(4)) { warnings.push(`skipped: ${line}`); break; }
        addPart(IMPORT_KINDS[letter] as PartKind, name, [t[1] ?? '', t[2] ?? ''], { src: t.slice(3).join(' ') });
        break;
      case 'd':
        if (!need(4)) { warnings.push(`skipped: ${line}`); break; }
        addPart('D', name, [t[1] ?? '', t[2] ?? ''], { model: t[3] ?? '' });
        break;
      case 'q': {
        if (!need(5)) { warnings.push(`skipped: ${line}`); break; }
        const model = t[4] ?? '';
        const pnp = new RegExp(`^\\.model\\s+${model}\\s+pnp`, 'im').test(text);
        addPart(pnp ? 'PNP' : 'NPN', name, [t[1] ?? '', t[2] ?? '', t[3] ?? ''], { model });
        break;
      }
      case 'm': {
        if (!need(6)) { warnings.push(`skipped: ${line}`); break; }
        const model = t[5] ?? '';
        const pmos = new RegExp(`^\\.model\\s+${model}\\s+pmos`, 'im').test(text);
        const props: Record<string, string> = { model };
        for (const x of t.slice(6)) {
          const m = /^(w|l)=(.+)$/i.exec(x);
          if (m) props[(m[1] ?? '').toLowerCase()] = m[2] ?? '';
        }
        addPart(pmos ? 'PMOS' : 'NMOS', name, [t[1] ?? '', t[2] ?? '', t[3] ?? '', t[4] ?? ''], props);
        break;
      }
      case 'e':
      case 'g':
        if (!need(6)) { warnings.push(`skipped: ${line}`); break; }
        addPart(IMPORT_KINDS[letter] as PartKind, name, [t[1] ?? '', t[2] ?? '', t[3] ?? '', t[4] ?? ''], { value: t[5] ?? '' });
        break;
      case 'f':
      case 'h':
        if (!need(5)) { warnings.push(`skipped: ${line}`); break; }
        addPart(IMPORT_KINDS[letter] as PartKind, name, [t[1] ?? '', t[2] ?? ''], { ctrl: t[3] ?? '', value: t[4] ?? '' });
        break;
      default:
        warnings.push(`skipped: ${line}`);
    }
  }
  doc.models = models.join('\n');
  doc.directives = directives.join('\n');

  const cols = Math.max(2, Math.ceil(Math.sqrt(parsed.length * 1.5)));
  let nextId = 1;
  const id = (p: string) => `${p}${nextId++}`;
  parsed.forEach((p, i) => {
    const part: Part = {
      id: id('p'),
      kind: p.kind,
      pos: { x: 6 + (i % cols) * 12, y: 6 + Math.floor(i / cols) * 10 },
      rot: 0 as Rotation,
      flip: false,
      props: { ...DEFAULT_PROPS[p.kind], ...p.props },
    };
    doc.parts.push(part);
    PIN_DEFS[p.kind].forEach((pin, k) => {
      const net = (p.nets[k] ?? '0').toLowerCase();
      const o = localToWorldOffset(part, pin.x, pin.y);
      const at = { x: part.pos.x + o.x, y: part.pos.y + o.y };
      const dir =
        Math.abs(pin.x) >= Math.abs(pin.y) && pin.x !== 0
          ? { x: Math.sign(pin.x), y: 0 }
          : { x: 0, y: Math.sign(pin.y) || 1 };
      const end = { x: at.x + dir.x * 2, y: at.y + dir.y * 2 };
      const w: Wire = { id: id('w'), a: at, b: end };
      doc.wires.push(w);
      const isGnd = net === '0' || net === 'gnd';
      doc.parts.push({
        id: id('p'),
        kind: isGnd ? 'GND' : 'LABEL',
        pos: end,
        rot: 0,
        flip: false,
        props: isGnd ? {} : { text: net },
      });
    });
  });
  return { doc, warnings };
}
