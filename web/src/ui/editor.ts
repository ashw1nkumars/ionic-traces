import { History } from '../model/history';
import { PART_TITLE } from '../model/defaults';
import { extract } from '../model/extract';
import { partBounds, worldPins } from '../model/geometry';
import {
  addPart,
  addWire,
  deleteSelection,
  flipPart,
  moveSelection,
  NO_SELECTION,
  rotatePart,
  type Selection,
} from '../model/ops';
import type { Doc, Part, PartKind, Pt, Rotation, Wire } from '../model/types';
import { emptyDoc, ptKey, samePt } from '../model/types';
import { SYMBOLS } from './symbols';
import { readTheme, type Theme } from './theme';

export type Tool = { kind: 'select' } | { kind: 'wire' } | { kind: 'place'; part: PartKind };

export interface EditorHooks {
  onChange(doc: Doc): void;
  onSelection(sel: Selection): void;
  onTool(tool: Tool): void;
  onCursor(pt: Pt | null): void;
  onView(scale: number): void;
}

const MIN_SCALE = 8;
const MAX_SCALE = 64;

const pathCache = new Map<string, Path2D>();
function path2d(d: string): Path2D {
  let p = pathCache.get(d);
  if (p === undefined) {
    p = new Path2D(d);
    pathCache.set(d, p);
  }
  return p;
}

function distToSegment(px: number, py: number, w: Wire): number {
  const dx = w.b.x - w.a.x;
  const dy = w.b.y - w.a.y;
  const len2 = dx * dx + dy * dy;
  const t = len2 === 0 ? 0 : Math.max(0, Math.min(1, ((px - w.a.x) * dx + (py - w.a.y) * dy) / len2));
  return Math.hypot(px - (w.a.x + t * dx), py - (w.a.y + t * dy));
}

/** Pointer position in a part's local frame, for hit testing. */
function toLocal(part: Part, wx: number, wy: number): Pt {
  const dx = wx - part.pos.x;
  const dy = wy - part.pos.y;
  // Undo the rotation (clockwise quarter turns), then the flip.
  let x = dx;
  let y = dy;
  for (let i = 0; i < part.rot; i++) {
    const nx = y;
    const ny = -x;
    x = nx;
    y = ny;
  }
  return { x: part.flip ? -x : x, y };
}

export function hitPart(part: Part, wx: number, wy: number): boolean {
  const l = toLocal(part, wx, wy);
  const h = SYMBOLS[part.kind].hit;
  return Math.abs(l.x - h.cx) <= h.hx && Math.abs(l.y - h.cy) <= h.hy;
}

export class Editor {
  private readonly ctx: CanvasRenderingContext2D;
  private history = new History<Doc>(emptyDoc());
  private preview: Doc | null = null;
  private theme: Theme;
  private font: string;
  private scale = 22;
  private ox = 40;
  private oy = 40;
  private dpr = 1;
  private width = 0;
  private height = 0;
  private raf = 0;
  private lastKey = '';
  private lastAt = 0;
  private tool: Tool = { kind: 'select' };
  private sel: Selection = NO_SELECTION;
  private hover: { part?: string; wire?: string } = {};
  private cursor: Pt | null = null;
  private placeRot: Rotation = 0;
  private placeFlip = false;
  private wireStart: Pt | null = null;
  private drag: { start: Pt; doc: Doc; moved: boolean } | null = null;
  private box: { a: Pt; b: Pt } | null = null;
  private pan: { x: number; y: number } | null = null;
  private pointers = new Map<number, { x: number; y: number }>();
  private pinch: { dist: number } | null = null;
  /** Called after the base drawing so the live view can add to it. */
  overlay: ((ctx: CanvasRenderingContext2D, view: View) => void) | null = null;
  /** Lets the live view color a wire; `null` keeps the default. */
  wireColor: ((w: Wire) => string | null) | null = null;

