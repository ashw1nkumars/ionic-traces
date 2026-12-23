import type { AnalysisTable } from '../sim/protocol';
import { logTicks, niceTicks, si } from '../live/units';
import { readTheme, type Theme } from './theme';

export interface ChartSeries {
  name: string;
  /** Values on the table's axis, magnitude in dB for AC. */
  y: number[];
  /** Phase in degrees; AC only. */
  phase?: number[];
}

const DASH: number[][] = [[], [], [7, 4], [2, 4], [10, 3, 2, 3], [4, 4], [1, 3], [12, 4]];

/** Full-width result chart: axes, ticks, a cursor readout and a log axis for AC. */
export class Chart {
  private theme: Theme;
  private font: string;
  private table: AnalysisTable | null = null;
  private series: ChartSeries[] = [];
  visible: boolean[] = [];
  private cursor: number | null = null;
  private raf = 0;
  private dpr = 1;
  private width = 0;
  private height = 0;
  private readonly ctx: CanvasRenderingContext2D;
  onCursor: ((readout: string) => void) | null = null;

  constructor(private readonly canvas: HTMLCanvasElement) {
    const ctx = canvas.getContext('2d');
    if (ctx === null) throw new Error('canvas 2D is not available');
    this.ctx = ctx;
    this.theme = readTheme();
    this.font = getComputedStyle(document.documentElement).getPropertyValue('--font-mono').trim();
    new ResizeObserver(() => this.resize()).observe(canvas);
    canvas.addEventListener('pointermove', (e) => this.move(e));
    canvas.addEventListener('pointerleave', () => {
      this.cursor = null;
      this.onCursor?.('');
      this.render();
    });
    this.resize();
  }

  get kind(): AnalysisTable['kind'] | null {
    return this.table?.kind ?? null;
  }

  get seriesNames(): string[] {
    return this.series.map((s) => s.name);
  }

  get isAc(): boolean {
    return this.table?.kind === 'ac';
  }

  /** Shows a table; `pick` selects which of its series to offer. */
  setTable(table: AnalysisTable, pick: (name: string) => boolean, label: (name: string) => string = (n) => n): void {
    this.table = table;
    this.series = table.series
      .filter((s) => pick(s.name))
      .map((s) => {
        if (table.kind === 'ac') {
          const im = s.im ?? s.re.map(() => 0);
          return {
            name: label(s.name),
            y: s.re.map((re, k) => 20 * Math.log10(Math.max(1e-300, Math.hypot(re, im[k] ?? 0)))),
            phase: s.re.map((re, k) => (Math.atan2(im[k] ?? 0, re) * 180) / Math.PI),
          };
        }
        return { name: label(s.name), y: s.re };
      });
    this.visible = this.series.map((_, i) => i < 4);
    this.render();
  }

  clear(): void {
    this.table = null;
    this.series = [];
    this.render();
  }

