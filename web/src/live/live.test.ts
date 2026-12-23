import { describe, expect, it } from 'vitest';
import { dotSpeed, mix, voltageColor } from './colors';
import { logTicks, niceTicks, parseSpice, si, suggestScale } from './units';

describe('units', () => {
  it('formats engineering values', () => {
    expect(si(3.3, 'V')).toBe('3.30 V');
    expect(si(0.0021, 'A')).toBe('2.10 mA');
    expect(si(-4.7e-6, 'A')).toBe('-4.70 uA');
    expect(si(1500, 'Hz')).toBe('1.50 kHz');
    expect(si(0, 'V')).toBe('0 V');
    expect(si(12.5e-9, 's')).toBe('12.5 ns');
  });

  it('picks round ticks', () => {
    expect(niceTicks(0, 10, 5)).toEqual([0, 2, 4, 6, 8, 10]);
    expect(niceTicks(-1, 1, 4)).toEqual([-1, -0.5, 0, 0.5, 1]);
    expect(logTicks(10, 1e6)).toEqual([10, 100, 1e3, 1e4, 1e5, 1e6]);
  });

  it('parses SPICE numbers and suggests a speed from the sources', () => {
    expect(parseSpice('4.7k')).toBeCloseTo(4700);
    expect(parseSpice('1meg')).toBe(1e6);
    expect(suggestScale('t\nV1 a 0 SIN(0 1 1k)\n')).toBeCloseTo(1e-3);
    expect(suggestScale('t\nV1 a 0 PULSE(0 5 0 1n 1n 5m 10m)\n')).toBeCloseTo(10e-3);
    expect(suggestScale('t\nV1 a 0 SIN(0 1 1k)\nV2 b 0 SIN(0 1 10k)\n')).toBeCloseTo(1e-4);
    expect(suggestScale('t\nV1 a 0 DC 5\n')).toBe(1e-3);
    expect(suggestScale('t\nV1 a 0 DC 5\n.tran 20p 40n 0 10p uic\n')).toBeCloseTo(1e-8);
  });
});

describe('colors', () => {
  const theme = { voltNeg: '#0000ff', voltZero: '#808080', voltPos: '#ffff00' };

  it('runs blue to gray to yellow', () => {
    expect(voltageColor(0, 5, theme)).toBe('rgb(128, 128, 128)');
    expect(voltageColor(5, 5, theme)).toBe('rgb(255, 255, 0)');
    expect(voltageColor(-5, 5, theme)).toBe('rgb(0, 0, 255)');
    expect(voltageColor(50, 5, theme)).toBe('rgb(255, 255, 0)');
    expect(voltageColor(1, 0, theme)).toBe('#808080');
    expect(mix('#000000', '#ffffff', 0.5)).toBe('rgb(128, 128, 128)');
  });

  it('moves dots faster for bigger currents and by sign', () => {
    expect(dotSpeed(0)).toBe(0);
    expect(dotSpeed(1e-12)).toBe(0);
    expect(dotSpeed(1e-3)).toBeGreaterThan(dotSpeed(1e-6));
    expect(dotSpeed(-1e-3)).toBe(-dotSpeed(1e-3));
    expect(dotSpeed(1e3)).toBeCloseTo(10 + 16 * 9);
  });
});
