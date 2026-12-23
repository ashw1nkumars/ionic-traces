import { worldPins } from './geometry';
import type { Doc, Part, Pt, Wire } from './types';
import { ptKey } from './types';

class UnionFind {
  private parent = new Map<string, string>();

  add(k: string): void {
    if (!this.parent.has(k)) this.parent.set(k, k);
  }

  find(k: string): string {
    this.add(k);
    let root = k;
    for (;;) {
      const p = this.parent.get(root);
      if (p === undefined || p === root) break;
      root = p;
    }
    // Path compression.
    let cur = k;
    while (cur !== root) {
      const next = this.parent.get(cur) ?? root;
      this.parent.set(cur, root);
      cur = next;
    }
    return root;
  }

  union(a: string, b: string): void {
    const ra = this.find(a);
    const rb = this.find(b);
    if (ra !== rb) this.parent.set(ra, rb);
  }
}

export interface PinRef {
  part: Part;
  index: number;
  role: string;
  pt: Pt;
}

export interface Extraction {
  /** Net index of every pin, keyed `partId:pinIndex`. */
  netOfPin: Map<string, number>;
  /** Net name by index. Ground is `0`. */
  netNames: string[];
  /** Pin count and wire-endpoint count per net, to spot unconnected pins. */
  pinCount: number[];
  warnings: string[];
}

export function pinKey(partId: string, index: number): string {
  return `${partId}:${index}`;
}

/** True when `p` lies on the closed axis-aligned segment `w`. */
export function onSegment(p: Pt, w: Wire): boolean {
  if (w.a.x === w.b.x) {
    return p.x === w.a.x && p.y >= Math.min(w.a.y, w.b.y) && p.y <= Math.max(w.a.y, w.b.y);
  }
  if (w.a.y === w.b.y) {
    return p.y === w.a.y && p.x >= Math.min(w.a.x, w.b.x) && p.x <= Math.max(w.a.x, w.b.x);
  }
  return false;
}

/**
 * Finds the nets of a schematic.
 *
 * Connection points are wire endpoints and part pins. A wire joins every
 * connection point that lies on it, so a pin or endpoint on the middle of a
 * wire connects (a T junction) while two wires that merely cross do not.
 * Ground symbols join net `0`; labels with the same text join one net.
 */
export function extract(doc: Doc): Extraction {
  const uf = new UnionFind();
  const warnings: string[] = [];
  const pins: PinRef[] = [];
  for (const part of doc.parts) {
    for (const wp of worldPins(part)) {
      pins.push({ part, index: wp.index, role: wp.role, pt: { x: wp.x, y: wp.y } });
    }
  }

  const points = new Map<string, Pt>();
  const note = (p: Pt) => {
    points.set(ptKey(p), p);
    uf.add(ptKey(p));
  };
  for (const w of doc.wires) {
    note(w.a);
    note(w.b);
  }
  for (const p of pins) note(p.pt);

  for (const w of doc.wires) {
    uf.union(ptKey(w.a), ptKey(w.b));
    for (const p of points.values()) {
      if (onSegment(p, w)) uf.union(ptKey(p), ptKey(w.a));
    }
  }

  // Ground symbols all share one node; labels share by name.
  const groundKey = '#ground';
  uf.add(groundKey);
  const labelNode = new Map<string, string>();
  for (const p of pins) {
    if (p.part.kind === 'GND') uf.union(ptKey(p.pt), groundKey);
    if (p.part.kind === 'LABEL') {
      const text = (p.part.props['text'] ?? '').trim().toLowerCase();
      if (text === '') {
        warnings.push('a net label has no text');
        continue;
      }
      if (text === '0' || text === 'gnd') {
        uf.union(ptKey(p.pt), groundKey);
        continue;
      }
      const k = `#label:${text}`;
      uf.add(k);
      uf.union(ptKey(p.pt), k);
      labelNode.set(k, text);
    }
  }

  // Number the nets in order of first appearance on a real pin.
  const netIndex = new Map<string, number>();
  const netNames: string[] = [];
  const pinCount: number[] = [];
  const nameOfRoot = new Map<string, string>();
  nameOfRoot.set(uf.find(groundKey), '0');
  const labelsSeen = new Map<string, string[]>();
  for (const [k, text] of labelNode) {
    const root = uf.find(k);
    const list = labelsSeen.get(root) ?? [];
    if (!list.includes(text)) list.push(text);
    labelsSeen.set(root, list);
  }
  for (const [root, names] of labelsSeen) {
    if (nameOfRoot.get(root) === '0') continue;
    const sorted = [...names].sort();
    nameOfRoot.set(root, sorted[0] ?? 'net');
    if (sorted.length > 1) {
      warnings.push(`labels ${sorted.join(', ')} name the same net; using ${sorted[0]}`);
    }
  }
  const used = new Set<string>(['0']);
  for (const n of nameOfRoot.values()) used.add(n);
  let auto = 0;
  const netOfPin = new Map<string, number>();
  for (const p of pins) {
    const root = uf.find(ptKey(p.pt));
    let idx = netIndex.get(root);
    if (idx === undefined) {
      idx = netNames.length;
      netIndex.set(root, idx);
      let name = nameOfRoot.get(root);
      if (name === undefined) {
        do {
          auto += 1;
          name = `n${auto}`;
        } while (used.has(name));
        used.add(name);
      }
      netNames.push(name);
      pinCount.push(0);
    }
    netOfPin.set(pinKey(p.part.id, p.index), idx);
    if (p.part.kind !== 'GND' && p.part.kind !== 'LABEL' && p.part.kind !== 'PROBE') {
      pinCount[idx] = (pinCount[idx] ?? 0) + 1;
    }
  }
  if (!pins.some((p) => p.part.kind === 'GND' || (p.part.kind === 'LABEL' && isGroundText(p.part)))) {
    warnings.push('no ground: add a ground symbol so the circuit has a reference node');
  }
  return { netOfPin, netNames, pinCount, warnings };
}

function isGroundText(p: Part): boolean {
  const t = (p.props['text'] ?? '').trim().toLowerCase();
  return t === '0' || t === 'gnd';
}
