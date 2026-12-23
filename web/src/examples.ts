import { DEFAULT_PROPS } from './model/defaults';
import { addWire, nextName } from './model/ops';
import type { Doc, PartKind, Rotation } from './model/types';
import { emptyDoc } from './model/types';

export interface Example {
  id: string;
  title: string;
  build(): Doc;
}

type P = [number, number];

/** Small builder for hand-placed layouts. Everything sits on the 2-unit pin grid. */
class Sheet {
  doc: Doc = emptyDoc();
  private seq = 0;

  constructor(title: string, models = '', directives = '') {
    this.doc.title = title;
    this.doc.models = models;
    this.doc.directives = directives;
  }

  part(
    kind: PartKind,
    x: number,
    y: number,
    props: Record<string, string> = {},
    rot: Rotation = 0,
    flip = false,
  ): void {
    const base: Record<string, string> = { ...DEFAULT_PROPS[kind] };
    const name = nextName(this.doc, kind);
    if (name !== '') base['name'] = name;
    this.seq += 1;
    this.doc = {
      ...this.doc,
      parts: [
        ...this.doc.parts,
        { id: `e${this.seq}`, kind, pos: { x, y }, rot, flip, props: { ...base, ...props } },
      ],
    };
  }

  /** Draws a polyline of axis-aligned wires through the points. */
  wire(...pts: P[]): void {
    for (let i = 0; i + 1 < pts.length; i++) {
      const a = pts[i] as P;
      const b = pts[i + 1] as P;
      this.doc = addWire(this.doc, { x: a[0], y: a[1] }, { x: b[0], y: b[1] });
    }
  }

  gnd(x: number, y: number): void {
    this.part('GND', x, y);
  }

  probe(x: number, y: number, name: string): void {
    this.part('PROBE', x, y, { name });
  }

  label(x: number, y: number, text: string, rot: Rotation = 0): void {
    this.part('LABEL', x, y, { text }, rot);
  }
}

function rcCharge(): Doc {
  const s = new Sheet(
    'RC charging from a square wave',
    '',
    '.tran 20u 20m\n.ac dec 20 10 100k',
  );
  s.part('V', 8, 12, { src: 'PULSE(0 5 0 1n 1n 5m 10m) AC 1' });
  s.part('R', 16, 6, { value: '1k' });
  s.part('C', 24, 12, { value: '1u' }, 1);
  s.wire([8, 10], [8, 6], [14, 6]);
  s.wire([18, 6], [24, 6], [24, 10]);
  s.wire([8, 14], [8, 16], [24, 16], [24, 14]);
  s.wire([16, 16], [16, 18]);
  s.gnd(16, 18);
  s.probe(12, 6, 'in');
  s.probe(24, 6, 'out');
  return s.doc;
}

function rlcRinging(): Doc {
  const s = new Sheet(
    'Series RLC ringing after a voltage step',
    '',
    '.tran 0.5u 2m 0 0.2u',
  );
  s.part('V', 8, 12, { src: 'PULSE(0 5 10u 100n 100n 500u 1m)' });
  s.part('R', 16, 6, { value: '20' });
  s.part('L', 24, 6, { value: '1m' });
  s.part('C', 32, 12, { value: '100n' }, 1);
  s.wire([8, 10], [8, 6], [14, 6]);
  s.wire([18, 6], [22, 6]);
  s.wire([26, 6], [32, 6], [32, 10]);
  s.wire([8, 14], [8, 16], [32, 16], [32, 14]);
  s.wire([20, 16], [20, 18]);
  s.gnd(20, 18);
  s.probe(10, 6, 'in');
  s.probe(32, 6, 'cap');
  return s.doc;
}

function halfwaveRectifier(): Doc {
  const s = new Sheet(
    'Half-wave rectifier with a smoothing capacitor',
    '.model dmod D(IS=1e-14 N=1.1 RS=1 CJO=2p TT=5n)',
    '.tran 5u 5m 0 0.2u',
  );
  s.part('V', 8, 12, { src: 'SIN(0 5 1k)' });
  s.part('D', 16, 6, { model: 'dmod' });
  s.part('C', 22, 12, { value: '4.7u' }, 1);
  s.part('R', 28, 12, { value: '2.2k' }, 1);
  s.wire([8, 10], [8, 6], [14, 6]);
  s.wire([18, 6], [28, 6], [28, 10]);
  s.wire([22, 6], [22, 10]);
  s.wire([8, 14], [8, 16], [28, 16], [28, 14]);
  s.wire([22, 14], [22, 16]);
  s.wire([18, 16], [18, 18]);
  s.gnd(18, 18);
  s.probe(10, 6, 'in');
  s.probe(24, 6, 'out');
  return s.doc;
}