  constructor(
    private readonly canvas: HTMLCanvasElement,
    private readonly hooks: EditorHooks,
  ) {
    const ctx = canvas.getContext('2d');
    if (ctx === null) throw new Error('canvas 2D is not available');
    this.ctx = ctx;
    this.theme = readTheme();
    this.font = getComputedStyle(document.documentElement).getPropertyValue('--font-mono').trim();
    canvas.addEventListener('pointerdown', (e) => this.onDown(e));
    canvas.addEventListener('pointermove', (e) => this.onMove(e));
    canvas.addEventListener('pointerup', (e) => this.onUp(e));
    canvas.addEventListener('pointercancel', (e) => this.onUp(e));
    canvas.addEventListener('pointerleave', () => {
      this.cursor = null;
      this.hover = {};
      this.hooks.onCursor(null);
      this.render();
    });
    canvas.addEventListener('wheel', (e) => this.onWheel(e), { passive: false });
    canvas.addEventListener('dblclick', () => this.finishWire());
    canvas.addEventListener('contextmenu', (e) => {
      e.preventDefault();
      this.cancelAction();
    });
    new ResizeObserver(() => this.resize()).observe(canvas);
    this.resize();
  }

  // ------------------------------------------------------------ state

  get doc(): Doc {
    return this.preview ?? this.history.current;
  }

  get selection(): Selection {
    return this.sel;
  }

  get currentTool(): Tool {
    return this.tool;
  }

  get canUndo(): boolean {
    return this.history.canUndo;
  }

  get canRedo(): boolean {
    return this.history.canRedo;
  }

  get zoom(): number {
    return this.scale;
  }

  /** The part or wire under the pointer, for the live readout. */
  get hovered(): { part?: string; wire?: string } {
    return this.hover;
  }

  /** Pointer position in grid units, or null when it is off the canvas. */
  get cursorWorld(): Pt | null {
    return this.cursor;
  }

  /** Replaces the document and forgets undo history. */
  load(doc: Doc): void {
    this.history.reset(doc);
    this.preview = null;
    this.setSelection(NO_SELECTION);
    this.cancelAction();
    this.hooks.onChange(doc);
    this.fit();
  }

  /**
   * Records `doc` as a new undoable state. Edits with the same `key` within a
   * second merge into one undo step, so typing in a field is one step.
   */
  commit(doc: Doc, key?: string): void {
    this.preview = null;
    const now = performance.now();
    if (key !== undefined && key === this.lastKey && now - this.lastAt < 1000 && this.history.canUndo) {
      this.history.replace(doc);
    } else {
      this.history.push(doc);
    }
    this.lastKey = key ?? '';
    this.lastAt = now;
    this.prune();
    this.hooks.onChange(this.history.current);
    this.render();
  }

  /** Drops selected ids that no longer exist. */
  private prune(): void {
    const doc = this.history.current;
    const parts = new Set(doc.parts.map((p) => p.id));
    const wires = new Set(doc.wires.map((w) => w.id));
    const next = {
      parts: this.sel.parts.filter((id) => parts.has(id)),
      wires: this.sel.wires.filter((id) => wires.has(id)),
    };
    if (next.parts.length !== this.sel.parts.length || next.wires.length !== this.sel.wires.length) {
      this.setSelection(next);
    }
  }

  undo(): void {
    this.history.undo();
    this.afterHistory();
  }

  redo(): void {
    this.history.redo();
    this.afterHistory();
  }

  private afterHistory(): void {
    this.preview = null;
    this.prune();
    this.hooks.onChange(this.history.current);
    this.render();
  }

  setSelection(sel: Selection): void {
    this.sel = sel;
    this.hooks.onSelection(sel);
    this.render();
  }

  setTool(tool: Tool): void {
    const sameKind = tool.kind === 'place' && this.tool.kind === 'place' && tool.part === this.tool.part;
    if (!sameKind) {
      this.placeRot = 0;
      this.placeFlip = false;
    }
    this.tool = tool;
    this.wireStart = null;
    if (tool.kind === 'place') this.setSelection(NO_SELECTION);
    this.canvas.dataset['tool'] = tool.kind;
    this.hooks.onTool(tool);
    this.render();
  }

  rotateSelected(): void {
    if (this.tool.kind === 'place') {
      this.placeRot = ((this.placeRot + 1) % 4) as Rotation;
      this.render();
      return;
    }
    let doc = this.history.current;
    for (const id of this.sel.parts) doc = rotatePart(doc, id);
    if (doc !== this.history.current) this.commit(doc);
  }

  flipSelected(): void {
    if (this.tool.kind === 'place') {
      this.placeFlip = !this.placeFlip;
      this.render();
      return;
    }
    let doc = this.history.current;
    for (const id of this.sel.parts) doc = flipPart(doc, id);
    if (doc !== this.history.current) this.commit(doc);
  }

