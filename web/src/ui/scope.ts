import { niceTicks } from '../live/units';
import { si } from '../live/units';
import { readTheme, type Theme } from './theme';

export interface ScopeTrace {
  label: string;
  /** Column of the samples this trace plots. */
  t: number[];
  v: number[];
}

const MAX_SAMPLES = 12000;

/** Line styles so traces are told apart without color: solid, solid thin, dashed, dotted. */
const DASH: number[][] = [[], [], [7, 4], [2, 4]];

/** Rolling oscilloscope for up to four probes. */
export class Scope {
  private theme: Theme;
  private font: string;
  private t: number[] = [];
  private v: number[][] = [];
  names: string[] = [];
  /** Visible span of simulated time. */
  window = 1e-3;
  private raf = 0;
  private dpr = 1;
  private width = 0;
  private height = 0;
  private readonly ctx: CanvasRenderingContext2D;

  constructor(private readonly canvas: HTMLCanvasElement) {
    const ctx = canvas.getContext('2d');
    if (ctx === null) throw new Error('canvas 2D is not available');
    this.ctx = ctx;
    this.theme = readTheme();
    this.font = getComputedStyle(document.documentElement).getPropertyValue('--font-mono').trim();
    new ResizeObserver(() => this.resize()).observe(canvas);
    this.resize();
  }

  setProbes(names: string[]): void {
    this.names = names.slice(0, 4);
    this.clear();
  }

  clear(): void {
    this.t = [];
    this.v = this.names.map(() => []);
    this.render();
  }

  push(times: Float64Array, values: Float64Array[]): void {
    for (let k = 0; k < times.length; k++) this.t.push(times[k] as number);
    values.forEach((arr, j) => {
      const col = this.v[j];
      if (col === undefined) return;
      for (let k = 0; k < arr.length; k++) col.push(arr[k] as number);
    });
    const extra = this.t.length - MAX_SAMPLES;
    if (extra > 0) {
      this.t.splice(0, extra);
      for (const col of this.v) col.splice(0, extra);
    }
    this.render();
  }

  /**
   * Period of the first probe from rising crossings of its mid level, or null
   * when it is not periodic (fewer than three clean cycles buffered).
   */
  period(): number | null {
    const col = this.v[0];
    if (col === undefined || col.length < 64) return null;
    let lo = Infinity;
    let hi = -Infinity;
    for (const x of col) {
      if (x < lo) lo = x;
      if (x > hi) hi = x;
    }
    if (hi - lo < 1e-3) return null;
    const high = lo + 0.7 * (hi - lo);
    const low = lo + 0.3 * (hi - lo);
    let armed = col[0] !== undefined && col[0] < high;
    const marks: number[] = [];
    for (let k = 1; k < col.length; k++) {
      const x = col[k] as number;
      if (armed && x >= high) {
        marks.push(this.t[k] as number);
        armed = false;
      } else if (!armed && x <= low) armed = true;
    }
    if (marks.length < 4) return null;
    return ((marks[marks.length - 1] as number) - (marks[0] as number)) / (marks.length - 1);
  }

  /** Latest value of each probe, for the legend. */
  latest(): number[] {
    return this.v.map((c) => c[c.length - 1] ?? 0);
  }

  private resize(): void {
    const r = this.canvas.getBoundingClientRect();
    this.dpr = Math.min(window.devicePixelRatio || 1, 2);
    this.width = Math.max(1, Math.round(r.width));
    this.height = Math.max(1, Math.round(r.height));
    this.canvas.width = Math.round(this.width * this.dpr);
    this.canvas.height = Math.round(this.height * this.dpr);
    this.render();
  }

  refreshTheme(): void {
    this.theme = readTheme();
    this.render();
  }

  render(): void {
    if (this.raf !== 0) return;
    this.raf = requestAnimationFrame(() => {
      this.raf = 0;
      this.draw();
    });
  }

  private traceColor(i: number): string {
    const t = this.theme;
    return [t.accent, t.text, t.voltNeg, t.textDim][i] ?? t.text;
  }

