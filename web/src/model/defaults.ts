import type { PartKind } from './types';

export const PART_LETTER: Record<PartKind, string> = {
  R: 'R',
  C: 'C',
  L: 'L',
  V: 'V',
  I: 'I',
  D: 'D',
  NPN: 'Q',
  PNP: 'Q',
  NMOS: 'M',
  PMOS: 'M',
  E: 'E',
  G: 'G',
  F: 'F',
  H: 'H',
  GND: '',
  PROBE: 'P',
  LABEL: '',
};

export const PART_TITLE: Record<PartKind, string> = {
  R: 'Resistor',
  C: 'Capacitor',
  L: 'Inductor',
  V: 'Voltage source',
  I: 'Current source',
  D: 'Diode',
  NPN: 'NPN transistor',
  PNP: 'PNP transistor',
  NMOS: 'NMOS transistor',
  PMOS: 'PMOS transistor',
  E: 'Voltage-controlled voltage source',
  G: 'Voltage-controlled current source',
  F: 'Current-controlled current source',
  H: 'Current-controlled voltage source',
  GND: 'Ground',
  PROBE: 'Probe',
  LABEL: 'Net label',
};

export const DEFAULT_PROPS: Record<PartKind, Record<string, string>> = {
  R: { value: '1k' },
  C: { value: '1u' },
  L: { value: '1m' },
  V: { src: 'DC 5' },
  I: { src: 'DC 1m' },
  D: { model: 'dmod' },
  NPN: { model: 'qnpn' },
  PNP: { model: 'qpnp' },
  NMOS: { model: 'nmos1', w: '10u', l: '1u' },
  PMOS: { model: 'pmos1', w: '20u', l: '1u' },
  E: { value: '10' },
  G: { value: '1m' },
  F: { ctrl: 'V1', value: '1' },
  H: { ctrl: 'V1', value: '1k' },
  GND: {},
  PROBE: {},
  LABEL: { text: 'net' },
};

/** Model cards added to a document the first time a part needs them. */
export const DEFAULT_MODELS: Record<string, string> = {
  dmod: '.model dmod D(IS=1e-14 N=1.1 RS=1 CJO=2p TT=5n)',
  qnpn: '.model qnpn NPN(IS=1e-15 BF=150 BR=2 VAF=80 CJE=5p CJC=3p TF=0.3n)',
  qpnp: '.model qpnp PNP(IS=1e-15 BF=80 BR=2 VAF=50 CJE=5p CJC=3p TF=0.5n)',
  nmos1: '.model nmos1 NMOS(VTO=0.8 KP=100u LAMBDA=0.03 CGSO=0.3n CGDO=0.3n)',
  pmos1: '.model pmos1 PMOS(VTO=-0.8 KP=40u LAMBDA=0.04 CGSO=0.3n CGDO=0.3n)',
};

/** True when the text has a `.model` card for `name`. */
export function hasModel(models: string, name: string): boolean {
  const n = name.toLowerCase();
  return models
    .split('\n')
    .some((l) => /^\s*\.model\s/i.test(l) && l.trim().split(/\s+/)[1]?.toLowerCase() === n);
}
