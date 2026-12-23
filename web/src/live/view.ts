import { extract, type Extraction } from '../model/extract';
import { exportNetlist, type NetlistResult } from '../model/netlist';
import { worldPins } from '../model/geometry';
import type { Doc, Part } from '../model/types';
import type { Editor, View } from '../ui/editor';
import type { Dock } from '../ui/dock';
import { SimClient } from '../sim/client';
import type { AnalysisTable, ReadyMessage, SnapshotMessage } from '../sim/protocol';
import { dotSpeed, voltageColor } from './colors';
import { FlowNetwork } from './flow';
import { si, suggestScale } from './units';
import type { Pt, Wire } from '../model/types';
import { PART_TITLE } from '../model/defaults';

const RELOAD_DELAY_MS = 160;
const DOT_SPACING_PX = 20;

export interface LiveHooks {
  toast(message: string): void;
  /** Called after an analysis so the page can switch tabs. */
  analysisShown(): void;
}

/** True when the drawing has a source and a ground, so the circuit can run. */
export function runnable(doc: Doc): boolean {
  const source = doc.parts.some((p) => p.kind === 'V' || p.kind === 'I');
  const ground = doc.parts.some(
    (p) => p.kind === 'GND' || (p.kind === 'LABEL' && ['0', 'gnd'].includes((p.props['text'] ?? '').trim().toLowerCase())),
  );
  return source && ground;
}

interface Snapshot {
  t: number;
  v: Float64Array;
  p: Float64Array;
}

/** Connects the editor to the simulator: runs the circuit as it is drawn and paints it. */
export class LiveView {
  private readonly client: SimClient;
  private doc: Doc | null = null;
  private ex: Extraction | null = null;
  private nl: NetlistResult | null = null;
  private flow: FlowNetwork | null = null;
  private flows = new Float64Array(0);
  private phase = new Float64Array(0);
  private ready: ReadyMessage | null = null;
  private nodeIndex = new Map<string, number>();
  private elementIndex = new Map<string, number>();
  private snap: Snapshot | null = null;
  private reload = 0;
  private running = false;
  private message = '';
  private failed = false;
  private vspan = 1;
  private lastFrame = 0;
  private raf = 0;
  private analysisId = 0;
  private lastLegend = 0;
  private lastTune = 0;
  private tuned = false;
  private reduced = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  private autoSpeed = true;
  private probes: { name: string; net: string }[] = [];
  private results: AnalysisTable[] = [];

  constructor(
    private readonly editor: Editor,
    private readonly dock: Dock,
    private readonly hooks: LiveHooks,
  ) {
    this.client = new SimClient({
      onReady: (m) => this.onReady(m),
      onSnapshot: (m) => this.onSnapshot(m),
      onAnalysis: (id, tables) => this.onAnalysis(id, tables),
      onError: (message, fatal) => this.onError(message, fatal),
    });
    editor.wireColor = (w) => this.colorOf(w);
    editor.overlay = (ctx, view) => this.paint(ctx, view);
    document.addEventListener('visibilitychange', () => this.loop());
    window.matchMedia('(prefers-reduced-motion: reduce)').addEventListener('change', (e) => {
      this.reduced = e.matches;
      this.loop();
    });
  }

  // ------------------------------------------------------------ document

  /** Called on every change of the drawing. */
  docChanged(doc: Doc): void {
    this.doc = doc;
    window.clearTimeout(this.reload);
    this.reload = window.setTimeout(() => this.rebuild(), RELOAD_DELAY_MS);
  }

  /** Forget the speed the user chose, so the next circuit picks its own. */
  newCircuit(): void {
    this.autoSpeed = true;
  }