  private draw(): void {
    const { ctx, theme: th } = this;
    const W = this.width;
    const H = this.height;
    ctx.setTransform(this.dpr, 0, 0, this.dpr, 0, 0);
    ctx.fillStyle = th.bg;
    ctx.fillRect(0, 0, W, H);
    const padL = 64;
    const padR = 16;
    const padT = 10;
    const padB = 24;
    const pw = W - padL - padR;
    const ph = H - padT - padB;
    if (pw < 40 || ph < 30) return;
    const tEnd = this.t[this.t.length - 1] ?? 0;
    // Fill from the left until a full window has been drawn, then scroll.
    const tStart = tEnd < this.window ? 0 : tEnd - this.window;
    // Range of the visible samples.
    let lo = Infinity;
    let hi = -Infinity;
    this.v.forEach((col) => {
      for (let k = 0; k < col.length; k++) {
        if ((this.t[k] as number) < tStart) continue;
        const x = col[k] as number;
        if (x < lo) lo = x;
        if (x > hi) hi = x;
      }
    });
    if (!(hi >= lo)) {
      lo = -1;
      hi = 1;
    }
    if (hi - lo < 1e-9) {
      lo -= 0.5;
      hi += 0.5;
    }
    const margin = (hi - lo) * 0.08;
    lo -= margin;
    hi += margin;
    const X = (t: number) => padL + ((t - tStart) / this.window) * pw;
    const Y = (v: number) => padT + (1 - (v - lo) / (hi - lo)) * ph;

    ctx.font = `11px ${this.font}`;
    ctx.textBaseline = 'middle';
    ctx.lineWidth = 1;
    // Horizontal grid and value labels.
    const yTicks = niceTicks(lo, hi, 4);
    ctx.textAlign = 'right';
    for (const v of yTicks) {
      const y = Math.round(Y(v)) + 0.5;
      ctx.strokeStyle = th.grid;
      ctx.beginPath();
      ctx.moveTo(padL, y);
      ctx.lineTo(W - padR, y);
      ctx.stroke();
      ctx.fillStyle = th.textDim;
      ctx.fillText(si(v, 'V'), padL - 8, y);
    }
    // Time labels.
    ctx.textAlign = 'center';
    ctx.textBaseline = 'top';
    for (let i = 0; i <= 4; i++) {
      const x = padL + (pw * i) / 4;
      ctx.strokeStyle = th.grid;
      ctx.beginPath();
      ctx.moveTo(Math.round(x) + 0.5, padT);
      ctx.lineTo(Math.round(x) + 0.5, padT + ph);
      ctx.stroke();
      const align = i === 0 ? 'left' : i === 4 ? 'right' : 'center';
      ctx.textAlign = align;
      ctx.fillStyle = th.textDim;
      ctx.fillText(si(tStart + (this.window * i) / 4, 's'), x, padT + ph + 6);
    }
    // Frame.
    ctx.strokeStyle = th.wire;
    ctx.globalAlpha = 0.35;
    ctx.strokeRect(padL + 0.5, padT + 0.5, pw, ph);
    ctx.globalAlpha = 1;

    if (this.names.length === 0) {
      ctx.fillStyle = th.textDim;
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';
      ctx.fillText('Place a probe on a wire to plot it here', padL + pw / 2, padT + ph / 2);
      return;
    }
    ctx.save();
    ctx.beginPath();
    ctx.rect(padL, padT, pw, ph);
    ctx.clip();
    this.v.forEach((col, j) => {
      ctx.strokeStyle = this.traceColor(j);
      ctx.lineWidth = j === 1 ? 1 : 1.75;
      ctx.setLineDash(DASH[j] ?? []);
      ctx.beginPath();
      let started = false;
      for (let k = 0; k < col.length; k++) {
        const t = this.t[k] as number;
        if (t < tStart - this.window * 0.02) continue;
        const x = X(t);
        const y = Y(col[k] as number);
        if (!started) {
          ctx.moveTo(x, y);
          started = true;
        } else ctx.lineTo(x, y);
      }
      ctx.stroke();
    });
    ctx.restore();
    ctx.setLineDash([]);
  }
}

export const TRACE_DASH = DASH;
