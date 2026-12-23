import { PART_TITLE } from '../model/defaults';
import { exportNetlist } from '../model/netlist';
import { flipPart, rotatePart, updateProps, type Selection } from '../model/ops';
import type { Doc, Part } from '../model/types';
import { clear, h } from './dom';
import { icon } from './icons';
import type { Editor } from './editor';

interface FieldSpec {
  key: string;
  label: string;
  help?: string;
  list?: boolean;
}

const FIELDS: Record<Part['kind'], FieldSpec[]> = {
  R: [{ key: 'value', label: 'Resistance', help: 'ohms, such as 4.7k' }],
  C: [
    { key: 'value', label: 'Capacitance', help: 'farads, such as 100n' },
    { key: 'ic', label: 'Initial voltage', help: 'optional, used with uic' },
  ],
  L: [
    { key: 'value', label: 'Inductance', help: 'henries, such as 10m' },
    { key: 'ic', label: 'Initial current', help: 'optional, used with uic' },
  ],
  V: [{ key: 'src', label: 'Source', help: 'DC 5, SIN(0 1 1k), PULSE(0 5 0 1n 1n 5m 10m), AC 1' }],
  I: [{ key: 'src', label: 'Source', help: 'DC 1m, SIN(0 1m 1k), PULSE(...)' }],
  D: [{ key: 'model', label: 'Model', list: true }],
  NPN: [{ key: 'model', label: 'Model', list: true }],
  PNP: [{ key: 'model', label: 'Model', list: true }],
  NMOS: [
    { key: 'model', label: 'Model', list: true },
    { key: 'w', label: 'Width' },
    { key: 'l', label: 'Length' },
  ],
  PMOS: [
    { key: 'model', label: 'Model', list: true },
    { key: 'w', label: 'Width' },
    { key: 'l', label: 'Length' },
  ],
  E: [{ key: 'value', label: 'Voltage gain' }],
  G: [{ key: 'value', label: 'Transconductance', help: 'siemens, such as 1m' }],
  F: [
    { key: 'ctrl', label: 'Controlling source', help: 'name of a voltage source, such as V1' },
    { key: 'value', label: 'Current gain' },
  ],
  H: [
    { key: 'ctrl', label: 'Controlling source', help: 'name of a voltage source, such as V1' },
    { key: 'value', label: 'Transresistance', help: 'ohms' },
  ],
  GND: [],
  PROBE: [{ key: 'name', label: 'Name' }],
  LABEL: [{ key: 'text', label: 'Net name', help: 'pins with the same label are connected' }],
};

function modelNames(models: string): string[] {
  return models
    .split('\n')
    .map((l) => /^\s*\.model\s+(\S+)/i.exec(l)?.[1])
    .filter((n): n is string => n !== undefined);
}

export class Inspector {
  /** Set while the inspector itself is committing, so typing keeps focus. */
  private busy = false;
  private checks = h('div');
  private netlist = h('pre');

  constructor(
    private readonly root: HTMLElement,
    private readonly editor: Editor,
    private readonly fileSection: () => HTMLElement,
    private readonly onWarnings: (n: number) => void,
  ) {}

  /** Called for every document change. */
  docChanged(): void {
    if (this.busy) this.updateChecks();
    else this.render();
  }

  private commit(doc: Doc, key: string): void {
    this.busy = true;
    this.editor.commit(doc, key);
    this.busy = false;
  }

  private field(
    spec: { id: string; label: string; help?: string | undefined; multiline?: boolean },
    value: string,
    onInput: (v: string) => void,
    list?: string,
  ): HTMLElement {
    const id = `f-${spec.id}`;
    const input = spec.multiline
      ? h('textarea', { id, spellcheck: 'false', rows: '5' })
      : h('input', { id, type: 'text', spellcheck: 'false', autocomplete: 'off', ...(list ? { list } : {}) });
    input.value = value;
    input.addEventListener('input', () => onInput(input.value));
    return h(
      'div',
      { class: 'field' },
      h('label', { for: id }, spec.label),
      input,
      spec.help ? h('span', { class: 'help' }, spec.help) : null,
    );
  }

  render(): void {
    clear(this.root);
    const sel = this.editor.selection;
    const doc = this.editor.doc;
    const single = sel.parts.length === 1 && sel.wires.length === 0 ? doc.parts.find((p) => p.id === sel.parts[0]) : undefined;
    if (single !== undefined) this.root.appendChild(this.partSection(single, doc));
    else if (sel.parts.length + sel.wires.length > 0) this.root.appendChild(this.multiSection(sel));
    else this.root.appendChild(this.docSection(doc));
    this.root.appendChild(this.checksSection());
    const file = h('section', { class: 'section only-narrow-block' }, h('h3', {}, 'File'), this.fileSection());
    this.root.appendChild(file);
    this.updateChecks();
  }

