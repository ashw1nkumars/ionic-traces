import { describe, expect, it } from 'vitest';
import { History } from './history';

describe('history', () => {
  it('undoes and redoes', () => {
    const h = new History<number>(0);
    h.push(1);
    h.push(2);
    expect(h.undo()).toBe(1);
    expect(h.undo()).toBe(0);
    expect(h.canUndo).toBe(false);
    expect(h.redo()).toBe(1);
    expect(h.canRedo).toBe(true);
    h.push(5);
    expect(h.canRedo).toBe(false);
    expect(h.current).toBe(5);
  });

  it('ignores a repeated state and caps its length', () => {
    const h = new History<number>(0, 3);
    h.push(0);
    expect(h.canUndo).toBe(false);
    for (let i = 1; i <= 6; i++) h.push(i);
    let steps = 0;
    while (h.canUndo) {
      h.undo();
      steps += 1;
    }
    expect(steps).toBe(3);
    expect(h.current).toBe(3);
  });

  it('replace and reset do not create steps', () => {
    const h = new History<number>(0);
    h.replace(9);
    expect(h.canUndo).toBe(false);
    h.push(10);
    h.reset(1);
    expect(h.canUndo).toBe(false);
    expect(h.current).toBe(1);
  });
});