  deleteSelected(): void {
    if (this.sel.parts.length === 0 && this.sel.wires.length === 0) return;
    this.commit(deleteSelection(this.history.current, this.sel));
  }

  selectAll(): void {
    const d = this.history.current;
    this.setSelection({ parts: d.parts.map((p) => p.id), wires: d.wires.map((w) => w.id) });
  }

  /** Esc: leave the current action, then the current tool. */
  cancelAction(): void {
    if (this.wireStart !== null || this.drag !== null || this.box !== null) {
      this.wireStart = null;
        this.drag = null;
      this.box = null;
      this.preview = null;
      this.render();
      return;
    }
    if (this.tool.kind !== 'select') this.setTool({ kind: 'select' });
    else if (this.sel.parts.length + this.sel.wires.length > 0) this.setSelection(NO_SELECTION);
  }

  // ------------------------------------------------------------ view

  private resize(): void {
    const rect = this.canvas.getBoundingClientRect();
    this.dpr = Math.min(window.devicePixelRatio || 1, 2);
    this.width = Math.max(1, Math.round(rect.width));
    this.height = Math.max(1, Math.round(rect.height));
    this.canvas.width = Math.round(this.width * this.dpr);
    this.canvas.height = Math.round(this.height * this.dpr);
    this.render();
  }

  /** Re-reads the design tokens, for a theme change. */
  refreshTheme(): void {
    this.theme = readTheme();
    this.render();
  }

  zoomAt(factor: number, sx: number, sy: number): void {
    const next = Math.max(MIN_SCALE, Math.min(MAX_SCALE, this.scale * factor));
    const k = next / this.scale;
    this.ox = sx - (sx - this.ox) * k;
    this.oy = sy - (sy - this.oy) * k;
    this.scale = next;
    this.hooks.onView(this.scale);
    this.render();
  }

  zoomBy(factor: number): void {
    this.zoomAt(factor, this.width / 2, this.height / 2);
  }

  /** Frames the whole drawing, or resets the view when it is empty. */
  fit(): void {
    const d = this.history.current;
    if (d.parts.length === 0 && d.wires.length === 0) {
      this.scale = 22;
      this.ox = 60;
      this.oy = 60;
    } else {
      const xs: number[] = [];
      const ys: number[] = [];
      for (const p of d.parts) {
        const b = partBounds(p);
        xs.push(b.x0, b.x1);
        ys.push(b.y0, b.y1);
      }
      for (const w of d.wires) {
        xs.push(w.a.x, w.b.x);
        ys.push(w.a.y, w.b.y);
      }
      const x0 = Math.min(...xs) - 3;
      const x1 = Math.max(...xs) + 3;
      const y0 = Math.min(...ys) - 3;
      const y1 = Math.max(...ys) + 3;
      // Keep the top clear for the voltage legend that the live view draws.
      const top = this.height > 360 ? 64 : 0;
      const s = Math.min(this.width / (x1 - x0), (this.height - top) / (y1 - y0));
      this.scale = Math.max(MIN_SCALE, Math.min(32, s));
      this.ox = (this.width - (x1 - x0) * this.scale) / 2 - x0 * this.scale;
      this.oy = top + (this.height - top - (y1 - y0) * this.scale) / 2 - y0 * this.scale;
    }
    this.hooks.onView(this.scale);
    this.render();
  }

  private screenToWorld(sx: number, sy: number): Pt {
    return { x: (sx - this.ox) / this.scale, y: (sy - this.oy) / this.scale };
  }

  private worldToScreen(p: Pt): Pt {
    return { x: this.ox + p.x * this.scale, y: this.oy + p.y * this.scale };
  }

  private snap(w: Pt): Pt {
    return { x: Math.round(w.x) + 0, y: Math.round(w.y) + 0 };
  }

  private eventPos(e: PointerEvent | WheelEvent): { x: number; y: number } {
    const r = this.canvas.getBoundingClientRect();
    return { x: e.clientX - r.left, y: e.clientY - r.top };
  }

  // ------------------------------------------------------------ pointer

