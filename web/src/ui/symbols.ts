import type { PartKind } from '../model/types';

/** Symbol outlines as SVG path data in grid units around the part origin. */
export interface Symbol {
  paths: string[];
  circles: { cx: number; cy: number; r: number }[];
  /** Hit box in local coordinates: centre and half sizes. */
  hit: { cx: number; cy: number; hx: number; hy: number };
  /** Short text drawn inside the body, if any. */
  tag?: string;
}

const ZIGZAG = 'M-2 0H-1.2L-0.9 -0.6L-0.3 0.6L0.3 -0.6L0.9 0.6L1.2 0H2';
const COIL = 'M-2 0H-1.5a0.375 0.375 0 0 1 0.75 0a0.375 0.375 0 0 1 0.75 0a0.375 0.375 0 0 1 0.75 0a0.375 0.375 0 0 1 0.75 0H2';

export const SYMBOLS: Record<PartKind, Symbol> = {
  R: { paths: [ZIGZAG], circles: [], hit: { cx: 0, cy: 0, hx: 2, hy: 0.9 } },
  C: {
    paths: ['M-2 0H-0.3M-0.3 -1V1M0.3 -1V1M0.3 0H2'],
    circles: [],
    hit: { cx: 0, cy: 0, hx: 2, hy: 1.1 },
  },
  L: { paths: [COIL], circles: [], hit: { cx: 0, cy: 0, hx: 2, hy: 0.9 } },
  V: {
    paths: ['M0 -2V-1M0 1V2', 'M-0.25 -0.5H0.25M0 -0.75V-0.25', 'M-0.25 0.5H0.25'],
    circles: [{ cx: 0, cy: 0, r: 1 }],
    hit: { cx: 0, cy: 0, hx: 1.1, hy: 2 },
  },
  I: {
    paths: ['M0 -2V-1M0 1V2', 'M0 -0.6V0.6M-0.3 0.2L0 0.6L0.3 0.2'],
    circles: [{ cx: 0, cy: 0, r: 1 }],
    hit: { cx: 0, cy: 0, hx: 1.1, hy: 2 },
  },
  D: {
    paths: ['M-2 0H-0.7M0.7 0H2', 'M-0.7 -0.8V0.8L0.7 0Z', 'M0.7 -0.8V0.8'],
    circles: [],
    hit: { cx: 0, cy: 0, hx: 2, hy: 1 },
  },
  NPN: {
    paths: [
      'M-2 0H-0.6M-0.6 -1V1',
      'M-0.6 -0.4L2 -1.4V-2',
      'M-0.6 0.4L2 1.4V2',
      'M1.203 1.311L1.6 1.25L1.346 0.939',
    ],
    circles: [],
    hit: { cx: 0.2, cy: 0, hx: 2, hy: 2 },
  },
  PNP: {
    paths: [
      'M-2 0H-0.6M-0.6 -1V1',
      'M-0.6 -0.4L2 -1.4V-2',
      'M-0.6 0.4L2 1.4V2',
      'M0.504 -1.038L0.25 -0.727L0.647 -0.666',
    ],
    circles: [],
    hit: { cx: 0.2, cy: 0, hx: 2, hy: 2 },
  },
  NMOS: {
    paths: [
      'M-2 0H-0.8M-0.8 -0.9V0.9',
      'M-0.4 -1.1V-0.6M-0.4 -0.3V0.3M-0.4 0.6V1.1',
      'M-0.4 -0.85H2V-2',
      'M-0.4 0.85H2V2',
      'M-0.4 0H2',
      'M0.3 -0.25L-0.1 0L0.3 0.25',
    ],
    circles: [],
    hit: { cx: 0.2, cy: 0, hx: 2, hy: 2 },
  },
  PMOS: {
    paths: [
      'M-2 0H-1.4M-0.8 -0.9V0.9',
      'M-0.4 -1.1V-0.6M-0.4 -0.3V0.3M-0.4 0.6V1.1',
      'M-0.4 -0.85H2V-2',
      'M-0.4 0.85H2V2',
      'M-0.4 0H2',
      'M-0.1 -0.25L0.3 0L-0.1 0.25',
    ],
    circles: [{ cx: -1.1, cy: 0, r: 0.3 }],
    hit: { cx: 0.2, cy: 0, hx: 2, hy: 2 },
  },
  E: {
    paths: [
      'M-2 -1H-1.2M-2 1H-1.2M1.2 -1H2M1.2 1H2',
      'M-1.2 -1.6H1.2V1.6H-1.2Z',
      'M0.45 -1H0.95M0.7 -1.25V-0.75M0.45 1H0.95',
      'M-0.95 -1H-0.45M-0.7 -1.25V-0.75M-0.95 1H-0.45',
    ],
    circles: [],
    hit: { cx: 0, cy: 0, hx: 2, hy: 1.7 },
    tag: 'E',
  },
  G: {
    paths: [
      'M-2 -1H-1.2M-2 1H-1.2M1.2 -1H2M1.2 1H2',
      'M-1.2 -1.6H1.2V1.6H-1.2Z',
      'M0.45 -1H0.95M0.7 -1.25V-0.75M0.45 1H0.95',
      'M-0.95 -1H-0.45M-0.7 -1.25V-0.75M-0.95 1H-0.45',
    ],
    circles: [],
    hit: { cx: 0, cy: 0, hx: 2, hy: 1.7 },
    tag: 'G',
  },
  F: {
    paths: ['M0 -2V-1.2M0 1.2V2', 'M0 -1.2L1.2 0L0 1.2L-1.2 0Z', 'M0 -0.5V0.5M-0.25 0.1L0 0.5L0.25 0.1'],
    circles: [],
    hit: { cx: 0, cy: 0, hx: 1.3, hy: 2 },
  },
  H: {
    paths: ['M0 -2V-1.2M0 1.2V2', 'M0 -1.2L1.2 0L0 1.2L-1.2 0Z', 'M-0.35 -0.25V0.25M0.35 -0.25V0.25M-0.35 0H0.35'],
    circles: [],
    hit: { cx: 0, cy: 0, hx: 1.3, hy: 2 },
  },
  GND: {
    paths: ['M0 0V0.6M-0.8 0.6H0.8M-0.5 0.95H0.5M-0.2 1.3H0.2'],
    circles: [],
    hit: { cx: 0, cy: 0.6, hx: 0.9, hy: 0.9 },
  },
  PROBE: {
    paths: ['M0 0V-1.4M0 -1.4H1.1L0.8 -1.05L1.1 -0.7H0'],
    circles: [{ cx: 0, cy: 0, r: 0.18 }],
    hit: { cx: 0.5, cy: -0.7, hx: 0.8, hy: 0.9 },
  },
  LABEL: {
    paths: ['M0 0H0.5'],
    circles: [{ cx: 0, cy: 0, r: 0.14 }],
    hit: { cx: 1.2, cy: 0, hx: 1.3, hy: 0.5 },
  },
};

