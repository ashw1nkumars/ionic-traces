import '@fontsource-variable/geist-mono';
import '@fontsource-variable/geist';
import './tokens.css';
import './app.css';
import { EXAMPLES } from './examples';
import { loadText, parseSchematic, saveSchematic } from './model/file';
import { exportNetlist } from './model/netlist';
import type { Doc } from './model/types';
import { clear, download, h } from './ui/dom';
import { Editor, type Tool } from './ui/editor';
import { icon } from './ui/icons';
import { Inspector } from './ui/inspector';
import { Dock } from './ui/dock';
import { LiveView } from './live/view';
import { buildPalette, toolForKey } from './ui/palette';

const STORAGE_KEY = 'ionic-traces:schematic';

function byId<T extends HTMLElement>(id: string): T {
  const el = document.getElementById(id);
  if (el === null) throw new Error(`missing #${id}`);
  return el as T;
}

const canvas = byId<HTMLCanvasElement>('canvas');
const topbar = byId('topbar');
const paletteRoot = byId('palette');
const inspectorRoot = byId('inspector');
const statusRoot = byId('status');
const hud = byId('hud');
const empty = byId('empty');
const toastEl = byId('toast');
const dockRoot = byId('dock');

let toastTimer = 0;
function toast(message: string): void {
  toastEl.textContent = message;
  toastEl.dataset['show'] = 'true';
  window.clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => {
    toastEl.dataset['show'] = 'false';
  }, 4200);
}

// ---------------------------------------------------------------- status

const selText = h('span', { class: 'grow' }, 'nothing selected');
const warnText = h('span', { class: 'warncount' });
const cursorText = h('span', {}, '');
const zoomText = h('span', {}, '');
statusRoot.append(selText, warnText, cursorText, zoomText);

// ---------------------------------------------------------------- editor

let setPaletteTool: (t: Tool) => void = () => undefined;
const refs: { inspector: Inspector | null; live: LiveView | null } = { inspector: null, live: null };

function refreshEmpty(doc: Doc): void {
  const isEmpty = doc.parts.length === 0 && doc.wires.length === 0;
  empty.hidden = !isEmpty;
  if (isEmpty && empty.childElementCount === 0) {
    empty.appendChild(
      h(
        'p',
        {},
        'An empty sheet. Pick a part from the rail or press ',
        h('kbd', {}, '1'),
        ' for a resistor, ',
        h('kbd', {}, 'W'),
        ' to draw wires, ',
        h('kbd', {}, 'G'),
        ' for ground.',
      ),
    );
  }
}

let saveTimer = 0;
const editor = new Editor(canvas, {
  onChange(doc) {
    refreshEmpty(doc);
    refs.inspector?.docChanged();
    refs.live?.docChanged(doc);
    undoBtn.disabled = !editor.canUndo;
    redoBtn.disabled = !editor.canRedo;
    window.clearTimeout(saveTimer);
    saveTimer = window.setTimeout(() => {
      try {
        localStorage.setItem(STORAGE_KEY, saveSchematic(doc));
      } catch {
        // Storage can be full or blocked; the drawing is still on screen.
      }
    }, 400);
  },
  onSelection() {
    refs.inspector?.render();
    selText.textContent = editor.describeSelection();
  },
  onTool(tool) {
    setPaletteTool(tool);
    const label =
      tool.kind === 'select' ? 'select' : tool.kind === 'wire' ? 'wire: click to start, double-click to end' : `place ${tool.part}: click to drop, Space rotates, Esc stops`;
    selText.textContent = label;
  },
  onCursor(pt) {
    cursorText.textContent = pt === null ? '' : `x ${pt.x}  y ${pt.y}`;
  },
  onView(scale) {
    zoomText.textContent = `${Math.round((scale / 22) * 100)}%`;
  },
});

refs.inspector = new Inspector(inspectorRoot, editor, () => fileButtons('row only-narrow-block'), (n) => {
  warnText.textContent = n === 0 ? '' : `${n} ${n === 1 ? 'warning' : 'warnings'}`;
});
setPaletteTool = buildPalette(paletteRoot, editor);

const dock = new Dock(dockRoot, {
  onPause: (paused) => refs.live?.setPaused(paused),
  onSpeed: (scale) => refs.live?.setSpeed(scale),
  onRun: () => refs.live?.runAnalysis(),
});
refs.live = new LiveView(editor, dock, { toast, analysisShown: () => undefined });

// ---------------------------------------------------------------- top bar

function iconButton(name: string, label: string, run: () => void, extra = ''): HTMLButtonElement {
  const b = h('button', { class: `btn ${extra}`.trim(), type: 'button', 'aria-label': label, title: label }, icon(name));
  b.addEventListener('click', run);
  return b;
}

const undoBtn = iconButton('undo', 'Undo (Ctrl+Z)', () => editor.undo(), 'ghost');
const redoBtn = iconButton('redo', 'Redo (Ctrl+Shift+Z)', () => editor.redo(), 'ghost');
undoBtn.disabled = true;
redoBtn.disabled = true;

