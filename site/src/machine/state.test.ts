import { describe, expect, it } from 'vitest';

import { boxOf, BUTTON, DEEP, inBox, rowY, SHAPE, squareAt } from './size';
import { CHAPTERS, CPUS, ENDS, HOME, NEXT, seenAt, SERVERS, somewhere, story, TABLE, Toy } from './state';

const cpus = Array.from({ length: CPUS }, (_, cpu) => cpu);

describe('what a visitor switches off', () => {
  it('has each processor glow in one server and no other, whatever is switched off', () => {
    for (let mask = 0; mask < 1 << (SERVERS - 1); mask++) {
      const toy = new Toy();
      for (let server = 1; server < SERVERS; server++) if (mask & (1 << (server - 1))) toy.cut(server);
      const { lit, power, world } = toy.pose();
      for (const cpu of cpus) expect(lit.map((row) => row[cpu]).filter(Boolean)).toEqual([1]);
      lit.forEach((row, server) => power[server] || expect(row.every((one) => !one)).toBe(true));
      expect(world).toBe(1);
    }
  });
  it('loses the machine with its home, and nothing glows', () => {
    const toy = new Toy();
    expect(toy.cut(HOME)).toBe(true);
    expect(toy.gone).toBe(true);
    expect(toy.pose().lit.flat().some(Boolean)).toBe(false);
    expect(toy.pose().world).toBe(0);
    expect(toy.cut(2)).toBe(false);
  });
  it('lends again once a server is back', () => {
    const toy = new Toy();
    toy.cut(2);
    expect(toy.at(HOME)).toEqual([0, 1, 4, 5]);
    toy.back(2);
    expect(toy.at(2)).toEqual([4, 5]);
    expect(toy.losses).toBe(1);
  });
  it('names home last when it is asked what to switch off', () => {
    const toy = new Toy();
    const order = [0, 1, 2, 3].map(() => {
      const next = toy.next;
      toy.cut(next);
      return next;
    });
    expect(order).toEqual([2, 1, 3, HOME]);
  });
});

describe('the story', () => {
  const steps = Array.from({ length: 1201 }, (_, i) => (i / 1200) * (CHAPTERS + ENDS));
  it('begins at the table, and leaves it', () => {
    const { table, buttons, view } = story(0);
    expect([table, buttons]).toEqual([1, 1]);
    expect(view).toEqual(TABLE);
    for (const at of steps) if (at > 0.6) expect([story(at).table, story(at).buttons]).toEqual([0, 0]);
  });
  it('never has a processor run on a server without power', () => {
    for (const at of steps) {
      const { lit, power } = story(at);
      lit.forEach((row, server) => power[server]! < 0.02 && expect(Math.max(...row), `${at}`).toBeLessThan(0.05));
    }
  });
  it('never has one run in two places', () => {
    for (const at of steps) for (const cpu of cpus) expect(story(at).lit.filter((row) => row[cpu]! > 0.6).length, `cpu ${cpu} at ${at}`).toBeLessThan(2);
  });
  it('answers nobody while the lot is on its way', () => {
    for (const at of steps) {
      const { lot, world } = story(at);
      if (lot.show > 0.5 && lot.at > 0.05) expect(world, `${at}`).toBeLessThan(0.05);
    }
  });
  it('has the lot at home before that server goes dark', () => {
    expect(story(4.6).ember[4]).toBe(1);
    expect(story(4.6).power[2]).toBe(1);
    expect(story(5.1).power[2]).toBeCloseTo(0);
    expect(story(5.1).lit[HOME]![4]).toBeCloseTo(1);
  });
  it('has a point in the pool before the home dies, and goes on from it elsewhere with all eight', () => {
    expect(story(5.9).point.at).toBeCloseTo(1);
    expect(story(5.9).power[HOME]).toBe(1);
    const gone = story(6.1);
    expect(gone.power[HOME]).toBe(0);
    expect(gone.lit.flat().some((one) => one > 0.01)).toBe(false);
    expect(gone.world).toBe(0);
    const end = story(CHAPTERS + ENDS);
    expect(end.home).toBe(NEXT);
    for (const cpu of cpus) expect(somewhere(end, cpu)).toBeCloseTo(1);
  });
});

describe('the place of the computer on the page', () => {
  it('has the shape that its box has in kill.css', () => {
    const { x0, y0, x1, y1 } = boxOf();
    expect((x1 - x0) / (y1 - y0)).toBeCloseTo(SHAPE, 3);
  });
  it('has every red button in the box, far enough from the next for a thumb', () => {
    const at = [1, 2, 3].map((row) => inBox(BUTTON.x, rowY(row) + BUTTON.y, BUTTON.z));
    for (const { left, top } of at) expect(left > 0.05 && left < 0.95 && top > 0.02 && top < 0.98).toBe(true);
    // The box is 364 pixels wide on a phone of 390.
    expect((at[0]!.top - at[1]!.top) * (330 / SHAPE)).toBeGreaterThan(44);
  });
  it('looks at the middle of the picture where the view says', () => {
    const [x, y] = seenAt(TABLE, TABLE.x, TABLE.y, TABLE.z);
    expect([x, y].map((one) => Math.round(one * 1e6) + 0)).toEqual([0, 0]);
  });
  it('has no piece of the back row before what is written on the home', () => {
    // How high each of them is, its king without the cross.
    const high: Record<string, number> = { a8: 1.24, b8: 1.45, c8: 1.69, d8: 1.94, e8: 1.86, f8: 1.69, g8: 1.45, h8: 1.24 };
    const written = seenAt(TABLE, 0, rowY(0) - 0.12, DEEP / 2)[1];
    for (const [square, top] of Object.entries(high)) {
      const [x, z] = squareAt(square);
      expect(seenAt(TABLE, x, top, z)[1], square).toBeGreaterThan(written);
    }
  });
  it('has the white pieces on the visitor’s side', () => {
    expect(squareAt('e1')[1]).toBeGreaterThan(squareAt('e8')[1]);
    expect(squareAt('a1')[0]).toBeLessThan(squareAt('h1')[0]);
  });
});
