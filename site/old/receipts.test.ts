// @vitest-environment node
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { afterAll, describe, expect, it } from 'vitest';

import { measured, type Receipts } from './measured';

const site = resolve(__dirname, '../..');
const made: string[] = [];
afterAll(() => made.forEach((dir) => rmSync(dir, { recursive: true, force: true })));

/** What data.py makes of results that hold these runs. */
function of(runs: { name: string; how: string; where: string; over: boolean; waits: number[] }[]): Receipts | null {
  const dir = mkdtempSync(join(tmpdir(), 'receipts-'));
  made.push(dir);
  for (const run of runs) {
    const at = join(dir, 'marathon', run.name);
    mkdirSync(at, { recursive: true });
    writeFileSync(join(at, 'about.json'), JSON.stringify({ where: run.where, how: run.how, tree: 'abc', began_utc: '2000-01-01 00:00:00' }));
    const losses = run.waits.map((wait, i) =>
      JSON.stringify({ loss: i + 1, round: Math.floor(i / 2), unix: 1000 + i + 0.123, far: `half-${(i % 2) + 1}`, would_cost: i % 2 ? [{ programs: 0 }] : [{ programs: 0 }, { programs: 0 }], away: i % 2 ? [4, 5] : [2, 3, 4, 5], seen_after_s: wait, confirmed_before: i * 10 }),
    );
    writeFileSync(join(at, 'losses.jsonl'), losses.join('\n') + '\n');
    writeFileSync(join(at, 'customers.jsonl'), JSON.stringify({ confirmed: 1, broken: 0, wrong: 0, s: 1 }) + '\n');
    if (run.over) writeFileSync(join(at, 'end.json'), JSON.stringify({ nothing_lost: false }));
  }
  const python = ['python3', 'python'].find((name) => {
    try {
      execFileSync(name, ['-c', ''], { stdio: 'ignore' });
      return true;
    } catch {
      return false;
    }
  })!;
  execFileSync(python, [join(site, 'data.py'), '--results', dir, '--out', dir]);
  return JSON.parse(readFileSync(join(dir, 'measured.json'), 'utf-8')).receipts;
}

const waits = [0.1, 0.1, 0.1, 0.1, 0.1, 0.9, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1];
const run = { name: 'a', how: 'killed', where: 'one server with all halves', over: true, waits };

describe('the receipts of losses', () => {
  it('shows nothing of a run that did not finish', () => {
    expect(of([{ ...run, over: false }])).toBeNull();
  });

  it('draws the first, the longest and every seventh, by the rule', () => {
    const got = of([run])!;
    expect(got.drawn.map((one) => [one.why, one.line])).toEqual([['first', 1], ['longest', 6], ['1/7', 3], ['2/7', 5], ['3/7', 7], ['4/7', 9], ['5/7', 11], ['6/7', 13]]);
    expect(got.drawn[0]).toMatchObject({ ms: 1000123, there: [2, 3], cost: '' });
  });

  it('takes a run of real servers before one of a single server, and never mixes them', () => {
    const got = of([run, { ...run, name: 'b', where: 'four servers', waits: [0.2, 0.3] }])!;
    expect(got.real).toBe(true);
    expect(got.file).toBe('worker/try/halves/results/marathon/b/losses.jsonl');
  });

  it('quotes each line of the repository as it stands there', () => {
    const got = measured.receipts;
    if (!got) return;
    const path = join(site, '..', got.file);
    expect(existsSync(path)).toBe(true);
    const lines = readFileSync(path, 'utf-8').split(/\r?\n/);
    for (const one of got.drawn) expect(one.raw).toBe(lines[one.line - 1]);
  });
});
