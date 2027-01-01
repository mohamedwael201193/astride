import { describe, expect, it } from 'vitest';

import { may, StandIn } from '../../try/standin';
import { type Ask, GONE, isLive, Live } from './live';

const rests = async () => {
  for (let i = 0; i < 6; i++) await Promise.resolve();
};
/** The stand-in and a page that looks at it, by one clock that the test holds. */
async function both() {
  let now = 1000;
  const there = new StandIn(() => now, 6, 30);
  const wire = { cut: false, asked: [] as string[] };
  const ask: Ask = async (path, said) => {
    wire.asked.push(path);
    if (wire.cut) throw new Error('nobody');
    // While nobody is answered an answer does not come; here the one that asks is told so, and asks again.
    if (there.isSilent && !path.startsWith('/plugs') && !path.startsWith('/pull')) throw new Error('late');
    return there.answers(path, said);
  };
  const live = (await isLive(ask))!;
  const goes = async (seconds: number) => {
    for (let i = 0; i < Math.round(seconds / 0.1); i++) {
      now += 0.1;
      live.goes(0.1);
      await rests();
    }
  };
  return { live, there, wire, goes };
}

describe('whether it is there', () => {
  it('is, only if it answers as it should', async () => {
    expect(await isLive(async () => ({ status: 200, body: { servers: [] } }))).toBeNull();
    expect(await isLive(async () => ({ status: 404, body: {} }))).toBeNull();
    expect(await isLive(async () => ({ status: 200, body: '<!doctype html>' }))).toBeNull();
    expect(await isLive(() => Promise.reject(new Error('no such host')))).toBeNull();
    expect(await isLive(() => new Promise(() => {}), 20)).toBeNull();
    expect(await isLive(async () => new StandIn(() => 1).answers('/plugs'))).toBeInstanceOf(Live);
  });
});

describe('a live game', () => {
  it('has nothing of a game before it was begun', async () => {
    const { live } = await both();
    expect(live.told()).toMatchObject({ there: false, live: true, moves: [], pulled: null, seen: 0, rate: 0 });
  });
  it('is played by the visitor’s moves and the machine’s answers', async () => {
    const { live, goes } = await both();
    await live.begins();
    expect(live.said().can).toHaveLength(20);
    await live.moves('e2', 'e4');
    expect(live.told().moves).toEqual(['e2e4']);
    await goes(1);
    expect(live.said().thinks).toBe(true);
    expect(live.told().look.engines.every(([, , of]) => of)).toBe(true);
    await goes(7);
    expect(live.told().moves).toHaveLength(2);
    expect(live.said().can.length).toBeGreaterThan(0);
  });
  it('does not make a move that may not be made', async () => {
    const { live, wire } = await both();
    await live.begins();
    const asked = wire.asked.length;
    await live.moves('e2', 'e5');
    expect(wire.asked).toHaveLength(asked);
    expect(live.told().moves).toEqual([]);
  });
  it('sees a server die once, its processors at home, and the next button only when it is back', async () => {
    const { live, goes } = await both();
    await live.begins();
    await goes(1);
    expect(live.told().look.engines.map(([on]) => on)).toEqual([0, 0, 1, 1, 2, 2, 3, 3]);
    live.pull(2);
    await rests();
    expect(live.told()).toMatchObject({ pulled: 2, silent: true, deaths: 1 });
    expect(live.said()).toMatchObject({ may: false, out: { name: 'worker-2', mine: true } });
    await goes(3);
    expect(live.told()).toMatchObject({ silent: false, deaths: 1 });
    expect(live.told().look.engines.map(([on]) => on)).toEqual([0, 0, 1, 1, 0, 0, 3, 3]);
    live.pull(1);
    await rests();
    expect(live.said().out?.name).toBe('worker-2');
    await goes(30);
    expect(live.told().pulled).toBeNull();
    expect(live.said()).toMatchObject({ may: true, out: null });
  });
  it('shows a button that somebody else pressed', async () => {
    const { live, there, goes } = await both();
    there.answers('/pull/worker-3', '');
    await goes(1);
    expect(live.told()).toMatchObject({ pulled: 3, deaths: 1 });
    expect(live.said().out).toMatchObject({ name: 'worker-3', mine: false });
  });
  it('says what it was refused, in the words of the servers', async () => {
    const { live, there } = await both();
    there.answers('/pull/worker-3', '');
    live.pull(1);
    await rests();
    expect(live.said().no).toMatch(/worker-3 is out already/);
  });
  it('puts the silence down to a loss only just after it', async () => {
    const { live, wire, goes } = await both();
    await live.begins();
    live.pull(2);
    await rests();
    expect(live.said().stunned).toBe(true);
    await goes(6);
    expect(live.said().stunned).toBe(false);
    wire.cut = true;
    await goes(4);
    expect(live.told().silent).toBe(true);
    expect(live.said()).toMatchObject({ stunned: false, out: { name: 'worker-2' } });
    expect(live.said().unheard).toBeGreaterThan(3);
  });
  it('says that it hears nothing, and fills in nothing', async () => {
    const { live, wire, goes } = await both();
    await live.begins();
    await live.moves('e2', 'e4');
    await goes(2);
    const before = live.told();
    wire.cut = true;
    await goes(5);
    expect(live.told()).toMatchObject({ silent: true, rate: 0, moves: before.moves, seen: before.seen });
    expect(live.said().gone).toBe(false);
    await goes(GONE - 4);
    expect(live.said().gone).toBe(true);
    wire.cut = false;
    await goes(1);
    expect(live.said().gone).toBe(false);
  });
});

describe('the stand-in', () => {
  it('knows the rules well enough: 20 moves, 400 after two, and the mate of a fool', () => {
    const all = new StandIn(() => 0);
    const can = (moves: string) => (all.answers('/game', moves).body as { can: string[] }).can;
    expect(can('')).toHaveLength(20);
    expect(can('').reduce((sum, one) => sum + (all.answers('/game', one).status === 200 ? 1 : 0), 0)).toBe(20);
    expect((all.answers('/game', 'f2f3 e7e5 g2g4 d8h4').body as { over: unknown }).over).toEqual({ how: 'checkmate', won: 'machine' });
    expect(can('e2e4 e7e5 g1f3 b8c6 f1c4 g8f6')).toContain('e1g1');
    expect(may).toBeTypeOf('function');
  });
});