  private onDown(e: PointerEvent): void {
    this.canvas.setPointerCapture(e.pointerId);
    const pos = this.eventPos(e);
    this.pointers.set(e.pointerId, pos);
    if (this.pointers.size === 2) {
      this.cancelDragForGesture();
      this.pinch = { dist: this.pointerDistance() };
      return;
    }
    if (e.button === 1 || e.button === 2) {
      this.pan = pos;
      return;
    }
    const w = this.screenToWorld(pos.x, pos.y);
    const g = this.snap(w);
    this.cursor = g;
    switch (this.tool.kind) {
      case 'place': {
        const { doc } = addPart(this.history.current, this.tool.part, g, this.placeRot, this.placeFlip);
        this.commit(doc);
        break;
      }
      case 'wire':
        this.wireClick(g, e.shiftKey);
        break;
      case 'select':
        this.selectDown(w, g, e);
        break;
    }
  }

  private selectDown(w: Pt, g: Pt, e: PointerEvent): void {
    const hit = this.hitAt(w);
    const touch = e.pointerType === 'touch';
    if (hit === null) {
      if (!e.shiftKey && this.sel.parts.length + this.sel.wires.length > 0) {
        this.setSelection(NO_SELECTION);
      }
      if (touch) this.pan = this.eventPos(e);
      else this.box = { a: w, b: w };
      return;
    }
    const already =
      (hit.part !== undefined && this.sel.parts.includes(hit.part)) ||
      (hit.wire !== undefined && this.sel.wires.includes(hit.wire));
    if (!already || e.shiftKey) {
      const parts = e.shiftKey ? [...this.sel.parts] : [];
      const wires = e.shiftKey ? [...this.sel.wires] : [];
      if (hit.part !== undefined) {
        const i = parts.indexOf(hit.part);
        if (i >= 0 && e.shiftKey) parts.splice(i, 1);
        else parts.push(hit.part);
      }
      if (hit.wire !== undefined) {
        const i = wires.indexOf(hit.wire);
        if (i >= 0 && e.shiftKey) wires.splice(i, 1);
        else wires.push(hit.wire);
      }
      this.setSelection({ parts, wires });
    }
    this.drag = { start: g, doc: this.history.current, moved: false };
  }

  private onMove(e: PointerEvent): void {
    const pos = this.eventPos(e);
    if (this.pointers.has(e.pointerId)) this.pointers.set(e.pointerId, pos);
    if (this.pinch !== null && this.pointers.size === 2) {
      this.gesture();
      return;
    }
    if (this.pan !== null) {
      this.ox += pos.x - this.pan.x;
      this.oy += pos.y - this.pan.y;
      this.pan = pos;
      this.render();
      return;
    }
    const w = this.screenToWorld(pos.x, pos.y);
    const g = this.snap(w);
    if (this.cursor === null || !samePt(this.cursor, g)) {
      this.cursor = g;
      this.hooks.onCursor(g);
    }
    if (this.drag !== null) {
      const dx = g.x - this.drag.start.x;
      const dy = g.y - this.drag.start.y;
      this.drag.moved = this.drag.moved || dx !== 0 || dy !== 0;
      this.preview = moveSelection(this.drag.doc, this.sel, dx, dy);
    } else if (this.box !== null) {
      this.box.b = w;
    } else if (this.tool.kind === 'select') {
      const hit = this.hitAt(w);
      this.hover = hit ?? {};
    }
    this.render();
  }

  private onUp(e: PointerEvent): void {
    this.pointers.delete(e.pointerId);
    if (this.pointers.size < 2) this.pinch = null;
    this.pan = null;
    if (this.drag !== null) {
      const moved = this.drag.moved && this.preview !== null;
      const result = this.preview;
      this.drag = null;
      if (moved && result !== null) this.commit(result);
      else this.preview = null;
    }
    if (this.box !== null) {
      const { a, b } = this.box;
      this.box = null;
      if (Math.hypot(b.x - a.x, b.y - a.y) > 0.3) this.boxSelect(a, b, e.shiftKey);
    }
    this.render();
  }

  private cancelDragForGesture(): void {
    this.drag = null;
    this.box = null;
    this.preview = null;
    this.pan = null;
  }

  private pointerDistance(): number {
    const [a, b] = [...this.pointers.values()];
    return a === undefined || b === undefined ? 1 : Math.hypot(a.x - b.x, a.y - b.y) || 1;
  }