function ceAmplifier(): Doc {
  const s = new Sheet(
    'Common-emitter amplifier',
    '.model qn NPN(IS=2e-15 BF=150 BR=3 VAF=80 CJE=5p CJC=3p TF=0.3n)',
    '.tran 2u 1m\n.ac dec 20 10 100meg',
  );
  s.part('V', 2, 8, { name: 'Vcc', src: 'DC 12' });
  s.part('V', 6, 22, { name: 'Vin', src: 'SIN(0 0.02 5k) AC 1' });
  s.part('C', 12, 20, { name: 'Cin', value: '10u' });
  s.part('R', 16, 12, { value: '47k' }, 1);
  s.part('R', 16, 26, { value: '10k' }, 1);
  s.part('R', 22, 12, { name: 'Rc', value: '2.2k' }, 1);
  s.part('NPN', 20, 20, { model: 'qn' });
  s.part('R', 22, 28, { name: 'Re', value: '1k' }, 1);
  s.part('C', 28, 28, { name: 'Ce', value: '47u' }, 1);
  s.part('C', 28, 16, { name: 'Cout', value: '10u' });
  s.part('R', 34, 24, { name: 'RL', value: '10k' }, 1);
  s.wire([2, 6], [22, 6]);
  s.wire([16, 10], [16, 6]);
  s.wire([22, 10], [22, 6]);
  s.wire([6, 20], [10, 20]);
  s.wire([14, 20], [18, 20]);
  s.wire([16, 14], [16, 20]);
  s.wire([16, 20], [16, 24]);
  s.wire([22, 14], [22, 18]);
  s.wire([22, 22], [22, 24], [28, 24], [28, 26]);
  s.wire([22, 24], [22, 26]);
  s.wire([22, 16], [26, 16]);
  s.wire([30, 16], [34, 16], [34, 22]);
  s.wire([2, 10], [2, 32], [36, 32]);
  s.wire([6, 24], [6, 32]);
  s.wire([16, 28], [16, 32]);
  s.wire([22, 30], [22, 32]);
  s.wire([28, 30], [28, 32]);
  s.wire([34, 26], [34, 32]);
  s.wire([20, 32], [20, 34]);
  s.gnd(20, 34);
  s.probe(22, 16, 'Vc');
  s.probe(32, 16, 'out');
  return s.doc;
}

function cmosInverter(): Doc {
  const s = new Sheet(
    'CMOS inverter driving a load capacitor',
    '.model nm NMOS(VTO=0.7 KP=110u LAMBDA=0.04 CGSO=1n CGDO=1n)\n.model pm PMOS(VTO=-0.7 KP=45u LAMBDA=0.05 CGSO=1n CGDO=1n)',
    '.tran 0.2n 150n 0 10p',
  );
  s.part('V', 2, 20, { name: 'Vin', src: 'PULSE(0 3.3 5n 1n 1n 20n 50n)' });
  s.part('R', 8, 15, { name: 'Rg', value: '1k' });
  s.part('PMOS', 20, 10, { model: 'pm', w: '20u', l: '1u' });
  s.part('NMOS', 20, 20, { model: 'nm', w: '10u', l: '1u' });
  s.part('C', 30, 20, { name: 'Cl', value: '100f' }, 1);
  s.part('V', 36, 15, { name: 'Vdd', src: 'DC 3.3' });
  s.wire([2, 18], [2, 15], [6, 15]);
  s.wire([10, 15], [14, 15]);
  s.wire([18, 10], [14, 10], [14, 20], [18, 20]);
  s.wire([22, 12], [22, 18]);
  s.wire([22, 15], [30, 15], [30, 18]);
  s.wire([22, 8], [22, 4], [36, 4], [36, 13]);
  s.wire([22, 10], [26, 10], [26, 4]);
  s.wire([22, 22], [22, 26]);
  s.wire([22, 20], [26, 20], [26, 26]);
  s.wire([2, 22], [2, 26], [36, 26], [36, 17]);
  s.wire([30, 22], [30, 26]);
  s.wire([18, 26], [18, 28]);
  s.gnd(18, 28);
  s.probe(4, 15, 'in');
  s.probe(26, 15, 'out');
  return s.doc;
}

