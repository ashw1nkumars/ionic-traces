import { si } from '../live/units';
import { clear, h } from './dom';
import { icon } from './icons';
import { Chart } from './chart';
import { Scope } from './scope';

export interface DockCallbacks {
  onPause(paused: boolean): void;
  onSpeed(scale: number): void;
  onRun(): void;
}

export type Tab = 'scope' | 'analysis';

const SVG_NS = 'http://www.w3.org/2000/svg';

/** A short line sample in the trace style, so the legend does not depend on color. */
function swatch(color: string, dash: number[], thin: boolean): SVGSVGElement {
  const svg = document.createElementNS(SVG_NS, 'svg');
  svg.setAttribute('width', '28');
  svg.setAttribute('height', '10');
  svg.setAttribute('aria-hidden', 'true');
  const line = document.createElementNS(SVG_NS, 'line');
  line.setAttribute('x1', '1');
  line.setAttribute('x2', '27');
  line.setAttribute('y1', '5');
  line.setAttribute('y2', '5');
  line.setAttribute('stroke', color);
  line.setAttribute('stroke-width', thin ? '1' : '1.75');
  if (dash.length > 0) line.setAttribute('stroke-dasharray', dash.join(' '));
  svg.appendChild(line);
  return svg;
}

/** The bottom dock: scope and analysis chart, with the transport controls. */
export class Dock {
  readonly scope: Scope;
  readonly chart: Chart;
  private tab: Tab = 'scope';
  private paused = false;
  private readonly clock = h('span', { class: 'clock' }, 't 0 s');
  private readonly behind = h('span', { class: 'chip', hidden: true }, 'slower than requested');
  private readonly state = h('span', { class: 'state' });
  private readonly speed = h('input', {
    type: 'range',
    min: '-12',
    max: '1',
    step: '0.1',
    'aria-label': 'Simulation speed, simulated time per second',
  });
  private readonly speedText = h('span', { class: 'speedtext' });
  private readonly playBtn = h('button', { class: 'btn ghost', type: 'button', 'aria-label': 'Pause', title: 'Pause' }, icon('pause'));
  private readonly runBtn = h('button', { class: 'btn', type: 'button', title: 'Run analysis (R)' }, icon('chart'), 'Run analysis', h('kbd', { class: 'key' }, 'R'));
  private readonly scopeLegend = h('div', { class: 'legend' });
  private readonly chartLegend = h('div', { class: 'legend' });
  private readonly kinds = h('div', { class: 'legend kinds', role: 'group', 'aria-label': 'Analysis' });
  private readonly readout = h('div', { class: 'readout', 'aria-live': 'off' });
  private readonly tabs: Record<Tab, HTMLButtonElement>;
  private readonly panels: Record<Tab, HTMLElement>;
  private legendNames: string[] = [];
  private legendValues: HTMLElement[] = [];
  onTab: ((t: Tab) => void) | null = null;
  onChartToggle: (() => void) | null = null;

  constructor(
    private readonly root: HTMLElement,
    private readonly cb: DockCallbacks,
  ) {
    root.dataset['tab'] = 'scope';
    const scopeCanvas = h('canvas', { 'aria-label': 'Oscilloscope' });
    const chartCanvas = h('canvas', { 'aria-label': 'Analysis chart' });
    this.tabs = {
      scope: h('button', { class: 'tab', type: 'button', role: 'tab', 'aria-selected': 'true' }, 'Scope'),
      analysis: h('button', { class: 'tab', type: 'button', role: 'tab', 'aria-selected': 'false' }, 'Analysis'),
    };
    this.panels = {
      scope: h('div', { class: 'panel', role: 'tabpanel' }, this.scopeLegend, h('div', { class: 'plot' }, scopeCanvas)),
      analysis: h('div', { class: 'panel', role: 'tabpanel', hidden: true }, h('div', { class: 'bar' }, this.kinds, this.chartLegend, this.readout), h('div', { class: 'plot' }, chartCanvas)),
    };
    root.append(
      h(
        'div',
        { class: 'dock-head' },
        h('div', { class: 'tabs', role: 'tablist' }, this.tabs.scope, this.tabs.analysis),
        h(
          'div',
          { class: 'transport' },
          this.playBtn,
          this.clock,
          h('label', { class: 'speed' }, h('span', { class: 'sr-only' }, 'Speed'), this.speed, this.speedText),
          this.behind,
          this.state,
        ),
        this.runBtn,
      ),
      h('div', { class: 'dock-body' }, this.panels.scope, this.panels.analysis),
    );
    this.scope = new Scope(scopeCanvas);
    this.chart = new Chart(chartCanvas);
    this.chart.onCursor = (r) => {
      this.readout.textContent = r;
    };
    this.tabs.scope.addEventListener('click', () => this.show('scope'));
    this.tabs.analysis.addEventListener('click', () => this.show('analysis'));
    this.playBtn.addEventListener('click', () => this.togglePause());
    this.runBtn.addEventListener('click', () => cb.onRun());
    this.speed.addEventListener('input', () => {
      this.updateSpeedText();
      cb.onSpeed(Math.pow(10, Number(this.speed.value)));
    });
    this.setSpeed(1e-3);
  }