  private rebuild(): void {
    const doc = this.doc;
    if (doc === null) return;
    this.ex = extract(doc);
    this.nl = exportNetlist(doc);
    this.flow = new FlowNetwork(doc, this.ex);
    this.flows = new Float64Array(this.flow.edges.length);
    this.phase = new Float64Array(this.flow.edges.length);
    this.probes = doc.parts
      .filter((p) => p.kind === 'PROBE')
      .slice(0, 4)
      .map((p) => ({ name: p.props['name'] ?? 'P', net: this.netNameOf(p, 0) }));
    this.dock.scope.setProbes(this.probes.map((p) => `${p.name}`));
    this.dock.setScopeLegend(this.probes.map((p) => p.name));
    this.snap = null;
    this.tuned = false;
    if (!runnable(doc)) {
      this.client.send({ type: 'stop' });
      this.running = false;
      this.failed = false;
      this.message = 'Add a source and a ground and the circuit starts running.';
      this.dock.setState('idle', 'idle');
      this.dock.setClock(0);
      this.editor.requestRender();
      this.loop();
      return;
    }
    this.failed = false;
    this.message = '';
    if (this.autoSpeed) this.dock.setSpeed(suggestScale(this.nl.text));
    this.client.send({ type: 'load', netlist: this.nl.text });
    this.client.send({ type: 'speed', scale: this.dock.speedScale });
    this.dock.setState('starting', 'idle');
  }

  private netNameOf(part: Part, pin: number): string {
    const k = this.nl?.netOfPin.get(`${part.id}:${pin}`);
    return k ?? '0';
  }

  // ------------------------------------------------------------ worker events

  private onReady(m: ReadyMessage): void {
    this.ready = m;
    this.nodeIndex = new Map(m.nodes.map((n, i) => [n, i]));
    this.elementIndex = new Map(m.elements.map((n, i) => [n, i]));
    this.running = true;
    this.client.send({ type: 'probes', nodes: this.probes.map((p) => p.net) });
    this.client.send({ type: 'speed', scale: this.dock.speedScale });
    if (this.dock.isPaused) this.client.send({ type: 'pause' });
    this.dock.scope.window = Math.max(1e-12, this.dock.speedScale * 4);
    this.dock.scope.clear();
    this.dock.setState('running', 'running');
    this.loop();
  }

  private onSnapshot(m: SnapshotMessage): void {
    if (!this.running) return;
    this.snap = { t: m.t, v: m.v, p: m.p };
    this.dock.setClock(m.t);
    this.dock.setBehind(m.behind);
    if (m.samples.t.length > 0) this.dock.scope.push(m.samples.t, m.samples.v);
    let peak = 0;
    for (const x of m.v) peak = Math.max(peak, Math.abs(x));
    this.vspan = Math.max(0.5, peak, this.vspan * 0.985);
    this.solveFlows();
    const now = performance.now();
    this.tuneToPeriod(now);
    if (now - this.lastLegend > 100) {
      this.lastLegend = now;
      this.dock.updateLegend(this.dock.scope.latest());
    }
    this.editor.requestRender();
  }

  /**
   * While the user has not picked a speed, find the period of the first probe
   * and run at one period per second with four periods on the scope.
   */
  private tuneToPeriod(now: number): void {
    if (!this.autoSpeed || this.tuned || now - this.lastTune < 700) return;
    this.lastTune = now;
    const period = this.dock.scope.period();
    if (period === null) return;
    this.tuned = true;
    this.dock.setSpeed(period);
    this.client.send({ type: 'speed', scale: period });
    this.dock.scope.window = period * 4;
  }

  private onError(message: string, fatal: boolean): void {
    if (fatal) {
      this.running = false;
      this.failed = true;
      this.message = message;
      this.dock.setState('stopped', 'error');
      this.editor.requestRender();
    } else {
      this.hooks.toast(message);
    }
  }

  private onAnalysis(_id: number, tables: string[]): void {
    const parsed = (tables.map((t) => JSON.parse(t)) as AnalysisTable[]).filter((t) => t.kind !== 'op');
    if (parsed.length === 0) {
      this.hooks.toast('.op has nothing to plot; add a .tran, .dc or .ac card');
      return;
    }
    this.results = parsed;
    this.showResult(0);
    this.dock.setAnalysisKinds(
      parsed.map((t) => t.kind),
      0,
      (i) => this.showResult(i),
    );
    this.dock.show('analysis');
    this.hooks.analysisShown();
  }

