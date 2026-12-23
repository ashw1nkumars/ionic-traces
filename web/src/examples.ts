import { addPart, addWire } from './model/ops';
import type { Doc } from './model/types';
import { emptyDoc } from './model/types';

export interface Example {
  id: string;
  title: string;
  build(): Doc;
}

function divider(): Doc {
  let d = emptyDoc();
  d.title = 'voltage divider';
  d = addPart(d, 'V', { x: 6, y: 10 }).doc;
  d = addPart(d, 'R', { x: 14, y: 4 }).doc;
  d = addPart(d, 'R', { x: 20, y: 10 }, 1).doc;
  d = addPart(d, 'GND', { x: 6, y: 16 }).doc;
  d = addPart(d, 'PROBE', { x: 20, y: 4 }).doc;
  const w = (ax: number, ay: number, bx: number, by: number) => {
    d = addWire(d, { x: ax, y: ay }, { x: bx, y: by });
  };
  w(6, 8, 6, 4);
  w(6, 4, 12, 4);
  w(16, 4, 20, 4);
  w(20, 4, 20, 8);
  w(20, 12, 20, 14);
  w(20, 14, 6, 14);
  w(6, 12, 6, 16);
  return d;
}

export const EXAMPLES: Example[] = [{ id: 'divider', title: 'Voltage divider', build: divider }];
