// Schematic document model. Coordinates are integer grid units.

export interface Pt {
  x: number;
  y: number;
}

export type PartKind =
  | 'R'
  | 'C'
  | 'L'
  | 'V'
  | 'I'
  | 'D'
  | 'NPN'
  | 'PNP'
  | 'NMOS'
  | 'PMOS'
  | 'E'
  | 'G'
  | 'F'
  | 'H'
  | 'GND'
  | 'PROBE'
  | 'LABEL';

export type Rotation = 0 | 1 | 2 | 3;

export interface Part {
  id: string;
  kind: PartKind;
  pos: Pt;
  /** Quarter turns clockwise. */
  rot: Rotation;
  /** Mirrored left-to-right before rotating. */
  flip: boolean;
  /** `name`, `value`, `model`, `src`, `ctrl`, `w`, `l`, `ic`, `text`. */
  props: Record<string, string>;
}

export interface Wire {
  id: string;
  a: Pt;
  b: Pt;
}

export interface Doc {
  title: string;
  parts: Part[];
  wires: Wire[];
  /** `.model` cards, one per line. */
  models: string;
  /** Analysis and option directives, one per line. */
  directives: string;
}

export type PinRole = string;

export interface PinDef {
  role: PinRole;
  x: number;
  y: number;
}

export function emptyDoc(): Doc {
  return { title: 'untitled', parts: [], wires: [], models: '', directives: '' };
}

export function ptKey(p: Pt): string {
  return `${p.x},${p.y}`;
}

export function samePt(a: Pt, b: Pt): boolean {
  return a.x === b.x && a.y === b.y;
}
