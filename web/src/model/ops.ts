import { DEFAULT_MODELS, DEFAULT_PROPS, PART_LETTER, hasModel } from './defaults';
import { localToWorldOffset, worldPins } from './geometry';
import type { Doc, Part, PartKind, Pt, Rotation, Wire } from './types';
import { ptKey, samePt } from './types';

export interface Selection {
  parts: string[];
  wires: string[];
}

export const NO_SELECTION: Selection = { parts: [], wires: [] };

let counter = 0;
export function freshId(prefix: string): string {
  counter += 1;
  return `${prefix}${Date.now().toString(36)}${counter.toString(36)}`;
}

/** Next unused element name for a part kind, such as `R3`. */
export function nextName(doc: Doc, kind: PartKind): string {
  const letter = PART_LETTER[kind];
  if (letter === '' || kind === 'PROBE') return '';
  const used = new Set(doc.parts.map((p) => (p.props['name'] ?? '').toLowerCase()));
  for (let n = 1; ; n++) {
    if (!used.has(`${letter}${n}`.toLowerCase())) return `${letter}${n}`;
  }
}

export function addPart(
  doc: Doc,
  kind: PartKind,
  pos: Pt,
  rot: Rotation = 0,
  flip = false,
): { doc: Doc; id: string } {
  const props: Record<string, string> = { ...DEFAULT_PROPS[kind] };
  const name = nextName(doc, kind);
  if (name !== '') props['name'] = name;
  if (kind === 'PROBE') props['name'] = nextProbeName(doc);
  const part: Part = { id: freshId('p'), kind, pos, rot, flip, props };
  let models = doc.models;
  const model = props['model'];
  if (model !== undefined && !hasModel(models, model)) {
    const card = DEFAULT_MODELS[model];
    if (card !== undefined) models = models.trim() === '' ? card : `${models.trimEnd()}\n${card}`;
  }
  return { doc: { ...doc, parts: [...doc.parts, part], models }, id: part.id };
}

function nextProbeName(doc: Doc): string {
  const used = new Set(doc.parts.filter((p) => p.kind === 'PROBE').map((p) => p.props['name']));
  for (let n = 1; ; n++) if (!used.has(`P${n}`)) return `P${n}`;
}

export function updateProps(doc: Doc, id: string, props: Record<string, string>): Doc {
  return {
    ...doc,
    parts: doc.parts.map((p) => (p.id === id ? { ...p, props: { ...p.props, ...props } } : p)),
  };
}

/** Splits a diagonal into a horizontal then a vertical segment. */
export function orthogonal(a: Pt, b: Pt, horizontalFirst = true): [Pt, Pt][] {
  if (samePt(a, b)) return [];
  if (a.x === b.x || a.y === b.y) return [[a, b]];
  const corner = horizontalFirst ? { x: b.x, y: a.y } : { x: a.x, y: b.y };
  return [
    [a, corner],
    [corner, b],
  ];
}

export function addWire(doc: Doc, a: Pt, b: Pt, horizontalFirst = true): Doc {
  const segs = orthogonal(a, b, horizontalFirst);
  const have = new Set(doc.wires.map((w) => segKey(w.a, w.b)));
  const wires = [...doc.wires];
  for (const [p, q] of segs) {
    if (have.has(segKey(p, q))) continue;
    wires.push({ id: freshId('w'), a: p, b: q });
  }
  return { ...doc, wires };
}

function segKey(a: Pt, b: Pt): string {
  const [p, q] = ptKey(a) < ptKey(b) ? [a, b] : [b, a];
  return `${ptKey(p)}-${ptKey(q)}`;
}

function shifted(p: Pt, dx: number, dy: number): Pt {
  return { x: p.x + dx, y: p.y + dy };
}

/**
 * Moves wire endpoints from old pin positions to new ones. A wire that would
 * turn diagonal gets an elbow so it stays orthogonal.
 */
function rubberBand(wires: Wire[], moves: [Pt, Pt][], skip: Set<string>): Wire[] {
  const target = new Map<string, Pt>();
  for (const [from, to] of moves) target.set(ptKey(from), to);
  const out: Wire[] = [];
  for (const w of wires) {
    if (skip.has(w.id)) {
      out.push(w);
      continue;
    }
    const ta = target.get(ptKey(w.a));
    const tb = target.get(ptKey(w.b));
    if (ta === undefined && tb === undefined) {
      out.push(w);
      continue;
    }
    const a = ta ?? w.a;
    const b = tb ?? w.b;
    const horizontal = w.a.y === w.b.y;
    // Keep the end that did not move straight, bend near the end that moved.
    const segs = orthogonal(a, b, ta === undefined ? !horizontal : horizontal);
    segs.forEach(([p, q], i) => {
      out.push({ id: i === 0 ? w.id : freshId('w'), a: p, b: q });
    });
  }
  return out;
}

export function moveSelection(doc: Doc, sel: Selection, dx: number, dy: number): Doc {
  if (dx === 0 && dy === 0) return doc;
  const moving = new Set(sel.parts);
  const movingWires = new Set(sel.wires);
  const moves: [Pt, Pt][] = [];
  const parts = doc.parts.map((p) => {
    if (!moving.has(p.id)) return p;
    for (const wp of worldPins(p)) moves.push([{ x: wp.x, y: wp.y }, shifted(wp, dx, dy)]);
    return { ...p, pos: shifted(p.pos, dx, dy) };
  });
  const wires = doc.wires.map((w) =>
    movingWires.has(w.id) ? { ...w, a: shifted(w.a, dx, dy), b: shifted(w.b, dx, dy) } : w,
  );
  return { ...doc, parts, wires: rubberBand(wires, moves, movingWires) };
}

/** Replaces a part with a transformed copy and drags attached wires along. */
function transformPart(doc: Doc, id: string, change: (p: Part) => Part): Doc {
  const old = doc.parts.find((p) => p.id === id);
  if (old === undefined) return doc;
  const next = change(old);
  const before = worldPins(old);
  const after = worldPins(next);
  const moves: [Pt, Pt][] = before.map((b, i) => [
    { x: b.x, y: b.y },
    { x: after[i]?.x ?? b.x, y: after[i]?.y ?? b.y },
  ]);
  return {
    ...doc,
    parts: doc.parts.map((p) => (p.id === id ? next : p)),
    wires: rubberBand(doc.wires, moves, new Set()),
  };
}

export function rotatePart(doc: Doc, id: string): Doc {
  return transformPart(doc, id, (p) => ({ ...p, rot: ((p.rot + 1) % 4) as Rotation }));
}

export function flipPart(doc: Doc, id: string): Doc {
  return transformPart(doc, id, (p) => ({ ...p, flip: !p.flip }));
}

export function deleteSelection(doc: Doc, sel: Selection): Doc {
  const parts = new Set(sel.parts);
  const wires = new Set(sel.wires);
  return {
    ...doc,
    parts: doc.parts.filter((p) => !parts.has(p.id)),
    wires: doc.wires.filter((w) => !wires.has(w.id)),
  };
}

/** Pin position the part would have at `pos`, used for snapping while placing. */
export function pinAt(part: Part, index: number): Pt {
  const pin = worldPins(part)[index];
  return pin === undefined ? part.pos : { x: pin.x, y: pin.y };
}

export function partOffset(part: Pick<Part, 'rot' | 'flip'>, x: number, y: number): Pt {
  return localToWorldOffset(part, x, y);
}