const fileInput = h('input', { type: 'file', accept: '.cir,.sp,.net,.txt,.json', class: 'sr-only', tabindex: '-1' });
fileInput.addEventListener('change', async () => {
  const file = fileInput.files?.[0];
  fileInput.value = '';
  if (file === undefined) return;
  openText(await file.text(), file.name);
});

function openText(text: string, name: string): void {
  const { doc, warnings } = loadText(text);
  refs.live?.newCircuit();
  editor.load(doc);
  toast(warnings.length === 0 ? `opened ${name}` : `opened ${name} with ${warnings.length} notes: ${warnings[0] ?? ''}`);
}

function exportName(doc: Doc, ext: string): string {
  const base = doc.title.trim().toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '');
  return `${base || 'circuit'}.${ext}`;
}

const examples = h('select', { class: 'field-select', 'aria-label': 'Examples' }, h('option', { value: '' }, 'Examples'));
for (const ex of EXAMPLES) examples.appendChild(h('option', { value: ex.id }, ex.title));
examples.addEventListener('change', () => {
  const ex = EXAMPLES.find((e) => e.id === examples.value);
  examples.value = '';
  if (ex !== undefined) {
    refs.live?.newCircuit();
    dock.show('scope');
    editor.load(ex.build());
  }
});

function fileButtons(cls: string): HTMLElement {
  return h(
    'div',
    { class: cls },
    iconButton('import', 'Import a netlist or schematic', () => fileInput.click()),
    iconButton('export', 'Export netlist (.cir)', () => {
      const { text, warnings } = exportNetlist(editor.doc);
      download(exportName(editor.doc, 'cir'), text, 'text/plain');
      if (warnings.length > 0) toast(`exported with ${warnings.length} warnings`);
    }),
    iconButton('save', 'Save schematic (.json)', () =>
      download(exportName(editor.doc, 'json'), saveSchematic(editor.doc), 'application/json'),
    ),
  );
}

const inspectorToggle = iconButton('panel', 'Inspector', () => {
  const open = inspectorRoot.dataset['open'] !== 'true';
  inspectorRoot.dataset['open'] = String(open);
  inspectorToggle.setAttribute('aria-pressed', String(open));
}, 'only-narrow');
inspectorToggle.setAttribute('aria-pressed', 'false');

topbar.append(
  h(
    'div',
    { class: 'brand' },
    (() => {
      const svg = icon('chart');
      return svg;
    })(),
    h('span', {}, 'ionic-traces'),
  ),
  examples,
  h('div', { class: 'spacer' }),
  h('div', { class: 'group' }, undoBtn, redoBtn),
  fileButtons('group hide-narrow'),
  inspectorToggle,
  fileInput,
);

hud.append(
  iconButton('minus', 'Zoom out (-)', () => editor.zoomBy(1 / 1.25)),
  iconButton('plus', 'Zoom in (+)', () => editor.zoomBy(1.25)),
  iconButton('fit', 'Fit to window (Home)', () => editor.fit()),
);

// ---------------------------------------------------------------- keyboard

window.addEventListener('keydown', (e) => {
  const target = e.target as HTMLElement | null;
  const typing = target !== null && ['INPUT', 'TEXTAREA', 'SELECT'].includes(target.tagName);
  const mod = e.ctrlKey || e.metaKey;
  if (mod && !typing) {
    const k = e.key.toLowerCase();
    if (k === 'z') {
      e.preventDefault();
      if (e.shiftKey) editor.redo();
      else editor.undo();
    } else if (k === 'y') {
      e.preventDefault();
      editor.redo();
    } else if (k === 'a') {
      e.preventDefault();
      editor.selectAll();
    }
    return;
  }
  if (typing || e.altKey) return;
  if (e.key === 'Escape') {
    editor.cancelAction();
  } else if (e.key === 'Delete' || e.key === 'Backspace') {
    e.preventDefault();
    editor.deleteSelected();
  } else if (e.key === 'Enter') {
    editor.finishWire();
  } else if (e.key === ' ' && target?.tagName !== 'BUTTON') {
    e.preventDefault();
    editor.rotateSelected();
  } else if (e.key.toLowerCase() === 'r' && !e.shiftKey) {
    refs.live?.runAnalysis();
  } else if (e.key === 'Home') {
    editor.fit();
  } else if (e.key === '+' || e.key === '=') {
    editor.zoomBy(1.25);
  } else if (e.key === '-') {
    editor.zoomBy(1 / 1.25);
  } else if (e.key.toLowerCase() === 'f' && !e.shiftKey) {
    editor.flipSelected();
  } else {
    const tool = toolForKey(e.key);
    if (tool !== null) editor.setTool(tool);
  }
});

// ---------------------------------------------------------------- start

function start(): void {
  let doc: Doc | null = null;
  try {
    const saved = localStorage.getItem(STORAGE_KEY);
    if (saved !== null) doc = parseSchematic(saved);
  } catch {
    doc = null;
  }
  refs.live?.newCircuit();
  editor.load(doc ?? (EXAMPLES[0]?.build() as Doc));
  setPaletteTool({ kind: 'select' });
  clear(selText);
  selText.textContent = 'nothing selected';
}

start();