  toggle(i: number): void {
    this.visible[i] = !this.visible[i];
    this.render();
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

  private render(): void {
    if (this.raf !== 0) return;
    this.raf = requestAnimationFrame(() => {
      this.raf = 0;
      this.draw();
    });
  }

  traceColor(i: number): string {
    const t = this.theme;
    return [t.accent, t.text, t.voltNeg, t.textDim][i % 4] ?? t.text;
  }

  traceDash(i: number): number[] {
    return DASH[i % DASH.length] ?? [];
  }

  private layout() {
    const padL = 64;
    const padR = 16;
    const padT = 10;
    const padB = 24;
    const ac = this.isAc;
    const gap = ac ? 18 : 0;
    const totalH = this.height - padT - padB - gap;
    const h1 = ac ? Math.floor(totalH * 0.6) : totalH;
    const h2 = ac ? totalH - h1 : 0;
    return { padL, padR, padT, padB, pw: this.width - padL - padR, h1, h2, gap };
  }

  private xOf(k: number): number {
    return this.table?.axis[k] ?? 0;
  }

  private move(e: PointerEvent): void {
    const t = this.table;
    if (t === null || t.axis.length === 0) return;
    const r = this.canvas.getBoundingClientRect();
    const L = this.layout();
    const px = Math.max(0, Math.min(L.pw, e.clientX - r.left - L.padL));
    const [x0, x1] = this.xRange();
    const log = t.kind === 'ac';
    const f = px / L.pw;
    const x = log ? Math.exp(Math.log(x0) + f * (Math.log(x1) - Math.log(x0))) : x0 + f * (x1 - x0);
    let best = 0;
    let bd = Infinity;
    t.axis.forEach((a, k) => {
      const d = Math.abs(log ? Math.log(a) - Math.log(x) : a - x);
      if (d < bd) {
        bd = d;
        best = k;
      }
    });
    this.cursor = best;
    this.onCursor?.(this.readout(best));
    this.render();
  }

  private axisUnit(): string {
    const k = this.table?.kind;
    return k === 'tran' ? 's' : k === 'ac' ? 'Hz' : 'V';
  }

  private readout(k: number): string {
    const t = this.table;
    if (t === null) return '';
    const parts = [`${t.axis_name} ${si(this.xOf(k), this.axisUnit())}`];
    this.series.forEach((s, i) => {
      if (!this.visible[i]) return;
      if (t.kind === 'ac') {
        parts.push(`${s.name} ${(s.y[k] ?? 0).toFixed(2)} dB ${(s.phase?.[k] ?? 0).toFixed(1)} deg`);
      } else {
        parts.push(`${s.name} ${si(s.y[k] ?? 0, s.name.startsWith('i(') ? 'A' : 'V')}`);
      }
    });
    return parts.join('   ');
  }

  private xRange(): [number, number] {
    const a = this.table?.axis ?? [0, 1];
    return [a[0] ?? 0, a[a.length - 1] ?? 1];
  }

  private draw(): void {
    const { ctx, theme: th } = this;
    const W = this.width;
    const H = this.height;
    ctx.setTransform(this.dpr, 0, 0, this.dpr, 0, 0);
    ctx.fillStyle = th.bg;
    ctx.fillRect(0, 0, W, H);
    ctx.font = `11px ${this.font}`;
    const t = this.table;
    if (t === null || this.series.length === 0) {
      ctx.fillStyle = th.textDim;
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';
      ctx.fillText('Run analysis (R) to plot the circuit .tran, .dc or .ac card here', W / 2, H / 2);
      return;
    }
    const L = this.layout();
    if (L.pw < 40 || L.h1 < 30) return;
    const [x0, x1] = this.xRange();
    const log = t.kind === 'ac';
    const X = (x: number) =>
      L.padL + (log ? (Math.log(x) - Math.log(x0)) / (Math.log(x1) - Math.log(x0)) : (x - x0) / (x1 - x0 || 1)) * L.pw;

    const plot = (top: number, h: number, values: (s: ChartSeries) => number[], unit: string, fmt: (v: number) => string, bottom: boolean) => {
      let lo = Infinity;
      let hi = -Infinity;
      this.series.forEach((s, i) => {
        if (!this.visible[i]) return;
        for (const v of values(s)) {
          if (!Number.isFinite(v)) continue;
          if (v < lo) lo = v;
          if (v > hi) hi = v;
        }
      });
      if (!(hi >= lo)) {
        lo = -1;
        hi = 1;
      }
      if (hi - lo < 1e-12) {
        lo -= 0.5;
        hi += 0.5;
      }
      const m = (hi - lo) * 0.06;
      lo -= m;
      hi += m;
      const Y = (v: number) => top + (1 - (v - lo) / (hi - lo)) * h;
      ctx.lineWidth = 1;
      ctx.textBaseline = 'middle';
      ctx.textAlign = 'right';
      for (const v of niceTicks(lo, hi, Math.max(2, Math.floor(h / 36)))) {
        const y = Math.round(Y(v)) + 0.5;
        ctx.strokeStyle = th.grid;
        ctx.beginPath();
        ctx.moveTo(L.padL, y);
        ctx.lineTo(W - L.padR, y);
        ctx.stroke();
        ctx.fillStyle = th.textDim;
        ctx.fillText(fmt(v), L.padL - 8, y);
      }
      const xt = log ? logTicks(x0, x1) : niceTicks(x0, x1, 6);
      ctx.textAlign = 'center';
      for (const x of xt) {
        const px = Math.round(X(x)) + 0.5;
        ctx.strokeStyle = th.grid;
        ctx.beginPath();
        ctx.moveTo(px, top);
        ctx.lineTo(px, top + h);
        ctx.stroke();
        if (bottom) {
          ctx.textBaseline = 'top';
          ctx.fillStyle = th.textDim;
          ctx.fillText(si(x, this.axisUnit()), px, top + h + 6);
        }
      }
      ctx.strokeStyle = th.wire;
      ctx.globalAlpha = 0.35;
      ctx.strokeRect(L.padL + 0.5, top + 0.5, L.pw, h);
      ctx.globalAlpha = 1;
      ctx.save();
      ctx.beginPath();
      ctx.rect(L.padL, top, L.pw, h);
      ctx.clip();
      this.series.forEach((s, i) => {
        if (!this.visible[i]) return;
        ctx.strokeStyle = this.traceColor(i);
        ctx.lineWidth = i % 4 === 1 ? 1 : 1.75;
        ctx.setLineDash(this.traceDash(i));
        ctx.beginPath();
        values(s).forEach((v, k) => {
          const x = X(this.xOf(k));
          const y = Y(v);
          if (k === 0) ctx.moveTo(x, y);
          else ctx.lineTo(x, y);
        });
        ctx.stroke();
      });
      ctx.restore();
      ctx.setLineDash([]);
      ctx.fillStyle = th.textDim;
      ctx.textAlign = 'left';
      ctx.textBaseline = 'top';
      ctx.fillText(unit, L.padL + 6, top + 4);
      return Y;
    };

    const unit1 = t.kind === 'ac' ? 'gain, dB' : t.kind === 'tran' ? 'volts / amps' : 'volts / amps';
    plot(
      L.padT,
      L.h1,
      (s) => s.y,
      unit1,
      (v) => (t.kind === 'ac' ? `${v.toFixed(0)} dB` : si(v, 'V')),
      !this.isAc,
    );
    if (this.isAc) {
      plot(
        L.padT + L.h1 + L.gap,
        L.h2,
        (s) => s.phase ?? [],
        'phase, degrees',
        (v) => `${v.toFixed(0)} deg`,
        true,
      );
    }
    if (this.cursor !== null) {
      const x = Math.round(X(this.xOf(this.cursor))) + 0.5;
      ctx.strokeStyle = th.accent;
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(x, L.padT);
      ctx.lineTo(x, L.padT + L.h1 + (this.isAc ? L.gap + L.h2 : 0));
      ctx.stroke();
    }
  }
}