function ringOscillator(): Doc {
  const s = new Sheet(
    'Five-stage CMOS ring oscillator',
    '.model nm NMOS(VTO=0.7 KP=110u LAMBDA=0.04 CGSO=0.3n CGDO=0.3n)\n.model pm PMOS(VTO=-0.7 KP=45u LAMBDA=0.05 CGSO=0.3n CGDO=0.3n)',
    '.ic v(n1)=3.3 v(n2)=0 v(n3)=3.3 v(n4)=0 v(n5)=0\n.tran 20p 40n 0 10p uic',
  );
  s.part('V', 2, 15, { name: 'Vdd', src: 'DC 3.3' });
  const stages = 5;
  const x0 = 20;
  const dx = 14;
  const left = x0 - 6;
  const right = x0 + dx * (stages - 1) + 2;
  s.wire([2, 13], [2, 4], [right + 8, 4]);
  s.wire([2, 17], [2, 26], [right + 8, 26]);
  s.wire([2, 26], [2, 28]);
  s.gnd(2, 28);
  for (let k = 0; k < stages; k++) {
    const x = x0 + dx * k;
    s.part('PMOS', x, 10, { model: 'pm', w: '20u', l: '1u' });
    s.part('NMOS', x, 20, { model: 'nm', w: '10u', l: '1u' });
    s.part('C', x + 6, 21, { name: `Cl${k + 1}`, value: '40f' }, 1);
    s.wire([x - 2, 10], [x - 6, 10], [x - 6, 20], [x - 2, 20]);
    s.wire([x + 2, 12], [x + 2, 18]);
    s.wire([x + 2, 8], [x + 2, 4]);
    s.wire([x + 2, 10], [x + 4, 10], [x + 4, 4]);
    s.wire([x + 2, 22], [x + 2, 26]);
    s.wire([x + 2, 20], [x + 4, 20], [x + 4, 26]);
    s.wire([x + 6, 19], [x + 6, 15]);
    s.wire([x + 6, 23], [x + 6, 26]);
    if (k + 1 < stages) s.wire([x + 2, 15], [x + dx - 6, 15]);
    else s.wire([x + 2, 15], [x + 8, 15]);
    // Stage k drives net n(k+1); the labels name the nets the .ic card refers to.
    s.wire([x + 4, 15], [x + 4, 13]);
    s.label(x + 4, 13, `n${k + 1}`);
    if (k < 4) s.probe(x + 7, 15, `n${k + 1}`);
  }
  // The last stage drives stage one through a net label instead of a long wire.
  s.label(right + 6, 15, 'n5');
  s.wire([right, 15], [right + 6, 15]);
  s.wire([left - 4, 15], [left, 15]);
  s.label(left - 4, 15, 'n5', 2);
  return s.doc;
}

