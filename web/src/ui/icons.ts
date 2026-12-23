const SVG_NS = 'http://www.w3.org/2000/svg';

/** 20 px line icons, 1.5 px stroke, drawn on a 20 unit grid. */
const PATHS: Record<string, string[]> = {
  select: ['M5 3l10 6.5-4.2 1.2L13 16l-2 1-2.2-5.3L5.5 14z'],
  wire: ['M3 15h5v-10h9', 'M3 15h0', 'M17 5h0'],
  undo: ['M7 5L3 9l4 4', 'M3 9h8a5 5 0 0 1 0 10H8'],
  redo: ['M13 5l4 4-4 4', 'M17 9H9a5 5 0 0 0 0 10h3'],
  import: ['M10 3v10', 'M6 9l4 4 4-4', 'M4 16h12'],
  export: ['M10 13V3', 'M6 7l4-4 4 4', 'M4 16h12'],
  save: ['M4 4h10l2 2v10H4z', 'M7 4v4h6V4', 'M7 16v-5h6v5'],
  fit: ['M3 7V3h4', 'M17 7V3h-4', 'M3 13v4h4', 'M17 13v4h-4'],
  plus: ['M10 4v12', 'M4 10h12'],
  minus: ['M4 10h12'],
  rotate: ['M16 10a6 6 0 1 1-2-4.5', 'M16 3v4h-4'],
  flip: ['M10 3v14', 'M7 6L3 10l4 4z', 'M13 6l4 4-4 4z'],
  trash: ['M4 6h12', 'M8 6V4h4v2', 'M6 6l1 11h6l1-11', 'M9 9v5', 'M11 9v5'],
  panel: ['M3 4h14v12H3z', 'M12 4v12'],
  play: ['M6 4l10 6-10 6z'],
  pause: ['M6 4v12', 'M14 4v12'],
  chart: ['M3 16h14', 'M3 16V4', 'M5 12l4-4 3 3 5-6'],
};

export function icon(name: string): SVGSVGElement {
  const svg = document.createElementNS(SVG_NS, 'svg');
  svg.setAttribute('viewBox', '0 0 20 20');
  svg.setAttribute('width', '20');
  svg.setAttribute('height', '20');
  svg.setAttribute('fill', 'none');
  svg.setAttribute('stroke', 'currentColor');
  svg.setAttribute('stroke-width', '1.5');
  svg.setAttribute('stroke-linecap', 'round');
  svg.setAttribute('stroke-linejoin', 'round');
  svg.setAttribute('aria-hidden', 'true');
  for (const d of PATHS[name] ?? []) {
    const p = document.createElementNS(SVG_NS, 'path');
    p.setAttribute('d', d);
    svg.appendChild(p);
  }
  return svg;
}
