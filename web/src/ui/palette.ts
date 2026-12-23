import type { PartKind } from '../model/types';
import { PART_TITLE } from '../model/defaults';
import { h } from './dom';
import { icon } from './icons';
import { iconSvg } from './symbols';
import type { Editor, Tool } from './editor';

interface Item {
  tool: Tool;
  label: string;
  key: string | null;
  icon: () => SVGSVGElement;
}

function part(kind: PartKind, key: string | null): Item {
  return { tool: { kind: 'place', part: kind }, label: PART_TITLE[kind], key, icon: () => iconSvg(kind) };
}

const SEP = 'sep';

export const PALETTE: (Item | typeof SEP)[] = [
  { tool: { kind: 'select' }, label: 'Select', key: 'Esc', icon: () => icon('select') },
  { tool: { kind: 'wire' }, label: 'Wire', key: 'W', icon: () => icon('wire') },
  SEP,
  part('R', '1'),
  part('C', '2'),
  part('L', '3'),
  part('V', '4'),
  part('I', '5'),
  part('D', '6'),
  part('NPN', '7'),
  part('PNP', '8'),
  part('NMOS', '9'),
  part('PMOS', '0'),
  SEP,
  part('E', 'E'),
  part('G', null),
  part('F', null),
  part('H', null),
  SEP,
  part('GND', 'G'),
  part('PROBE', 'P'),
  part('LABEL', 'N'),
];

/** Key to tool lookup for the keyboard handler. */
export function toolForKey(key: string): Tool | null {
  const k = key.toLowerCase();
  for (const item of PALETTE) {
    if (item === SEP || item.key === null || item.key === 'Esc') continue;
    if (item.key.toLowerCase() === k) return item.tool;
  }
  return null;
}

function same(a: Tool, b: Tool): boolean {
  if (a.kind !== b.kind) return false;
  return a.kind !== 'place' || (b.kind === 'place' && a.part === b.part);
}

export function buildPalette(root: HTMLElement, editor: Editor): (tool: Tool) => void {
  const buttons: { item: Item; el: HTMLButtonElement }[] = [];
  for (const item of PALETTE) {
    if (item === SEP) {
      root.appendChild(h('div', { class: 'sep', role: 'separator' }));
      continue;
    }
    const el = h(
      'button',
      {
        class: 'tool',
        type: 'button',
        'aria-label': item.key === null ? item.label : `${item.label}, key ${item.key}`,
        'aria-pressed': 'false',
        title: item.key === null ? item.label : `${item.label} (${item.key})`,
      },
      item.icon(),
      item.key !== null && item.key !== 'Esc' ? h('kbd', {}, item.key) : null,
    );
    el.addEventListener('click', () => editor.setTool(item.tool));
    root.appendChild(el);
    buttons.push({ item, el });
  }
  return (tool) => {
    for (const { item, el } of buttons) el.setAttribute('aria-pressed', String(same(item.tool, tool)));
  };
}