  private gesture(): void {
    const [a, b] = [...this.pointers.values()];
    if (a === undefined || b === undefined || this.pinch === null) return;
    const dist = this.pointerDistance();
    this.zoomAt(dist / this.pinch.dist, (a.x + b.x) / 2, (a.y + b.y) / 2);
    this.pinch.dist = dist;
  }

  private onWheel(e: WheelEvent): void {
    e.preventDefault();
    const pos = this.eventPos(e);
    if (e.ctrlKey || e.metaKey) {
      this.zoomAt(Math.exp(-e.deltaY * 0.01), pos.x, pos.y);
    } else {
      this.ox -= e.deltaX;
      this.oy -= e.deltaY;
      this.render();
    }
  }

  private boxSelect(a: Pt, b: Pt, additive: boolean): void {
    const x0 = Math.min(a.x, b.x);
    const x1 = Math.max(a.x, b.x);
    const y0 = Math.min(a.y, b.y);
    const y1 = Math.max(a.y, b.y);
    const doc = this.history.current;
    const parts = doc.parts
      .filter((p) => p.pos.x >= x0 && p.pos.x <= x1 && p.pos.y >= y0 && p.pos.y <= y1)
      .map((p) => p.id);
    const inside = (p: Pt) => p.x >= x0 && p.x <= x1 && p.y >= y0 && p.y <= y1;
    const wires = doc.wires.filter((w) => inside(w.a) && inside(w.b)).map((w) => w.id);
    this.setSelection(
      additive
        ? {
            parts: [...new Set([...this.sel.parts, ...parts])],
            wires: [...new Set([...this.sel.wires, ...wires])],
          }
        : { parts, wires },
    );
  }

  hitAt(w: Pt): { part?: string; wire?: string } | null {
    const doc = this.history.current;
    for (let i = doc.parts.length - 1; i >= 0; i--) {
      const p = doc.parts[i];
      if (p !== undefined && hitPart(p, w.x, w.y)) return { part: p.id };
    }
    const tol = Math.max(0.3, 7 / this.scale);
    let best: { id: string; d: number } | null = null;
    for (const wire of doc.wires) {
      const d = distToSegment(w.x, w.y, wire);
      if (d <= tol && (best === null || d < best.d)) best = { id: wire.id, d };
    }
    return best === null ? null : { wire: best.id };
  }

  // ------------------------------------------------------------ wiring

  private wireClick(g: Pt, shift: boolean): void {
    if (this.wireStart === null) {
      this.wireStart = g;
        this.render();
      return;
    }
    if (samePt(this.wireStart, g)) {
      this.finishWire();
      return;
    }
    const horizontalFirst = this.bendFirst(this.wireStart, g, shift);
    const doc = addWire(this.history.current, this.wireStart, g, horizontalFirst);
    const joins = this.touchesExisting(this.history.current, g);
    this.commit(doc);
    this.wireStart = joins ? null : g;
    this.render();
  }

  finishWire(): void {
    if (this.wireStart !== null) {
      this.wireStart = null;
        this.render();
    }
  }

  private bendFirst(a: Pt, b: Pt, flip: boolean): boolean {
    const auto = Math.abs(b.x - a.x) >= Math.abs(b.y - a.y);
    return flip ? !auto : auto;
  }

  /** True when `p` is a pin or lies on a wire already in the drawing. */
  private touchesExisting(doc: Doc, p: Pt): boolean {
    for (const part of doc.parts) {
      if (worldPins(part).some((q) => q.x === p.x && q.y === p.y)) return true;
    }
    return doc.wires.some(
      (w) =>
        (w.a.x === w.b.x && w.a.x === p.x && p.y >= Math.min(w.a.y, w.b.y) && p.y <= Math.max(w.a.y, w.b.y)) ||
        (w.a.y === w.b.y && w.a.y === p.y && p.x >= Math.min(w.a.x, w.b.x) && p.x <= Math.max(w.a.x, w.b.x)),
    );
  }

  // ------------------------------------------------------------ drawing

  requestRender(): void {
    this.render();
  }

  private render(): void {
    if (this.raf !== 0) return;
    this.raf = requestAnimationFrame(() => {
      this.raf = 0;
      this.draw();
    });
  }