function astable(): Doc {
  const s = new Sheet(
    'BJT astable multivibrator',
    '.model qn NPN(IS=1e-14 BF=100 BR=1 CJE=2p CJC=1p)',
    '.ic v(c1)=0.1 v(b1)=0.65 v(c2)=5 v(b2)=0\n.tran 1u 6m 0 0.2u uic',
  );
  s.part('V', 2, 18, { name: 'Vcc', src: 'DC 5' });
  s.part('R', 18, 14, { name: 'Rc1', value: '1k' }, 1);
  s.part('R', 32, 14, { name: 'Rc2', value: '1k' }, 1);
  s.part('R', 8, 14, { name: 'Rb1', value: '47k' }, 1);
  s.part('R', 42, 14, { name: 'Rb2', value: '47k' }, 1);
  s.part('C', 22, 18, { name: 'C1', value: '10n' });
  s.part('C', 28, 22, { name: 'C2', value: '10n' });
  s.part('NPN', 16, 26, { model: 'qn' });
  s.part('NPN', 34, 26, { model: 'qn' }, 0, true);
  s.wire([2, 16], [2, 4], [42, 4]);
  s.wire([8, 12], [8, 4]);
  s.wire([18, 12], [18, 4]);
  s.wire([32, 12], [32, 4]);
  s.wire([42, 12], [42, 4]);
  s.wire([8, 16], [8, 26], [14, 26]);
  s.wire([42, 16], [42, 26], [36, 26]);
  s.wire([18, 16], [18, 24]);
  s.wire([32, 16], [32, 24]);
  s.wire([18, 18], [20, 18]);
  s.wire([24, 18], [38, 18], [38, 26]);
  s.wire([32, 22], [30, 22]);
  s.wire([26, 22], [12, 22], [12, 26]);
  s.wire([18, 28], [18, 32]);
  s.wire([32, 28], [32, 32]);
  s.wire([2, 20], [2, 32], [32, 32]);
  s.wire([25, 32], [25, 34]);
  s.gnd(25, 34);
  s.probe(18, 20, 'c1');
  s.probe(32, 20, 'c2');
  s.label(18, 16, 'c1', 2);
  s.label(32, 16, 'c2');
  s.label(8, 20, 'b1', 2);
  s.label(42, 20, 'b2');
  return s.doc;
}

function sallenKey(): Doc {
  const s = new Sheet(
    'Sallen-Key low-pass filtering a two-tone signal',
    '',
    '.tran 5u 5m 0 5u\n.ac dec 20 10 100k',
  );
  s.part('V', 4, 12, { src: 'SIN(0 1 1k) AC 1' });
  s.part('V', 4, 20, { src: 'SIN(0 0.5 10k)' });
  s.part('R', 12, 10, { value: '10k' });
  s.part('R', 20, 10, { value: '10k' });
  s.part('C', 20, 4, { name: 'C1', value: '10n' });
  s.part('C', 24, 18, { name: 'C2', value: '4.7n' }, 1);
  s.part('E', 30, 14, { value: '1e6' });
  s.wire([4, 10], [10, 10]);
  s.wire([4, 14], [4, 18]);
  s.wire([14, 10], [18, 10]);
  s.wire([16, 10], [16, 4], [18, 4]);
  s.wire([22, 10], [24, 10], [24, 16]);
  s.wire([24, 13], [28, 13]);
  s.wire([22, 4], [36, 4], [36, 13]);
  s.wire([32, 13], [36, 13]);
  s.wire([36, 13], [36, 22], [28, 22], [28, 15]);
  s.wire([32, 15], [32, 26]);
  s.wire([24, 20], [24, 26]);
  s.wire([4, 22], [4, 26], [36, 26]);
  s.wire([15, 26], [15, 28]);
  s.gnd(15, 28);
  s.probe(7, 10, 'in');
  s.probe(36, 8, 'out');
  return s.doc;
}

export const EXAMPLES: Example[] = [
  { id: 'rc-charge', title: 'RC charging', build: rcCharge },
  { id: 'rlc-ringing', title: 'RLC ringing', build: rlcRinging },
  { id: 'half-wave', title: 'Half-wave rectifier', build: halfwaveRectifier },
  { id: 'ce-amplifier', title: 'Common-emitter amplifier', build: ceAmplifier },
  { id: 'cmos-inverter', title: 'CMOS inverter', build: cmosInverter },
  { id: 'ring-oscillator', title: 'Ring oscillator', build: ringOscillator },
  { id: 'astable', title: 'Astable multivibrator', build: astable },
  { id: 'sallen-key', title: 'Sallen-Key low-pass', build: sallenKey },
];

/** Name of the shipped netlist each example mirrors, in `examples/`. */
export const EXAMPLE_FILES: Record<string, string> = {
  'rc-charge': 'rc_charge',
  'rlc-ringing': 'rlc_ringing',
  'half-wave': 'halfwave_rectifier',
  'ce-amplifier': 'ce_amplifier',
  'cmos-inverter': 'cmos_inverter',
  'ring-oscillator': 'ring_oscillator',
  astable: 'astable_multivibrator',
  'sallen-key': 'sallen_key_lowpass',
};
