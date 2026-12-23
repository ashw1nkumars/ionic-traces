import { onSegment, type Extraction, pinKey } from '../model/extract';
import { worldPins } from '../model/geometry';
import type { Doc, Part, Pt } from '../model/types';
import { ptKey, samePt } from '../model/types';

export interface FlowEdge {
  a: Pt;
  b: Pt;
  wire: string;
}

/** Current anchors for the virtual ground return of a net that spans several drawn pieces. */
const ANCHORS = new Set(['GND', 'LABEL']);

/**
 * The wires of a drawing split into elementary edges, with a spanning tree
 * per connected piece so branch currents can be spread along the wires.
 *
 * Every part pin injects the current it pushes into the wiring. Walking the
 * tree from the leaves, the flow on an edge is the sum of the injections
 * behind it, which is Kirchhoff's current law applied piece by piece.
 */
export class FlowNetwork {
  readonly edges: FlowEdge[] = [];
  /** Net index of each edge, `-1` for wiring that touches no pin. */
  readonly edgeNet: number[] = [];
  readonly netOfWire = new Map<string, number>();

  private readonly pointIndex = new Map<string, number>();
  private readonly points: Pt[] = [];
  /** Pin points: part, pin index and the point they sit on. */
  private readonly pins: { part: Part; index: number; node: number }[] = [];
  private order: number[] = [];
  private parent: number[] = [];
  /** Edge joining a node to its parent, and +1 when it runs parent to node. */
  private parentEdge: number[] = [];
  private parentSign: number[] = [];
  /** Anchor node of each component, where the leftover current returns. */
  private anchors: number[] = [];
  private component: number[] = [];
  private inj: Float64Array = new Float64Array(0);

  constructor(doc: Doc, ex: Extraction) {
    const node = (p: Pt): number => {
      const k = ptKey(p);
      let i = this.pointIndex.get(k);
      if (i === undefined) {
        i = this.points.length;
        this.pointIndex.set(k, i);
        this.points.push({ x: p.x, y: p.y });
      }
      return i;
    };
    for (const w of doc.wires) {
      node(w.a);
      node(w.b);
    }
    for (const part of doc.parts) {
      for (const wp of worldPins(part)) {
        this.pins.push({ part, index: wp.index, node: node({ x: wp.x, y: wp.y }) });
      }
    }

    // Split wires at every point that lies on them.
    const seen = new Set<string>();
    const adj: { to: number; edge: number }[][] = this.points.map(() => []);
    for (const w of doc.wires) {
      const on = this.points.filter((p) => onSegment(p, w));
      const horizontal = w.a.y === w.b.y;
      on.sort((p, q) => (horizontal ? p.x - q.x : p.y - q.y));
      for (let k = 0; k + 1 < on.length; k++) {
        const p = on[k];
        const q = on[k + 1];
        if (p === undefined || q === undefined || samePt(p, q)) continue;
        const key = `${ptKey(p)}|${ptKey(q)}`;
        if (seen.has(key)) continue;
        seen.add(key);
        const e = this.edges.length;
        this.edges.push({ a: p, b: q, wire: w.id });
        adj[node(p)]?.push({ to: node(q), edge: e });
        adj[node(q)]?.push({ to: node(p), edge: e });
      }
    }

    // Components, spanning trees and the net of each piece.
    const n = this.points.length;
    this.parent = new Array<number>(n).fill(-1);
    this.parentEdge = new Array<number>(n).fill(-1);
    this.parentSign = new Array<number>(n).fill(0);
    this.component = new Array<number>(n).fill(-1);
    const compNet: number[] = [];
    const anchorPoint = new Map<number, number>();
    for (const pin of this.pins) {
      if (ANCHORS.has(pin.part.kind)) anchorPoint.set(pin.node, pin.node);
    }
    const visited = new Array<boolean>(n).fill(false);
    const start = (root: number, comp: number) => {
      const queue = [root];
      visited[root] = true;
      this.component[root] = comp;
      for (let head = 0; head < queue.length; head++) {
        const u = queue[head] as number;
        this.order.push(u);
        for (const { to, edge } of adj[u] ?? []) {
          if (visited[to]) continue;
          visited[to] = true;
          this.component[to] = comp;
          this.parent[to] = u;
          this.parentEdge[to] = edge;
          const e = this.edges[edge] as FlowEdge;
          this.parentSign[to] = samePt(e.a, this.points[u] as Pt) ? 1 : -1;
          queue.push(to);
        }
      }
    };
    // Roots prefer anchor points so leftover current returns through them.
    const roots = [...anchorPoint.keys(), ...this.points.map((_, i) => i)];
    for (const r of roots) {
      if (visited[r]) continue;
      const comp = compNet.length;
      compNet.push(-1);
      this.anchors.push(anchorPoint.has(r) ? r : -1);
      start(r, comp);
    }
    for (const pin of this.pins) {
      const comp = this.component[pin.node] as number;
      const net = ex.netOfPin.get(pinKey(pin.part.id, pin.index));
      if (net !== undefined && compNet[comp] === -1) compNet[comp] = net;
      if (ANCHORS.has(pin.part.kind) && this.anchors[comp] === -1) this.anchors[comp] = pin.node;
    }
    this.edges.forEach((e, i) => {
      const comp = this.component[node(e.a)] as number;
      this.edgeNet[i] = compNet[comp] ?? -1;
      void i;
    });
    for (const w of doc.wires) {
      const comp = this.component[node(w.a)] as number;
      this.netOfWire.set(w.id, compNet[comp] ?? -1);
    }
    this.inj = new Float64Array(n);
  }

  /**
   * Fills `out` with the current on each edge, positive from `a` to `b`.
   * `into(part, pin)` is the current flowing into the part at that pin.
   */
  solve(into: (part: Part, pinIndex: number) => number, out: Float64Array): void {
    this.inj.fill(0);
    for (const pin of this.pins) {
      this.inj[pin.node] = (this.inj[pin.node] ?? 0) - into(pin.part, pin.index);
    }
    // Whatever a piece does not balance returns through its ground or label.
    const total = new Float64Array(this.anchors.length);
    for (let u = 0; u < this.inj.length; u++) {
      const c = this.component[u] as number;
      total[c] = (total[c] ?? 0) + (this.inj[u] ?? 0);
    }
    total.forEach((t, c) => {
      const a = this.anchors[c] ?? -1;
      if (a >= 0) this.inj[a] = (this.inj[a] ?? 0) - t;
    });
    out.fill(0);
    const sub = Float64Array.from(this.inj);
    for (let k = this.order.length - 1; k >= 0; k--) {
      const u = this.order[k] as number;
      const p = this.parent[u] as number;
      if (p < 0) continue;
      const flowUp = sub[u] ?? 0; // current leaving u's subtree toward the parent
      sub[p] = (sub[p] ?? 0) + flowUp;
      // Positive on the edge means from a to b; parentSign is +1 when a is the parent.
      const e = this.parentEdge[u] as number;
      out[e] = -flowUp * (this.parentSign[u] as number);
    }
  }
}