  private draw(): void {
    const { ctx, theme: t } = this;
    ctx.setTransform(this.dpr, 0, 0, this.dpr, 0, 0);
    ctx.fillStyle = t.bg;
    ctx.fillRect(0, 0, this.width, this.height);
    this.drawGrid();
    const doc = this.doc;
    ctx.lineCap = 'round';
    ctx.lineJoin = 'round';
    for (const w of doc.wires) this.drawWire(w);
    this.drawJunctions(doc);
    for (const p of doc.parts) this.drawPart(p, false);
    this.drawPins(doc);
    this.drawOverlays();
    if (this.overlay !== null) this.overlay(ctx, this.view());
  }

  view(): View {
    return {
      scale: this.scale,
      toScreen: (p) => this.worldToScreen(p),
      font: this.font,
      theme: this.theme,
    };
  }

  private drawGrid(): void {
    const { ctx, theme: t } = this;
    const step = this.scale >= 14 ? 1 : 2;
    const x0 = Math.floor(-this.ox / this.scale / step) * step;
    const y0 = Math.floor(-this.oy / this.scale / step) * step;
    const x1 = Math.ceil((this.width - this.ox) / this.scale);
    const y1 = Math.ceil((this.height - this.oy) / this.scale);
    ctx.fillStyle = t.grid;
    for (let x = x0; x <= x1; x += step) {
      for (let y = y0; y <= y1; y += step) {
        ctx.fillRect(this.ox + x * this.scale - 0.5, this.oy + y * this.scale - 0.5, 1, 1);
      }
    }
  }

  private drawWire(w: Wire): void {
    const { ctx, theme: t } = this;
    const selected = this.sel.wires.includes(w.id);
    const hovered = this.hover.wire === w.id;
    const a = this.worldToScreen(w.a);
    const b = this.worldToScreen(w.b);
    ctx.strokeStyle = selected || hovered ? t.accent : (this.wireColor?.(w) ?? t.wire);
    const live = this.wireColor !== null && this.wireColor(w) !== null;
    ctx.lineWidth = selected || live ? 2 : 1.5;
    ctx.beginPath();
    ctx.moveTo(a.x, a.y);
    ctx.lineTo(b.x, b.y);
    ctx.stroke();
  }

  private drawJunctions(doc: Doc): void {
    const { ctx, theme: t } = this;
    const degree = new Map<string, { p: Pt; n: number }>();
    const bump = (p: Pt, by: number) => {
      const k = ptKey(p);
      const e = degree.get(k) ?? { p, n: 0 };
      e.n += by;
      degree.set(k, e);
    };
    const points: Pt[] = [];
    for (const w of doc.wires) {
      bump(w.a, 1);
      bump(w.b, 1);
      points.push(w.a, w.b);
    }
    for (const part of doc.parts) {
      for (const q of worldPins(part)) {
        bump({ x: q.x, y: q.y }, 1);
        points.push({ x: q.x, y: q.y });
      }
    }
    for (const w of doc.wires) {
      for (const p of points) {
        if (samePt(p, w.a) || samePt(p, w.b)) continue;
        const inside =
          (w.a.x === w.b.x && p.x === w.a.x && p.y > Math.min(w.a.y, w.b.y) && p.y < Math.max(w.a.y, w.b.y)) ||
          (w.a.y === w.b.y && p.y === w.a.y && p.x > Math.min(w.a.x, w.b.x) && p.x < Math.max(w.a.x, w.b.x));
        if (inside) bump(p, 2);
      }
    }
    ctx.fillStyle = t.wire;
    for (const { p, n } of degree.values()) {
      if (n < 3) continue;
      const s = this.worldToScreen(p);
      ctx.beginPath();
      ctx.arc(s.x, s.y, 3, 0, Math.PI * 2);
      ctx.fill();
    }
  }

