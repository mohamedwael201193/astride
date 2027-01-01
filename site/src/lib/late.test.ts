import { describe, expect, it } from 'vitest';

import { late, WAITS } from './late';

/** Something that comes at the nth time that it is asked for. */
const comes = (at: number) => {
  let asked = 0;
  return async () => {
    if (++asked < at) throw new TypeError('Failed to fetch dynamically imported module');
    return asked;
  };
};
describe('what is loaded late', () => {
  const now = async () => {};
  it('is asked for once if it comes', async () => expect(await late(comes(1), undefined, WAITS, now)).toBe(1));
  it('is asked for again until it comes, and says each time that it did not', async () => {
    let missed = 0;
    expect(await late(comes(4), () => missed++, WAITS, now)).toBe(4);
    expect(missed).toBe(3);
  });
  it('waits longer each time', async () => {
    const waited: number[] = [];
    await late(comes(4), undefined, WAITS, async (ms) => void waited.push(ms));
    expect(waited).toEqual(WAITS.slice(0, 3));
    expect([...WAITS].sort((a, b) => a - b)).toEqual(WAITS);
  });
  it('gives up at last, and says why', async () => {
    await expect(late(comes(99), undefined, WAITS, now)).rejects.toThrow('Failed to fetch');
  });
});
