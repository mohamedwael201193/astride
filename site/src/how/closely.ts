// One loss of the recorded games, looked at closely: what each engine got done between one answer of the machine and the
// next. Nothing lies between two answers that was not heard: the time in which nobody was answered is a piece of its own.
import { type Game, returned } from '../kill/games';

export type Piece = { from: number; to: number; rate: number; /** Nobody was answered. */ silent: boolean; on: number };
export type Row = { was: number; cpu: number; pieces: Piece[] };

/** From so many seconds before the button to so many after it. Rates are parts of the highest one. */
export function closely(game: Game, before = 2, after = 3.6): { rows: Row[]; silence: number } {
  const pulled = game.pulled!;
  const back = returned(game);
  const looks = game.looks.filter((look) => look.t >= pulled - before && look.t <= pulled + after && look.thinks);
  const last = [...looks].reverse().find((look) => look.t <= pulled)!;
  const rows = last.engines.map(([was, , , cpu], i): Row => {
    const pieces: Piece[] = [];
    for (let n = 1; n < looks.length; n++) {
      const [a, b] = [looks[n - 1]!, looks[n]!];
      if (a.moves !== b.moves) continue;
      const silent = a.t <= pulled && b.t >= back;
      pieces.push({ from: a.t - pulled, to: b.t - pulled, rate: Math.max(0, b.engines[i]![1] - a.engines[i]![1]) / (b.t - a.t), silent, on: b.engines[i]![0] });
    }
    return { was, cpu, pieces };
  });
  const most = Math.max(...rows.flatMap((row) => row.pieces.map((piece) => (piece.silent ? 0 : piece.rate))));
  for (const row of rows) for (const piece of row.pieces) piece.rate = Math.min(1, piece.rate / most);
  rows.sort((a, b) => b.was - a.was || b.cpu - a.cpu);
  return { rows, silence: back - last.t };
}