  private showResult(i: number): void {
    const table = this.results[i];
    if (table === undefined) return;
    const probeNets = new Map(this.probes.map((p) => [p.net, p.name]));
    const wanted = (name: string): boolean => {
      if (probeNets.size === 0) return name.startsWith('v(');
      const m = /^v\((.+)\)$/.exec(name);
      return m !== null && probeNets.has(m[1] as string);
    };
    const label = (name: string): string => {
      const m = /^v\((.+)\)$/.exec(name);
      return (m !== null && probeNets.get(m[1] as string)) || name;
    };
    this.dock.chart.setTable(table, wanted, label);
    this.dock.setChartLegend();
  }

  /** Runs the analysis cards in the circuit settings once. */
  runAnalysis(): void {
    if (this.doc === null || !runnable(this.doc)) {
      this.hooks.toast('add a source and a ground first');
      return;
    }
    const cards = this.doc.directives.split('\n').some((l) => /^\s*\.(tran|ac|dc|op)\b/i.test(l));
    if (!cards) {
      this.hooks.toast('add an analysis card such as .tran 10u 5m in the circuit settings');
      return;
    }
    this.analysisId += 1;
    this.client.send({ type: 'analyze', id: this.analysisId });
  }

  setSpeed(scale: number): void {
    this.autoSpeed = false;
    this.dock.scope.window = Math.max(1e-12, scale * 4);
    this.client.send({ type: 'speed', scale });
  }

  setPaused(paused: boolean): void {
    this.client.send({ type: paused ? 'pause' : 'resume' });
    this.loop();
  }

  // ------------------------------------------------------------ values

  private solveFlows(): void {
    const s = this.snap;
    const r = this.ready;
    if (s === null || r === null || this.flow === null || this.nl === null) return;
    const names = this.nl.elementName;
    this.flow.solve((part, pin) => {
      const name = names.get(part.id);
      if (name === undefined) return 0;
      const e = this.elementIndex.get(name.toLowerCase());
      if (e === undefined) return 0;
      return s.p[(r.pinOffsets[e] ?? 0) + pin] ?? 0;
    }, this.flows);
  }

  private voltageOfNet(name: string): number | null {
    if (name === '0') return 0;
    const s = this.snap;
    const i = this.nodeIndex.get(name.toLowerCase());
    if (s === null || i === undefined) return null;
    return s.v[i] ?? null;
  }

  private colorOf(w: Wire): string | null {
    if (!this.running || this.snap === null || this.flow === null || this.ex === null) return null;
    const net = this.flow.netOfWire.get(w.id);
    if (net === undefined || net < 0) return null;
    const v = this.voltageOfNet(this.ex.netNames[net] ?? '');
    if (v === null) return null;
    return voltageColor(v, this.vspan, this.editor.view().theme);
  }

  /** Voltage, current and power lines for a part, from the latest snapshot. */
  describe(part: Part): [string, string][] {
    const s = this.snap;
    const r = this.ready;
    if (s === null || r === null || this.nl === null) return [];
    const pins = worldPins(part);
    const v = pins.map((_, i) => this.voltageOfNet(this.netNameOf(part, i)) ?? 0);
    const at = (i: number) => v[i] ?? 0;
    if (part.kind === 'GND' || part.kind === 'PROBE' || part.kind === 'LABEL') {
      return [['V', si(at(0), 'V')]];
    }
    const name = this.nl.elementName.get(part.id);
    const e = name === undefined ? undefined : this.elementIndex.get(name.toLowerCase());
    if (e === undefined) return [];
    const base = r.pinOffsets[e] ?? 0;
    const cur = pins.map((_, i) => s.p[base + i] ?? 0);
    const ci = (i: number) => cur[i] ?? 0;
    const power = pins.reduce((sum, _, i) => sum + at(i) * ci(i), 0);
    switch (part.kind) {
      case 'NPN':
      case 'PNP':
        return [
          ['Vbe', si(at(1) - at(2), 'V')],
          ['Vce', si(at(0) - at(2), 'V')],
          ['Ic', si(ci(0), 'A')],
          ['Ib', si(ci(1), 'A')],
          ['P', si(power, 'W')],
        ];
      case 'NMOS':
      case 'PMOS':
        return [
          ['Vgs', si(at(1) - at(2), 'V')],
          ['Vds', si(at(0) - at(2), 'V')],
          ['Id', si(ci(0), 'A')],
          ['P', si(power, 'W')],
        ];
      default:
        return [
          ['V', si(at(0) - at(1), 'V')],
          ['I', si(ci(0), 'A')],
          ['P', si(power, 'W')],
        ];
    }
  }

