import { describe, expect, it } from 'vitest';

import { after, begins, boardAt, lampsOf } from './board';
import { type Game, type Games, gameOf, lookAt, seenAt, seenIn, thoughtAt } from './games';

const looks = [0, 1, 2, 3].map((t) => ({ t, moves: 9, thinks: true, engines: [[0, t * 100, 'g5g2'], [1, t * 50, null]] as [number, number, string | null][], servers: 'hlll' }));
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