  private partSection(part: Part, doc: Doc): HTMLElement {
    const sec = h('section', { class: 'section' });
    sec.appendChild(h('h2', {}, 'Part'));
    sec.appendChild(h('div', { class: 'title' }, PART_TITLE[part.kind]));
    if (part.kind !== 'GND' && part.kind !== 'LABEL' && part.kind !== 'PROBE') {
      sec.appendChild(
        this.field({ id: 'name', label: 'Name' }, part.props['name'] ?? '', (v) =>
          this.commit(updateProps(this.editor.doc, part.id, { name: v }), `${part.id}:name`),
        ),
      );
    }
    const names = modelNames(doc.models);
    for (const f of FIELDS[part.kind]) {
      sec.appendChild(
        this.field(
          { id: f.key, label: f.label, help: f.help },
          part.props[f.key] ?? '',
          (v) => this.commit(updateProps(this.editor.doc, part.id, { [f.key]: v }), `${part.id}:${f.key}`),
          f.list ? 'model-names' : undefined,
        ),
      );
    }
    const dl = h('datalist', { id: 'model-names' });
    for (const n of names) dl.appendChild(h('option', { value: n }));
    sec.appendChild(dl);
    sec.appendChild(this.actions(part.id));
    return sec;
  }

  private actions(id: string): HTMLElement {
    const btn = (name: string, label: string, run: () => void) => {
      const b = h('button', { class: 'btn', type: 'button', 'aria-label': label, title: label }, icon(name));
      b.addEventListener('click', run);
      return b;
    };
    return h(
      'div',
      { class: 'row' },
      btn('rotate', 'Rotate (Space)', () => this.editor.commit(rotatePart(this.editor.doc, id))),
      btn('flip', 'Flip (F)', () => this.editor.commit(flipPart(this.editor.doc, id))),
      btn('trash', 'Delete (Del)', () => this.editor.deleteSelected()),
    );
  }

  private multiSection(sel: Selection): HTMLElement {
    const sec = h('section', { class: 'section' });
    sec.appendChild(h('h2', {}, 'Selection'));
    sec.appendChild(h('div', { class: 'title' }, `${sel.parts.length} parts, ${sel.wires.length} wires`));
    const del = h('button', { class: 'btn', type: 'button' }, icon('trash'), 'Delete');
    del.addEventListener('click', () => this.editor.deleteSelected());
    sec.appendChild(del);
    return sec;
  }

  private docSection(doc: Doc): HTMLElement {
    const sec = h('section', { class: 'section' });
    sec.appendChild(h('h2', {}, 'Circuit'));
    const set = (patch: Partial<Doc>, key: string) => this.commit({ ...this.editor.doc, ...patch }, key);
    sec.appendChild(this.field({ id: 'title', label: 'Title' }, doc.title, (v) => set({ title: v }, 'doc:title')));
    sec.appendChild(
      this.field(
        { id: 'models', label: 'Model cards', help: 'one .model card per line', multiline: true },
        doc.models,
        (v) => set({ models: v }, 'doc:models'),
      ),
    );
    sec.appendChild(
      this.field(
        { id: 'directives', label: 'Analysis and options', help: '.tran 10u 5m, .ac dec 20 10 1meg, .ic v(out)=1', multiline: true },
        doc.directives,
        (v) => set({ directives: v }, 'doc:directives'),
      ),
    );
    return sec;
  }

  private checksSection(): HTMLElement {
    const sec = h('section', { class: 'section' });
    sec.appendChild(h('h3', {}, 'Checks'));
    this.checks = h('div');
    sec.appendChild(this.checks);
    const details = h('details', { class: 'netlist' }, h('summary', {}, 'Netlist'));
    this.netlist = h('pre');
    details.appendChild(this.netlist);
    sec.appendChild(details);
    return sec;
  }

  updateChecks(): void {
    const { text, warnings } = exportNetlist(this.editor.doc);
    this.netlist.textContent = text;
    clear(this.checks);
    const ul = h('ul', { class: 'checks' });
    if (warnings.length === 0) ul.appendChild(h('li', { class: 'ok' }, 'netlist extracted'));
    for (const w of warnings) ul.appendChild(h('li', { class: 'warn' }, w));
    this.checks.appendChild(ul);
    this.onWarnings(warnings.length);
  }
}