  private drawPart(part: Part, ghost: boolean): void {
    const { ctx, theme: t } = this;
    const sym = SYMBOLS[part.kind];
    const selected = this.sel.parts.includes(part.id);
    const hovered = this.hover.part === part.id;
    const color = ghost ? t.accent : selected || hovered ? t.accent : t.part;
    if (selected && !ghost) {
      const b = partBounds(part);
      const a = this.worldToScreen({ x: b.x0, y: b.y0 });
      const c = this.worldToScreen({ x: b.x1, y: b.y1 });
      ctx.fillStyle = t.accentTint;
      ctx.fillRect(a.x, a.y, c.x - a.x, c.y - a.y);
    }
    const s = this.worldToScreen(part.pos);
    ctx.save();
    ctx.translate(s.x, s.y);
    ctx.rotate((part.rot * Math.PI) / 2);
    ctx.scale((part.flip ? -1 : 1) * this.scale, this.scale);
    ctx.lineWidth = 1.5 / this.scale;
    ctx.strokeStyle = color;
    ctx.globalAlpha = ghost ? 0.7 : 1;
    for (const d of sym.paths) ctx.stroke(path2d(d));
    for (const c of sym.circles) {
      ctx.beginPath();
      ctx.arc(c.cx, c.cy, c.r, 0, Math.PI * 2);
      ctx.stroke();
    }
    ctx.restore();
    ctx.globalAlpha = 1;
    this.drawPartText(part, color, ghost);
  }

  private drawPartText(part: Part, color: string, ghost: boolean): void {
    const { ctx, theme: t } = this;
    const px = Math.max(10, Math.min(13, this.scale * 0.55));
    ctx.font = `${px}px ${this.font}`;
    ctx.textBaseline = 'middle';
    if (part.kind === 'LABEL') {
      const s = this.worldToScreen(part.pos);
      ctx.fillStyle = ghost ? color : t.text;
      // Turned half way round, the label reads to the left of its pin.
      const left = part.rot === 2;
      ctx.textAlign = left ? 'right' : 'left';
      ctx.fillText(part.props['text'] ?? '', s.x + (left ? -0.75 : 0.75) * this.scale, s.y);
      return;
    }
    if (part.kind === 'GND') return;
    // Zoomed far out there is no room for text: names first, then nothing.
    if (this.scale < 9) return;
    const detail = describePart(part);
    const name = detail.name;
    const value = this.scale < 14 ? '' : detail.value;
    const pins = worldPins(part);
    const xs = pins.map((p) => p.x);
    const ys = pins.map((p) => p.y);
    const horizontal = Math.max(...xs) - Math.min(...xs) >= Math.max(...ys) - Math.min(...ys);
    const multi = pins.length > 2;
    const sym = SYMBOLS[part.kind];
    ctx.fillStyle = ghost ? color : t.textDim;
    if (sym.tag !== undefined) {
      const c = this.worldToScreen(part.pos);
      ctx.textAlign = 'center';
      ctx.fillStyle = color;
      ctx.fillText(sym.tag, c.x, c.y);
      ctx.fillStyle = ghost ? color : t.textDim;
    }
    if (part.kind === 'PROBE') {
      const c = this.worldToScreen({ x: part.pos.x + 1.5, y: part.pos.y - 1.05 });
      ctx.textAlign = 'left';
      ctx.fillStyle = selectedColor(this.sel.parts.includes(part.id), t, ghost, t.text);
      ctx.fillText(name, c.x, c.y);
      return;
    }
    if (horizontal && !multi) {
      const c = this.worldToScreen({ x: part.pos.x, y: part.pos.y });
      ctx.textAlign = 'center';
      ctx.fillStyle = selectedColor(this.sel.parts.includes(part.id), t, ghost, t.text);
      ctx.fillText(name, c.x, c.y - 1.45 * this.scale);
      ctx.fillStyle = ghost ? color : t.textDim;
      ctx.fillText(value, c.x, c.y + 1.55 * this.scale);
    } else {
      const round = part.kind === 'V' || part.kind === 'I';
      const anchor = multi ? Math.max(...xs) + 0.6 : part.pos.x + (round ? 1.5 : 1.1);
      const c = this.worldToScreen({ x: anchor, y: part.pos.y });
      ctx.textAlign = 'left';
      ctx.fillStyle = selectedColor(this.sel.parts.includes(part.id), t, ghost, t.text);
      ctx.fillText(name, c.x, c.y - 0.45 * this.scale);
      ctx.fillStyle = ghost ? color : t.textDim;
      ctx.fillText(value, c.x, c.y + 0.6 * this.scale);
    }
  }