  togglePause(): void {
    this.paused = !this.paused;
    clear(this.playBtn);
    this.playBtn.appendChild(icon(this.paused ? 'play' : 'pause'));
    this.playBtn.setAttribute('aria-label', this.paused ? 'Resume' : 'Pause');
    this.playBtn.title = this.paused ? 'Resume' : 'Pause';
    this.cb.onPause(this.paused);
  }

  get isPaused(): boolean {
    return this.paused;
  }

  show(tab: Tab): void {
    this.tab = tab;
    this.root.dataset['tab'] = tab;
    for (const k of ['scope', 'analysis'] as const) {
      this.tabs[k].setAttribute('aria-selected', String(k === tab));
      this.panels[k].hidden = k !== tab;
    }
    this.onTab?.(tab);
  }

  get current(): Tab {
    return this.tab;
  }

  setSpeed(scale: number): void {
    this.speed.value = String(Math.max(-12, Math.min(1, Math.log10(scale))));
    this.updateSpeedText();
  }

  get speedScale(): number {
    return Math.pow(10, Number(this.speed.value));
  }

  private updateSpeedText(): void {
    this.speedText.textContent = `${si(this.speedScale, 's')}/s`;
  }

  setClock(t: number): void {
    this.clock.textContent = `t ${si(t, 's')}`;
  }

  setBehind(b: boolean): void {
    this.behind.hidden = !b;
  }

  setState(text: string, kind: 'running' | 'idle' | 'error'): void {
    this.state.textContent = text;
    this.state.dataset['kind'] = kind;
  }

  /** Probe legend for the scope; `values` are refreshed with `updateLegend`. */
  setScopeLegend(names: string[]): void {
    this.legendNames = names;
    clear(this.scopeLegend);
    this.legendValues = [];
    names.forEach((name, i) => {
      const value = h('span', { class: 'val' }, '');
      this.legendValues.push(value);
      this.scopeLegend.appendChild(
        h('span', { class: 'item' }, swatch(this.chart.traceColor(i), this.chart.traceDash(i), i === 1), h('span', {}, name), value),
      );
    });
    if (names.length === 0) {
      this.scopeLegend.appendChild(h('span', { class: 'hint' }, 'Probes (P) choose what the scope shows'));
    }
  }

  updateLegend(values: number[]): void {
    values.forEach((v, i) => {
      const el = this.legendValues[i];
      if (el !== undefined) el.textContent = si(Math.abs(v) < 1e-6 ? 0 : v, 'V');
    });
  }

  /** One button per analysis card that produced a result. */
  setAnalysisKinds(kinds: string[], selected: number, pick: (i: number) => void): void {
    clear(this.kinds);
    this.kinds.hidden = kinds.length < 2;
    kinds.forEach((k, i) => {
      const b = h('button', { class: 'chip toggle', type: 'button', 'aria-pressed': String(i === selected) }, k);
      b.addEventListener('click', () => {
        pick(i);
        this.setAnalysisKinds(kinds, i, pick);
      });
      this.kinds.appendChild(b);
    });
  }

  /** Series chips for the analysis chart; each toggles a trace. */
  setChartLegend(): void {
    clear(this.chartLegend);
    this.chart.seriesNames.forEach((name, i) => {
      const b = h(
        'button',
        { class: 'chip toggle', type: 'button', 'aria-pressed': String(this.chart.visible[i] === true) },
        swatch(this.chart.traceColor(i), this.chart.traceDash(i), i % 4 === 1),
        name,
      );
      b.addEventListener('click', () => {
        this.chart.toggle(i);
        b.setAttribute('aria-pressed', String(this.chart.visible[i] === true));
        this.onChartToggle?.();
      });
      this.chartLegend.appendChild(b);
    });
  }

  get names(): string[] {
    return this.legendNames;
  }
}
