import { describe, expect, it } from 'vitest';

import { CHAPTERS, CPUS, HOME, SERVERS, somewhere, still, story, Toy } from './state';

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
  const steps = Array.from({ length: 601 }, (_, i) => (i / 600) * (CHAPTERS + 0.6));
  it('begins as the hero is', () => expect(story(0)).toEqual(still()));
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
    expect(story(3.6).ember[4]).toBe(1);
    expect(story(3.6).power[2]).toBe(1);
    expect(story(4).power[2]).toBeCloseTo(0);
    expect(story(4).lit[HOME]![4]).toBeCloseTo(1);
  });
  it('switches the old home off only when nothing runs there', () => {
    const end = story(5.2);
    expect(end.power[0]).toBe(0);
    for (const cpu of cpus) expect(somewhere(end, cpu)).toBeCloseTo(1);
  });
});
