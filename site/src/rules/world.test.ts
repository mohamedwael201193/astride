import { readFileSync } from 'node:fs';
import { describe, expect, test } from 'vitest';

import { type Mistake, READ, World, WRITE } from './world';

const rules = async () => (await WebAssembly.instantiate(readFileSync(new URL('../../public/rules.wasm', import.meta.url)))).instance.exports as never;
/** Lets every word through until there is none. */
const settles = (world: World) => {
  for (let i = 0; i < 200 && world.onTheWay; i++) world.sides.forEach((_, far) => far && (world.through(far, 'from'), world.through(far, 'to')));
  expect(world.onTheWay).toBe(0);
};

describe('a page that two servers read and a third one writes', () => {
  test('home lets it write without an answer of the readers, and an old copy may be read until the word arrives', async () => {
    const world = new World(await rules(), 3);
    world.program(1, READ);
    world.program(3, READ);
    settles(world);
    world.program(2, WRITE);
    world.through(2, 'from');
    world.through(2, 'to');
    // Nobody has let worker-1's word through yet, and worker-2 has written.
    expect(world.latest).toBe(1);
    expect(world.isTold(1)).toBe(true);
    world.program(1, READ);
    expect(world.past).toMatch(/worker-1 reads 0, and 1 is written already/);
    expect(world.wrong).toBeNull();
    world.through(1, 'to');
    expect([world.has(1), world.past]).toEqual([0, null]);
    settles(world);
    expect(world.wrong).toBeNull();
  });
});

describe.each([1, 2, 3, 7])('with %i other servers', (far) => {
  test('no order of a storm has a page read that is old by what was heard, and it is a storm', async () => {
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
      world.sides.forEach((_, side) => side && world.joins(side));
      settles(world);
      expect(world.sides.every((one) => one.waits === null)).toBe(true);
    }
    expect(world.wrong).toBeNull();
  });

  test('a server lost at any moment costs nothing: no writing is missing, and nothing printed is undone', async () => {
    const world = new World(await rules(), far);
    let again = 0;
    for (let round = 0; round < 3000; round++) {
      world.storm(1 + Math.floor(Math.random() * 60));
      const victim = 1 + Math.floor(Math.random() * far);
      world.joins(victim);
      const [before, printed] = [world.latest, world.printed ?? 0];
      const mayWrite = [0, victim].some((side) => world.sides[side]!.waits === WRITE);
      world.loses(victim);
      if (world.loss!.includes('once more')) again++;
      expect(world.wrong).toBeNull();
      expect([before, before + (mayWrite ? 1 : 0)]).toContain(world.latest);
      expect(world.printed ?? 0).toBeGreaterThanOrEqual(printed);
      world.joins(victim);
    }
    expect(world.losses).toBeGreaterThan(2999);
    expect(again).toBeGreaterThan(100);
  });
});

test.each<Mistake>(['deaf', 'empty', 'overtakes', 'forgets', 'early'])('the mistake "%s" is found', async (mistake) => {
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

describe('a page that only the lost server had', () => {
  const written = async (mistake: Mistake) => {
    const world = new World(await rules());
    world.begin(mistake);
    world.program(3, WRITE);
    settles(world);
    return world;
  };
  test('what nobody had seen of it is done again at home', async () => {
    const world = await written('none');
    world.prints(3);
    world.loses(3);
    expect([world.wrong, world.has(0), world.sides[0]!.written, world.printed]).toEqual([null, 2, 1, 1]);
    expect(world.loss).toContain('does it once more');
  });
  test('what was printed came with what home needs', async () => {
    const world = await written('none');
    world.prints(3);
    world.through(3, 'from');
    expect([world.printed, world.has(0), world.sides[0]!.written]).toEqual([1, 0, 1]);
    world.loses(3);
    expect(world.loss).toContain('has all it needs');
  });
  test('printed first and told later: a loss in between is found, and one after both is none', async () => {
    const world = await written('early');
    world.prints(3);
    world.through(3, 'from');
    world.loses(3);
    expect(world.wrong).toContain('The world has seen what is undone');
    const other = await written('early');
    other.prints(3);
    settles(other);
    other.loses(3);
    expect(other.wrong).toBeNull();
  });
});

test('a server that only read the page takes nothing with it', async () => {
  const world = new World(await rules());
  world.program(1, READ);
  settles(world);
  world.loses(1);
  expect([world.wrong, world.has(0)]).toEqual([null, 2]);
});