  // ------------------------------------------------------------ painting

  private loop(): void {
    window.cancelAnimationFrame(this.raf);
    this.raf = 0;
    if (!this.running || this.dock.isPaused || document.hidden || this.reduced) return;
    this.lastFrame = performance.now();
    const step = (now: number) => {
      const dt = Math.min(0.05, (now - this.lastFrame) / 1000);
      this.lastFrame = now;
      this.advanceDots(dt);
      this.editor.requestRender();
      if (this.running && !this.dock.isPaused && !document.hidden) this.raf = requestAnimationFrame(step);
    };
    this.raf = requestAnimationFrame(step);
  }

  private advanceDots(dt: number): void {
    for (let i = 0; i < this.phase.length; i++) {
      this.phase[i] = ((this.phase[i] ?? 0) + dotSpeed(this.flows[i] ?? 0) * dt) % (DOT_SPACING_PX * 1000);
    }
  }

  private paint(ctx: CanvasRenderingContext2D, view: View): void {
    const th = view.theme;
    if (this.running && this.flow !== null && this.snap !== null) {
      this.paintDots(ctx, view);
    }
    this.paintReadout(ctx, view);
    this.paintLegend(ctx, view);
    if (this.message !== '') {
      ctx.font = `12px ${view.font}`;
      ctx.textAlign = 'left';
      ctx.textBaseline = 'bottom';
      ctx.fillStyle = this.failed ? th.warn : th.textDim;
      const label = this.failed ? `stopped: ${this.message}` : this.message;
      const lines = wrap(ctx, label, ctx.canvas.clientWidth - 32);
      lines.forEach((l, i) => ctx.fillText(l, 16, ctx.canvas.clientHeight - 14 - (lines.length - 1 - i) * 16));
    }
  }

  private paintDots(ctx: CanvasRenderingContext2D, view: View): void {
    const flow = this.flow;
    if (flow === null) return;
    ctx.fillStyle = view.theme.text;
    ctx.strokeStyle = view.theme.text;
    ctx.lineWidth = 1.5;
    flow.edges.forEach((e, i) => {
      const amps = this.flows[i] ?? 0;
      const speed = dotSpeed(amps);
      if (speed === 0) return;
      const a = view.toScreen(e.a);
      const b = view.toScreen(e.b);
      const len = Math.hypot(b.x - a.x, b.y - a.y);
      if (len < 4) return;
      const ux = (b.x - a.x) / len;
      const uy = (b.y - a.y) / len;
      const sign = amps > 0 ? 1 : -1;
      const off = this.reduced ? DOT_SPACING_PX / 2 : (((this.phase[i] ?? 0) % DOT_SPACING_PX) + DOT_SPACING_PX) % DOT_SPACING_PX;
      for (let s = off; s < len; s += DOT_SPACING_PX) {
        const x = a.x + ux * s;
        const y = a.y + uy * s;
        if (this.reduced) {
          // Without motion a dot cannot show direction, so draw a small arrowhead.
          ctx.beginPath();
          ctx.moveTo(x - sign * ux * 4 - uy * 3, y - sign * uy * 4 + ux * 3);
          ctx.lineTo(x + sign * ux * 3, y + sign * uy * 3);
          ctx.lineTo(x - sign * ux * 4 + uy * 3, y - sign * uy * 4 - ux * 3);
          ctx.stroke();
        } else {
          ctx.beginPath();
          ctx.arc(x, y, 2, 0, Math.PI * 2);
          ctx.fill();
        }
      }
    });
  }

