import { describe, expect, it } from 'vitest';

import json from '../data/lamps.json';
import { cpus, field, type Lamps, longest, nearest, top } from './lamps';

const lamps = json as unknown as Lamps | null;

describe('the field of lamps', () => {
  it('has a place for each, and finds each again', () => {
    for (const many of [1, 7, 203, 752, 2400])
      for (const wide of [340, 900, 1280]) {
        const of = field(many, wide, wide < 500);
        expect(of.across * of.rows).toBeGreaterThanOrEqual(many);
        for (const i of [0, Math.floor(many / 2), many - 1]) expect(nearest(of, many, ((i % of.across) + 0.5) * of.pitch, (Math.floor(i / of.across) + 0.5) * of.high)).toBe(i);
      }
  });
  it('reads the bits of processors', () => expect(cpus(12)).toEqual([2, 3]));
});

describe.skipIf(!lamps)('the losses of the run', () => {
  const { losses, servers } = lamps ?? { losses: [], servers: [] };
  it('has them in order, each once', () => {
    losses.forEach((one, i) => i && expect(one[1]).toBeGreaterThan(losses[i - 1]![1]));
    losses.forEach((one, i) => i && expect(one[0]).toBeGreaterThan(losses[i - 1]![0]));
  });
  it('has a server and a wait for each', () => {
    for (const one of losses) {
      expect(servers[one[3]]).toBeTruthy();
      expect(one[4]).toBeGreaterThan(0);
      expect(one[4]).toBeLessThanOrEqual(top(losses));
    }
    expect(losses[longest(losses)]![4]).toBe(Math.max(...losses.map((one) => one[4])));
  });
});