  private drawPins(doc: Doc): void {
    const { ctx, theme: t } = this;
    const show = this.tool.kind === 'wire' || this.wireStart !== null;
    const ex = show ? extract(doc) : null;
    for (const part of doc.parts) {
      for (const q of worldPins(part)) {
        const s = this.worldToScreen({ x: q.x, y: q.y });
        const net = ex?.netOfPin.get(`${part.id}:${q.index}`);
        const lone = net !== undefined && (ex?.pinCount[net] ?? 0) <= 1;
        if (!show && !this.sel.parts.includes(part.id)) continue;
        ctx.strokeStyle = lone ? t.warn : t.accent;
        ctx.lineWidth = 1.5;
        ctx.beginPath();
        ctx.arc(s.x, s.y, 3.5, 0, Math.PI * 2);
        ctx.stroke();
      }
    }
  }

  private drawOverlays(): void {
    const { ctx, theme: t } = this;
    if (this.tool.kind === 'place' && this.cursor !== null) {
      const ghost: Part = {
        id: '#ghost',
        kind: this.tool.part,
        pos: this.cursor,
        rot: this.placeRot,
        flip: this.placeFlip,
        props: {},
      };
      this.drawPart(ghost, true);
    }
    if (this.tool.kind === 'wire' && this.cursor !== null) {
      const c = this.worldToScreen(this.cursor);
      ctx.strokeStyle = t.accent;
      ctx.lineWidth = 1.5;
      ctx.beginPath();
      ctx.arc(c.x, c.y, 4.5, 0, Math.PI * 2);
      ctx.stroke();
      if (this.wireStart !== null) {
        const hf = this.bendFirst(this.wireStart, this.cursor, false);
        const corner = hf ? { x: this.cursor.x, y: this.wireStart.y } : { x: this.wireStart.x, y: this.cursor.y };
        const a = this.worldToScreen(this.wireStart);
        const m = this.worldToScreen(corner);
        ctx.setLineDash([4, 3]);
        ctx.beginPath();
        ctx.moveTo(a.x, a.y);
        ctx.lineTo(m.x, m.y);
        ctx.lineTo(c.x, c.y);
        ctx.stroke();
        ctx.setLineDash([]);
      }
    }
    if (this.box !== null) {
      const a = this.worldToScreen(this.box.a);
      const b = this.worldToScreen(this.box.b);
      ctx.fillStyle = t.accentTint;
      ctx.fillRect(Math.min(a.x, b.x), Math.min(a.y, b.y), Math.abs(b.x - a.x), Math.abs(b.y - a.y));
      ctx.strokeStyle = t.accent;
      ctx.lineWidth = 1;
      ctx.strokeRect(Math.min(a.x, b.x) + 0.5, Math.min(a.y, b.y) + 0.5, Math.abs(b.x - a.x), Math.abs(b.y - a.y));
    }
  }

  /** Accessible summary of what is selected, for the status line. */
  describeSelection(): string {
    const n = this.sel.parts.length + this.sel.wires.length;
    if (n === 0) return 'nothing selected';
    if (this.sel.parts.length === 1 && this.sel.wires.length === 0) {
      const p = this.history.current.parts.find((x) => x.id === this.sel.parts[0]);
      return p === undefined ? '1 selected' : PART_TITLE[p.kind];
    }
    return `${n} selected`;
  }
}

export interface View {
  scale: number;
  toScreen(p: Pt): Pt;
  font: string;
  theme: Theme;
}

function selectedColor(selected: boolean, t: Theme, ghost: boolean, normal: string): string {
  return selected || ghost ? t.accent : normal;
}

/** Name and value text shown next to a part. */
export function describePart(part: Part): { name: string; value: string } {
  const p = part.props;
  const name = p['name'] ?? '';
  switch (part.kind) {
    case 'R':
    case 'C':
    case 'L':
    case 'E':
    case 'G':
      return { name, value: p['value'] ?? '' };
    case 'F':
    case 'H':
      return { name, value: `${p['value'] ?? ''} x ${p['ctrl'] ?? ''}` };
    case 'V':
    case 'I':
      return { name, value: p['src'] ?? '' };
    case 'D':
    case 'NPN':
    case 'PNP':
      return { name, value: p['model'] ?? '' };
    case 'NMOS':
    case 'PMOS':
      return { name, value: `${p['model'] ?? ''} ${p['w'] ?? ''}/${p['l'] ?? ''}` };
    case 'PROBE':
      return { name, value: '' };
    default:
      return { name: '', value: '' };
  }
}
