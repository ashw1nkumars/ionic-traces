import { importNetlist } from './netlist';
import type { Doc, Part, Wire } from './types';
import { emptyDoc } from './types';

export interface Loaded {
  doc: Doc;
  warnings: string[];
}

function isPt(v: unknown): boolean {
  if (typeof v !== 'object' || v === null) return false;
  const o = v as Record<string, unknown>;
  return Number.isInteger(o['x']) && Number.isInteger(o['y']);
}

/** Checks the shape of a saved schematic; returns null when it is not one. */
export function parseSchematic(text: string): Doc | null {
  let raw: unknown;
  try {
    raw = JSON.parse(text);
  } catch {
    return null;
  }
  if (typeof raw !== 'object' || raw === null) return null;
  const o = raw as Record<string, unknown>;
  if (!Array.isArray(o['parts']) || !Array.isArray(o['wires'])) return null;
  const doc = emptyDoc();
  doc.title = typeof o['title'] === 'string' ? o['title'] : 'untitled';
  doc.models = typeof o['models'] === 'string' ? o['models'] : '';
  doc.directives = typeof o['directives'] === 'string' ? o['directives'] : '';
  for (const p of o['parts'] as unknown[]) {
    const q = p as Partial<Part>;
    if (typeof q.id !== 'string' || typeof q.kind !== 'string' || !isPt(q.pos) || typeof q.props !== 'object') {
      return null;
    }
    doc.parts.push({
      id: q.id,
      kind: q.kind,
      pos: q.pos as Part['pos'],
      rot: (((q.rot ?? 0) % 4) + 4) % 4 as Part['rot'],
      flip: q.flip === true,
      props: { ...(q.props as Record<string, string>) },
    });
  }
  for (const w of o['wires'] as unknown[]) {
    const q = w as Partial<Wire>;
    if (typeof q.id !== 'string' || !isPt(q.a) || !isPt(q.b)) return null;
    doc.wires.push({ id: q.id, a: q.a as Wire['a'], b: q.b as Wire['b'] });
  }
  return doc;
}

/** Reads either a saved schematic (JSON) or a SPICE netlist. */
export function loadText(text: string): Loaded {
  const trimmed = text.trimStart();
  if (trimmed.startsWith('{')) {
    const doc = parseSchematic(text);
    if (doc === null) return { doc: emptyDoc(), warnings: ['this JSON is not a schematic file'] };
    return { doc, warnings: [] };
  }
  return importNetlist(text);
}

export function saveSchematic(doc: Doc): string {
  return JSON.stringify(doc, null, 1) + '\n';
}
