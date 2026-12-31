import { describe, expect, it } from 'vitest';

import { database, haste, known, lanes, row, runs } from './proofs';

describe('the count of primes', () => {
  it('is played in about ten seconds, and never slower than it was', () => {
    for (const seconds of [3, 49.6, 115.2, 640]) {
      expect(seconds / haste(seconds)).toBeLessThanOrEqual(11);
      expect(haste(seconds)).toBeGreaterThanOrEqual(1);
    }
  });
  it.each(known ?? [])('is what the file says ($file)', (of) => {
    expect(of.right).toBeLessThanOrEqual(of.losses);
    expect(of.answer).toBe('37,607,912,018');
    for (const lane of lanes(of)) {
      const { lost, seconds } = lane.count;
      const at = (t: number) => Array.from({ length: lane.cpus }, (_, cpu) => runs(lane, of.each, cpu, t));
      // Every processor runs somewhere for as long as it counts, and nowhere after.
      expect(at(0).every((one) => one !== null && one < lane.servers)).toBe(true);
      expect(at(seconds).every((one) => one === null)).toBe(true);
      if (!lost) continue;
      expect(lost.at).toBeLessThan(seconds);
      expect(row(lost.server)).toBeGreaterThan(0);
      expect(at(lost.at - 0.01)).toContain(row(lost.server));
      expect(at(lost.at)).not.toContain(row(lost.server));
      // Those that go home are those of which the file says that they ran there.
      expect(at(lost.at - 0.01).flatMap((one, cpu) => (one === row(lost.server) ? [cpu] : []))).toEqual(lost.ran);
    }
  });
});

describe('the database', () => {
  it.each(database ?? [])('adds up from step to step ($file)', (of) => {
    let sum = 0;
    for (const step of of.steps) {
      sum += step.confirmed;
      expect(step.of).toBe(sum);
      if (step.good) expect(step.rows).toBe(sum);
    }
    expect(sum).toBe(of.confirmed);
    expect(of.steps.filter((one) => one.lost)).toHaveLength(of.losses);
    expect(of.steps.filter((one) => one.lost && one.good)).toHaveLength(of.right);
  });
});
