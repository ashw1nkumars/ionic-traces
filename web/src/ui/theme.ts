/** Colors come from tokens.css so components never hold raw values. */
export interface Theme {
  bg: string;
  grid: string;
  wire: string;
  part: string;
  text: string;
  textDim: string;
  accent: string;
  accentTint: string;
  voltNeg: string;
  voltZero: string;
  voltPos: string;
  warn: string;
}

export function readTheme(): Theme {
  const cs = getComputedStyle(document.documentElement);
  const v = (name: string) => cs.getPropertyValue(name).trim();
  return {
    bg: v('--canvas-bg'),
    grid: v('--canvas-grid'),
    wire: v('--wire'),
    part: v('--part'),
    text: v('--text'),
    textDim: v('--text-dim'),
    accent: v('--accent'),
    accentTint: v('--accent-tint'),
    voltNeg: v('--volt-neg'),
    voltZero: v('--volt-zero'),
    voltPos: v('--volt-pos'),
    warn: v('--warn'),
  };
}
