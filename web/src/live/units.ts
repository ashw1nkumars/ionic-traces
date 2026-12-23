const PREFIXES: [number, string][] = [
  [1e12, 'T'],
  [1e9, 'G'],
  [1e6, 'M'],
  [1e3, 'k'],
  [1, ''],
  [1e-3, 'm'],
  [1e-6, 'u'],
  [1e-9, 'n'],
  [1e-12, 'p'],
  [1e-15, 'f'],
];

/** Engineering notation with three significant digits: `3.30 V`, `2.10 mA`. */
export function si(value: number, unit: string): string {
  if (!Number.isFinite(value)) return `-- ${unit}`;
  const a = Math.abs(value);
  if (a < 1e-18) return `0 ${unit}`;
  for (const [scale, prefix] of PREFIXES) {
    if (a >= scale * 0.9995 || scale === 1e-15) {
      const x = value / scale;
      const digits = Math.abs(x) >= 100 ? 0 : Math.abs(x) >= 10 ? 1 : 2;
      return `${x.toFixed(digits)} ${prefix}${unit}`;
    }
  }
  return `${value.toExponential(2)} ${unit}`;
}

/** Tick positions that are round numbers, at most `count` of them. */
export function niceTicks(min: number, max: number, count: number): number[] {
  if (!(max > min)) return [min];
  const raw = (max - min) / Math.max(1, count);
  const mag = Math.pow(10, Math.floor(Math.log10(raw)));
  const norm = raw / mag;
  const step = (norm <= 1 ? 1 : norm <= 2 ? 2 : norm <= 5 ? 5 : 10) * mag;
  const first = Math.ceil(min / step - 1e-9) * step;
  const out: number[] = [];
  for (let v = first; v <= max + step * 1e-9; v += step) out.push(Math.abs(v) < step * 1e-9 ? 0 : v);
  return out;
}

/** Decade ticks for a log axis. */
export function logTicks(min: number, max: number): number[] {
  const out: number[] = [];
  for (let e = Math.floor(Math.log10(min)); e <= Math.ceil(Math.log10(max)); e++) {
    const v = Math.pow(10, e);
    if (v >= min * 0.999 && v <= max * 1.001) out.push(v);
  }
  return out;
}

/**
 * Simulated seconds per wall second that shows about one cycle per second:
 * the shortest SIN period or PULSE period in the netlist, else a quarter of the
 * `.tran` stop time, else 1 ms per second.
 */
export function suggestScale(netlist: string): number {
  let shortest = Infinity;
  for (const raw of netlist.split('\n')) {
    const line = raw.trim().toLowerCase();
    const sin = /\bsin\s*\(\s*\S+\s+\S+\s+(\S+)/.exec(line);
    if (sin !== null) {
      const f = parseSpice(sin[1] as string);
      if (f !== null && f > 0) shortest = Math.min(shortest, 1 / f);
    }
    const pulse = /\bpulse\s*\(([^)]*)\)/.exec(line);
    if (pulse !== null) {
      const parts = (pulse[1] as string).trim().split(/\s+/);
      const per = parts[6] === undefined ? null : parseSpice(parts[6]);
      if (per !== null && per > 0) shortest = Math.min(shortest, per);
    }
  }
  if (Number.isFinite(shortest)) return Math.max(1e-12, Math.min(1, shortest));
  // Only DC sources: fit the run asked for by `.tran` into about four seconds.
  const tran = /^\s*\.tran\s+\S+\s+(\S+)/im.exec(netlist);
  const stop = tran === null ? null : parseSpice(tran[1] as string);
  return stop !== null && stop > 0 ? Math.max(1e-12, Math.min(1, stop / 4)) : 1e-3;
}

export function parseSpice(text: string): number | null {
  const m = /^([+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?)(meg|mil|[tgkmunpf])?/i.exec(text.trim());
  if (m === null) return null;
  const base = parseFloat(m[1] as string);
  const suffix = (m[2] ?? '').toLowerCase();
  const scale: Record<string, number> = { t: 1e12, g: 1e9, meg: 1e6, k: 1e3, m: 1e-3, u: 1e-6, n: 1e-9, p: 1e-12, f: 1e-15, mil: 25.4e-6 };
  return base * (scale[suffix] ?? 1);
}
