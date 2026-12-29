import { describe, expect, test } from 'vitest';

import runs from '../data/runs.json';
import { moment, type Record, told } from './record';

const server = (at: number) => ({ name: `worker-${at}`, runs: [2 * at, 2 * at + 1] });
/** Made up, to try the page's own logic: four servers, of which one is lost at 5 s and replaced at 9 s. */
const made: Record = {
  build: { day: '2026-01-01', servers: 4, each: 2, tree: null, earlier: false },
  servers: [0, 1, 2, 3].map(server),
  alone: 50,
  seconds: 12,
  tenths: Array.from({ length: 120 }, (_, i) => i),
  events: [{ at: 5, took: 0.1, what: 'die', server: 2 }],
  looks: Array.from({ length: 120 }, (_, i) => [i / 10, i < 10 ? 0 : i < 51 ? 0b11111100 : 0b11001100, i * 5, i > 51 && i < 90 ? 2 : 3]),
};

describe('a run on four servers of which one is lost', () => {
  test('who is away, and which servers stand', () => {
    expect(moment(made, 0.5).away).toEqual([]);
    expect(moment(made, 4)).toMatchObject({ away: [2, 3, 4, 5, 6, 7], stands: ['on', 'on', 'on', 'on'], lost: null, rate: 40, crossed: 50 });
    expect(moment(made, 5.5)).toMatchObject({ away: [2, 3, 6, 7], stands: ['on', 'on', 'lost', 'on'], lost: 2 });
    expect(moment(made, 8)).toMatchObject({ stands: ['on', 'on', 'off', 'on'], lost: 2, ended: false });
    expect(moment(made, 9.2)).toMatchObject({ stands: ['on', 'on', 'on', 'on'], lost: null });
  });
  test('it is told as what it is', () => {
    expect(told(made).name).toBe('A server is lost, and the machine goes on');
    expect(told(made).about).toContain('The vmm on worker-2 is killed while 2 processors are there');
  });
  test('processors past the thirty-second are seen', () => {
    const large = { ...made, servers: [{ name: 'worker-0', runs: Array.from({ length: 32 }, (_, i) => i) }, { name: 'worker-1', runs: [32, 40] }], events: [], looks: [[0, 2 ** 40, 0, 1]] };
    expect(moment(large, 1).away).toEqual([40]);
  });
});

test.each((runs as Record[]).map((run) => [told(run).name, run] as const))('the recording "%s" can be shown at every moment', (_, run) => {
  for (let t = 0; t < run.seconds; t += 0.1) {
    const now = moment(run, t);
    expect(now.stands).toHaveLength(run.servers.length);
    expect(now.rate).toBeGreaterThanOrEqual(0);
    expect(now.away.every((id) => !run.servers[0]!.runs.includes(id))).toBe(true);
  }
});
