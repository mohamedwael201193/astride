import { readFileSync } from 'node:fs';
import { expect, test } from 'vitest';

import { type Mistake, READ, World, WRITE } from './world';

const rules = async () => (await WebAssembly.instantiate(readFileSync(new URL('../../public/rules.wasm', import.meta.url)))).instance.exports as never;

test('no order of a storm has an old page read, and it is a storm', async () => {
  const world = new World(await rules());
  world.storm(400_000);
  expect(world.wrong).toBeNull();
  expect(world.uses).toBeGreaterThan(20_000);
  expect(world.wires.every((wire) => wire.length < 40)).toBe(true);
});

test.each<Mistake>(['deaf', 'empty', 'overtakes'])('the mistake "%s" is found', async (mistake) => {
  const world = new World(await rules());
  world.begin(mistake);
  world.storm(100_000);
  expect(world.wrong).not.toBeNull();
});

test('home writes what both read at once, and far hears of it after', async () => {
  const world = new World(await rules());
  world.program(1, READ);
  world.through(1);
  world.through(0);
  expect([world.has(0), world.has(1), world.uses]).toEqual([1, 1, 1]);
  world.program(0, WRITE);
  expect([world.has(0), world.has(1), world.uses, world.wires[0].length]).toEqual([2, 1, 2, 1]);
  world.through(0);
  expect(world.has(1)).toBe(0);
});
