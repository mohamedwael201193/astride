import { describe, expect, it } from 'vitest';

import { after, begins, boardAt, lampsOf } from './board';
import json from '../data/games.json';
import opening from '../data/opening.json';
import { type Game, type Games, gameOf, lookAt, nobodys, rateAt, returned, slower, seenAt, seenIn, thoughtAt, thoughtLine } from './games';
import { type Head, Play } from './play';

const looks = [0, 1, 2, 3].map((t) => ({ t, moves: 9, thinks: true, engines: [[0, t * 100, 'g5g2', 0], [1, t * 50, null, 2]] as [number, number, string | null, number][], servers: 'hlll' }));
const game: Game = { server: 1, thought: 1, pulled: 2, longest: 0.1, back: 40, up: null, looks: [...looks, { ...looks[0]!, t: 4, moves: 10, thinks: false }, { ...looks[0]!, t: 5, moves: 11 }] };
const games: Games = { day: '', tree: '', where: '', names: [], moves: [], begun: 8, games: [game] };

describe('the board', () => {
  it('ends in the mate of the old trap', () => {
    const moves = 'e2e4 e7e5 g1f3 b8c6 f1c4 c6d4 f3e5 d8g5 e5f7 g5g2 h1f1 g2e4 c4e2 d4f3'.split(' ');
    const end = boardAt(moves, moves.length);
    expect([end.f3, end.e4, end.e2, end.f7, end.e1]).toEqual(['n', 'q', 'B', 'N', 'K']);
    expect(Object.keys(end)).toHaveLength(28);
  });
  it('takes the rook along when a king castles', () => {
    const board = after({ e1: 'K', h1: 'R' }, 'e1g1');
    expect(board).toEqual({ g1: 'K', f1: 'R' });
  });
  it('refuses a move from nowhere', () => expect(() => after(begins(), 'e4e5')).toThrow());
  it('draws every piece within nine by nine', () => {
    for (const piece of 'pnbrqk') for (const [x, y] of lampsOf(piece)) expect(x < 9 && y < 9).toBe(true);
  });
});

describe('a recorded game', () => {
  it('is looked at by the last look before the moment', () => {
    expect(lookAt(game, 2.9).t).toBe(2);
    expect(lookAt(game, 99).t).toBe(5);
    expect(lookAt(game, -1).t).toBe(0);
  });
  it('knows the thought, and between two the next', () => {
    expect(thoughtAt(games, looks[0]!)).toBe(1);
    expect(thoughtAt(games, game.looks[4]!)).toBe(2);
    expect(thoughtAt(games, game.looks[5]!)).toBe(2);
  });
  it('counts the positions of one thought, and keeps the count until the next', () => {
    expect([0, 1, 3, 4, 5].map((t) => seenAt(game, t))).toEqual([0, 150, 450, 450, 0]);
    expect(seenIn(game, 8, 1)).toBe(450);
    expect(seenIn(game, 8, 3)).toBe(0);
  });
  it('is found by its plug and its thought', () => {
    expect(gameOf(games, 1, 1)).toBe(game);
    expect(gameOf(games, 2, 1)).toBeUndefined();
  });
});

const real = json as unknown as Games;
const head = opening as unknown as Head;
describe('the games as they were recorded', () => {
  it('has one for each server and each thought, and one that nobody disturbed', () => {
    for (const server of [1, 2, 3]) for (const thought of [1, 2, 3]) expect(gameOf(real, server, thought), `${server} ${thought}`).toBeTruthy();
    expect(nobodys(real).pulled).toBeNull();
    expect([head.many, head.resets]).toEqual([real.games.length, real.games.length - 1]);
  });
  it('has no engine on a server without power, and each on the server that lends its processor or at home', () => {
    for (const { looks } of real.games)
      for (const { engines, servers } of looks)
        for (const [on, , , cpu] of engines) {
          expect(servers[on]).not.toBe('o');
          expect(on === 0 || on === cpu >> 1).toBe(true);
        }
  });
  it('has the engines of a lost server at home within a second, and slower from then on', () => {
    for (const one of real.games.filter(({ server }) => server !== null)) {
      const silent = returned(one) - one.pulled!;
      expect(silent).toBeGreaterThan(0);
      expect(silent).toBeLessThan(1.2);
    }
    const one = gameOf(real, 2, 1)!;
    expect(rateAt(one, one.pulled! + 3.5, 2)).toBeLessThan(rateAt(one, one.pulled! - 0.1, 2) * 0.9);
  });
  it('went on slower after every loss, by what the page says of it', () => {
    for (const one of real.games.filter(({ server }) => server !== null)) {
      const { before, after } = slower(one)!;
      expect(after, `${one.server} ${one.thought}`).toBeLessThan(before * 0.9);
      expect(after).toBeGreaterThan(before * 0.4);
    }
    expect(slower(nobodys(real))).toBeNull();
  });
  it('says nothing of a moment in which nothing was written down', () => {
    const one = gameOf(real, 2, 1)!;
    expect(rateAt(one, returned(one) - 0.05)).toBe(0);
    for (const { at, rate } of thoughtLine(one, real.begun, 1)) expect(at > 0 && rate >= 0).toBe(true);
  });
});

describe('what the page plays', () => {
  const begins = () => {
    const play = new Play(head);
    play.has(real);
    return play;
  };
  it('stands at the first picture until the games are here, and keeps a press', () => {
    const play = new Play(head);
    expect(play.told().there).toBe(false);
    expect(play.pull(2)).toBe(false);
    play.has(real);
    expect(play.told().pulled).toBe(2);
  });
  it('goes on in the game in which that plug was pulled in that thought', () => {
    const play = begins();
    play.goes(12);
    expect(play.told().thought).toBe(2);
    expect(play.pull(3)).toBe(true);
    expect([play.told().game!.server, play.told().game!.thought, play.t]).toEqual([3, 2, play.told().game!.pulled]);
    // One plug at a time.
    expect(play.pull(1)).toBe(false);
  });
  it('comes to the mate with every server dark that may be, and to its return', () => {
    for (const server of [1, 2, 3]) {
      const play = begins();
      play.pull(server);
      for (let i = 0; i < 4000 && !play.told().over; i++) play.goes(0.05);
      expect(play.told()).toMatchObject({ mate: 'you', over: true, pulled: server });
    }
  });
  it('begins again by itself only while nobody has touched it', () => {
    const play = begins();
    for (let i = 0; i < 900; i++) play.goes(0.05);
    expect(play.told().mate).toBeNull();
  });
});
