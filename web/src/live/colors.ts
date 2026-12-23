import type { Theme } from '../ui/theme';

function parseHex(c: string): [number, number, number] {
  const m = /^#([0-9a-f]{6})$/i.exec(c.trim());
  if (m === null) return [128, 128, 128];
  const n = parseInt(m[1] as string, 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

export function mix(a: string, b: string, t: number): string {
  const [r1, g1, b1] = parseHex(a);
  const [r2, g2, b2] = parseHex(b);
  const k = Math.max(0, Math.min(1, t));
  const ch = (x: number, y: number) => Math.round(x + (y - x) * k);
  return `rgb(${ch(r1, r2)}, ${ch(g1, g2)}, ${ch(b1, b2)})`;
}

/**
 * Diverging scale: steel blue below zero, neutral gray at zero, the accent
 * yellow above. `span` is the voltage at full saturation.
 */
export function voltageColor(v: number, span: number, theme: Pick<Theme, 'voltNeg' | 'voltZero' | 'voltPos'>): string {
  if (!(span > 0)) return theme.voltZero;
  const t = Math.max(-1, Math.min(1, v / span));
  // A square-root ease keeps small voltages visibly off gray.
  const k = Math.sqrt(Math.abs(t));
  return t >= 0 ? mix(theme.voltZero, theme.voltPos, k) : mix(theme.voltZero, theme.voltNeg, k);
}

/** Dot speed in pixels per second from a current in amps: logarithmic, 0 below 1 nA. */
export function dotSpeed(amps: number): number {
  const a = Math.abs(amps);
  if (!(a > 1e-9)) return 0;
  const decades = Math.min(9, Math.log10(a) + 9);
  return Math.sign(amps) * (10 + 16 * decades);
}