const SVG_NS = 'http://www.w3.org/2000/svg';

/** The three one-pin symbols are small on the canvas, so the palette draws larger ones. */
const ICON_OVERRIDE: Partial<Record<PartKind, Pick<Symbol, 'paths' | 'circles'>>> = {
  GND: { paths: ['M0 -1.6V-0.2M-1.3 -0.2H1.3M-0.8 0.5H0.8M-0.3 1.2H0.3'], circles: [] },
  PROBE: { paths: ['M-0.9 1.7V-1.7M-0.9 -1.7H1.7L1.1 -0.8L1.7 0.1H-0.9'], circles: [] },
  LABEL: { paths: ['M-1.7 -0.8H0.8L1.8 0L0.8 0.8H-1.7Z'], circles: [] },
};

/** Inline 20 px icon with a 1.5 px stroke for the palette. */
export function iconSvg(kind: PartKind): SVGSVGElement {
  const sym = ICON_OVERRIDE[kind] ?? SYMBOLS[kind];
  const svg = document.createElementNS(SVG_NS, 'svg');
  svg.setAttribute('viewBox', '-2.6 -2.6 5.2 5.2');
  svg.setAttribute('width', '20');
  svg.setAttribute('height', '20');
  svg.setAttribute('aria-hidden', 'true');
  svg.setAttribute('fill', 'none');
  svg.setAttribute('stroke', 'currentColor');
  svg.setAttribute('stroke-width', '1.5');
  svg.setAttribute('stroke-linecap', 'round');
  svg.setAttribute('stroke-linejoin', 'round');
  const g = document.createElementNS(SVG_NS, 'g');
  for (const d of sym.paths) {
    const path = document.createElementNS(SVG_NS, 'path');
    path.setAttribute('d', d);
    path.setAttribute('vector-effect', 'non-scaling-stroke');
    g.appendChild(path);
  }
  for (const c of sym.circles) {
    const circle = document.createElementNS(SVG_NS, 'circle');
    circle.setAttribute('cx', String(c.cx));
    circle.setAttribute('cy', String(c.cy));
    circle.setAttribute('r', String(c.r));
    circle.setAttribute('vector-effect', 'non-scaling-stroke');
    g.appendChild(circle);
  }
  svg.appendChild(g);
  return svg;
}