  private paintLegend(ctx: CanvasRenderingContext2D, view: View): void {
    if (!this.running || this.snap === null) return;
    const th = view.theme;
    const x = 16;
    const y = 16;
    const w = 168;
    ctx.font = `11px ${view.font}`;
    ctx.textBaseline = 'top';
    ctx.textAlign = 'left';
    ctx.fillStyle = th.textDim;
    ctx.fillText('wire = node voltage', x, y);
    const barY = y + 18;
    const g = ctx.createLinearGradient(x, 0, x + w, 0);
    g.addColorStop(0, voltageColor(-this.vspan, this.vspan, th));
    g.addColorStop(0.5, voltageColor(0, this.vspan, th));
    g.addColorStop(1, voltageColor(this.vspan, this.vspan, th));
    ctx.fillStyle = g;
    ctx.fillRect(x, barY, w, 6);
    ctx.fillStyle = th.textDim;
    ctx.textAlign = 'left';
    ctx.fillText(si(-this.vspan, 'V'), x, barY + 12);
    ctx.textAlign = 'center';
    ctx.fillText('0', x + w / 2, barY + 12);
    ctx.textAlign = 'right';
    ctx.fillText(si(this.vspan, 'V'), x + w, barY + 12);
    ctx.textAlign = 'left';
    ctx.fillText('dots = current, faster for more', x, barY + 30);
  }

  private paintReadout(ctx: CanvasRenderingContext2D, view: View): void {
    if (this.snap === null || !this.running) return;
    const ed = this.editor;
    const hover = ed.hovered;
    let anchor: Pt | null = null;
    let lines: [string, string][] = [];
    let title = '';
    const doc = ed.doc;
    const partId = hover.part ?? (ed.selection.parts.length === 1 ? ed.selection.parts[0] : undefined);
    if (partId !== undefined) {
      const part = doc.parts.find((p) => p.id === partId);
      if (part !== undefined) {
        lines = this.describe(part);
        title = part.props['name'] ?? PART_TITLE[part.kind];
        const pins = worldPins(part);
        anchor = { x: Math.max(...pins.map((p) => p.x)) + 1, y: part.pos.y };
      }
    } else if (hover.wire !== undefined && this.flow !== null && this.ex !== null) {
      const net = this.flow.netOfWire.get(hover.wire);
      const name = net === undefined || net < 0 ? undefined : this.ex.netNames[net];
      const v = name === undefined ? null : this.voltageOfNet(name);
      if (name !== undefined && v !== null) {
        title = `net ${name}`;
        lines = [['V', si(v, 'V')]];
        const c = ed.cursorWorld;
        if (c !== null) anchor = { x: c.x + 0.5, y: c.y - 1 };
      }
    }
    if (anchor === null || lines.length === 0) return;
    const s = view.toScreen(anchor);
    ctx.font = `11px ${view.font}`;
    const rows = [[title, ''] as [string, string], ...lines];
    const wLabel = Math.max(...rows.map(([a]) => ctx.measureText(a).width));
    const wValue = Math.max(...rows.map(([, b]) => ctx.measureText(b).width));
    const w = Math.max(wLabel + (wValue > 0 ? wValue + 16 : 0), 90) + 20;
    const h = rows.length * 16 + 14;
    const cw = ctx.canvas.clientWidth;
    const ch = ctx.canvas.clientHeight;
    const x = Math.max(8, Math.min(cw - w - 8, s.x));
    const y = Math.max(8, Math.min(ch - h - 8, s.y - h / 2));
    ctx.fillStyle = view.theme.bg;
    ctx.fillRect(x, y, w, h);
    ctx.strokeStyle = view.theme.accent;
    ctx.globalAlpha = 0.5;
    ctx.lineWidth = 1;
    ctx.strokeRect(x + 0.5, y + 0.5, w, h);
    ctx.globalAlpha = 1;
    ctx.textBaseline = 'middle';
    rows.forEach(([a, b], i) => {
      const yy = y + 14 + i * 16;
      ctx.textAlign = 'left';
      ctx.fillStyle = i === 0 ? view.theme.text : view.theme.textDim;
      ctx.fillText(a, x + 10, yy);
      ctx.textAlign = 'right';
      ctx.fillStyle = view.theme.text;
      ctx.fillText(b, x + w - 10, yy);
    });
  }

  dispose(): void {
    this.client.dispose();
  }
}

function wrap(ctx: CanvasRenderingContext2D, text: string, width: number): string[] {
  const out: string[] = [];
  let line = '';
  for (const word of text.split(' ')) {
    const next = line === '' ? word : `${line} ${word}`;
    if (ctx.measureText(next).width > width && line !== '') {
      out.push(line);
      line = word;
    } else line = next;
  }
  if (line !== '') out.push(line);
  return out;
}
