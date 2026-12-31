import { describe, expect, it } from 'vitest';

import { grows } from './wires';

const hole = { x0: 100, y0: 40, x1: 200, y1: 120 };
const wires = grows(320, 160, hole);

describe('the wiring', () => {
  it('grows, and the same each time', () => {
    expect(wires.length).toBeGreaterThan(30);
    expect(grows(320, 160, hole)).toEqual(wires);
  });
  it('goes a step at a time, on the grid and never over the panel', () => {
    for (const { cells } of wires)
      cells.forEach(([x, y], i) => {
        expect(x >= 0 && y >= 0 && x < 320 && y < 160).toBe(true);
        expect(x > hole.x0 && x < hole.x1 && y > hole.y0 && y < hole.y1).toBe(false);
        if (i) expect(Math.abs(x - cells[i - 1]![0]) + Math.abs(y - cells[i - 1]![1])).toBe(1);
      });
  });
  it('puts no wire on another', () => {
    const all = wires.flatMap(({ cells }) => cells.map(([x, y]) => `${x} ${y}`));
    expect(new Set(all).size).toBe(all.length);
  });
});
