import type { Part, PartKind, PinDef, Pt, Rotation } from './types';

/** Pins in local coordinates, in SPICE node order for the element. */
export const PIN_DEFS: Record<PartKind, PinDef[]> = {
  R: [
    { role: 'a', x: -2, y: 0 },
    { role: 'b', x: 2, y: 0 },
  ],
  C: [
    { role: 'a', x: -2, y: 0 },
    { role: 'b', x: 2, y: 0 },
  ],
  L: [
    { role: 'a', x: -2, y: 0 },
    { role: 'b', x: 2, y: 0 },
  ],
  V: [
    { role: 'p', x: 0, y: -2 },
    { role: 'n', x: 0, y: 2 },
  ],
  I: [
    { role: 'p', x: 0, y: -2 },
    { role: 'n', x: 0, y: 2 },
  ],
  D: [
    { role: 'anode', x: -2, y: 0 },
    { role: 'cathode', x: 2, y: 0 },
  ],
  NPN: [
    { role: 'c', x: 2, y: -2 },
    { role: 'b', x: -2, y: 0 },
    { role: 'e', x: 2, y: 2 },
  ],
  PNP: [
    { role: 'c', x: 2, y: 2 },
    { role: 'b', x: -2, y: 0 },
    { role: 'e', x: 2, y: -2 },
  ],
  NMOS: [
    { role: 'd', x: 2, y: -2 },
    { role: 'g', x: -2, y: 0 },
    { role: 's', x: 2, y: 2 },
    { role: 'b', x: 2, y: 0 },
  ],
  PMOS: [
    { role: 'd', x: 2, y: 2 },
    { role: 'g', x: -2, y: 0 },
    { role: 's', x: 2, y: -2 },
    { role: 'b', x: 2, y: 0 },
  ],
  E: [
    { role: 'p', x: 2, y: -1 },
    { role: 'n', x: 2, y: 1 },
    { role: 'cp', x: -2, y: -1 },
    { role: 'cn', x: -2, y: 1 },
  ],
  G: [
    { role: 'p', x: 2, y: -1 },
    { role: 'n', x: 2, y: 1 },
    { role: 'cp', x: -2, y: -1 },
    { role: 'cn', x: -2, y: 1 },
  ],
  F: [
    { role: 'p', x: 0, y: -2 },
    { role: 'n', x: 0, y: 2 },
  ],
  H: [
    { role: 'p', x: 0, y: -2 },
    { role: 'n', x: 0, y: 2 },
  ],
  GND: [{ role: 'g', x: 0, y: 0 }],
  PROBE: [{ role: 'p', x: 0, y: 0 }],
  LABEL: [{ role: 'l', x: 0, y: 0 }],
};

/** Rotates a local offset by `rot` quarter turns clockwise (y points down). */
export function rotate(x: number, y: number, rot: Rotation): Pt {
  switch (rot) {
    case 0:
      return { x, y };
    case 1:
      return { x: -y, y: x };
    case 2:
      return { x: -x, y: -y };
    default:
      return { x: y, y: -x };
  }
}

/** Offset of a local point from the part origin after flip and rotation. */
export function localToWorldOffset(part: Pick<Part, 'rot' | 'flip'>, x: number, y: number): Pt {
  const r = rotate(part.flip ? -x : x, y, part.rot);
  // Avoid -0 so keys and equality behave.
  return { x: r.x + 0, y: r.y + 0 };
}

export interface WorldPin {
  role: string;
  index: number;
  x: number;
  y: number;
}

export function worldPins(part: Part): WorldPin[] {
  return PIN_DEFS[part.kind].map((p, index) => {
    const o = localToWorldOffset(part, p.x, p.y);
    return { role: p.role, index, x: part.pos.x + o.x, y: part.pos.y + o.y };
  });
}

/** Bounding box of a part's pins and body, in world grid units. */
export function partBounds(part: Part): { x0: number; y0: number; x1: number; y1: number } {
  const half = part.kind === 'GND' || part.kind === 'PROBE' || part.kind === 'LABEL' ? 1 : 2;
  const pts = [
    localToWorldOffset(part, -half, -half),
    localToWorldOffset(part, half, half),
  ];
  const xs = pts.map((p) => part.pos.x + p.x);
  const ys = pts.map((p) => part.pos.y + p.y);
  return {
    x0: Math.min(...xs),
    y0: Math.min(...ys),
    x1: Math.max(...xs),
    y1: Math.max(...ys),
  };
}
