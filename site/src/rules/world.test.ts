import { readFileSync } from 'node:fs';
import { describe, expect, test } from 'vitest';

import { type Mistake, READ, World, WRITE } from './world';

const rules = async () => (await WebAssembly.instantiate(readFileSync(new URL('../../public/rules.wasm', import.meta.url)))).instance.exports as never;
/** Lets every word through until there is none. */
const settles = (world: World) => {
  for (let i = 0; i < 200 && world.onTheWay; i++) world.sides.forEach((_, far) => far && (world.through(far, 'from'), world.through(far, 'to')));
  expect(world.onTheWay).toBe(0);
};

describe.each([1, 2, 3, 7])('with %i other servers', (far) => {
  test('no order of a storm has an old page read, and it is a storm', async () => {
    const world = new World(await rules(), far);
    world.storm(300_000);
    expect(world.wrong).toBeNull();
    expect(world.uses).toBeGreaterThan(5_000);
    expect(world.sides.every((one) => one.to.length < 40 && one.from.length < 40)).toBe(true);
  });

  test('whoever waits is served once the words are through', async () => {
    const world = new World(await rules(), far);
    for (let round = 0; round < 200; round++) {
      world.storm(200);
      settles(world);
      expect(world.sides.every((one) => one.waits === null)).toBe(true);
    }
    expect(world.wrong).toBeNull();
  });

  test('a server lost at any moment takes the page with it only if it had it alone, and nothing old is read after', async () => {
    const world = new World(await rules(), far);
    const came = { goes: 0, gone: 0 };
    for (let round = 0; round < 3000; round++) {
      world.storm(1 + Math.floor(Math.random() * 60));
      const victim = 1 + Math.floor(Math.random() * far);
      world.loses(victim);
      expect(world.wrong).toBeNull();
      if (world.gone) {
        came.gone++;
        world.begin();
        continue;
      }
      came.goes++;
      world.storm(40);
      world.joins(victim);
    }
    expect(Math.min(came.goes, came.gone)).toBeGreaterThan(200);
  });
});

test.each<Mistake>(['deaf', 'empty', 'overtakes', 'forgets'])('the mistake "%s" is found', async (mistake) => {
  const world = new World(await rules());
  world.begin(mistake);
  world.storm(200_000);
  expect(world.wrong).not.toBeNull();
});

test('three read at once; one of them writes, and has the page alone', async () => {
  const world = new World(await rules());
  for (const far of [1, 2, 3]) world.program(far, READ);
  settles(world);
  expect([0, 1, 2, 3].map((side) => world.has(side))).toEqual([1, 1, 1, 1]);
  world.program(2, WRITE);
  settles(world);
  expect([0, 1, 2, 3].map((side) => world.has(side))).toEqual([0, 0, 2, 0]);
  expect([world.uses, world.latest]).toEqual([4, 1]);
});

test('what only the lost server had is gone: the machine goes on without its programs, or ends if the page was the kernel’s', async () => {
  for (const owner of ['programs', 'kernel'] as const) {
    const world = new World(await rules());
    world.begin('none', owner);
    world.program(3, WRITE);
    settles(world);
    world.loses(3);
    expect(world.gone).toEqual({ side: 3, ends: owner === 'kernel' });
  }
});

test('a server that only read the page takes nothing with it', async () => {
  const world = new World(await rules());
  world.program(1, READ);
  settles(world);
  world.loses(1);
  expect([world.gone, world.has(0)]).toEqual([null, 2]);
});
