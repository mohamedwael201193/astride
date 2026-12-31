/** The pieces as lamps, nine by nine: what is lit of each. */
const DRAWN: Record<string, string> = {
  p: '.........|.........|...###...|...###...|...###...|....#....|...###...|..#####..|.........',
  n: '.........|...##....|..#####..|.##.####.|.#######.|....###..|...####..|..######.|.........',
  b: '....#....|...###...|..##.##..|..#.#.#..|..#####..|...###...|...###...|.#######.|.........',
  r: '.........|.##.#.##.|.#######.|..#####..|..#####..|..#####..|..#####..|.#######.|.........',
  q: '#...#...#|#.#.#.#.#|#.#####.#|.#######.|..#####..|...###...|..#####..|.#######.|.........',
  k: '....#....|...###...|....#....|.###.###.|#########|.#######.|..#####..|.#######.|.........',
};
export const lampsOf = (piece: string): [x: number, y: number][] =>
  DRAWN[piece.toLowerCase()]!.split('|').flatMap((row, y) => [...row].flatMap((one, x) => (one === '#' ? [[x, y] as [number, number]] : [])));

/** Which piece stands where, by the name of its square. White is written large. */
export type Board = Record<string, string>;
const FILES = 'abcdefgh';

export function begins(): Board {
  const board: Board = {};
  [...FILES].forEach((file, i) => {
    board[`${file}1`] = 'RNBQKBNR'[i]!;
    board[`${file}2`] = 'P';
    board[`${file}7`] = 'p';
    board[`${file}8`] = 'rnbqkbnr'[i]!;
  });
  return board;
}

/** The board after a move that the recorded games have: a king that castles takes its rook along. */
export function after(board: Board, move: string): Board {
  const [from, to] = [move.slice(0, 2), move.slice(2, 4)];
  const { [from]: piece, ...rest } = board;
  if (!piece) throw new Error(`nothing stands on ${from}`);
  const next: Board = { ...rest, [to]: move[4] ? (piece === 'P' ? move[4].toUpperCase() : move[4]) : piece };
  if (piece.toLowerCase() === 'k' && Math.abs(from.charCodeAt(0) - to.charCodeAt(0)) === 2) {
    const [rook, beside] = to[0] === 'g' ? [`h${to[1]}`, `f${to[1]}`] : [`a${to[1]}`, `d${to[1]}`];
    next[beside] = next[rook]!;
    delete next[rook];
  }
  return next;
}

export const boardAt = (moves: string[], many: number) => moves.slice(0, many).reduce(after, begins());
/** From the top left of the board, the person's side below. */
export const place = (square: string): [x: number, y: number] => [FILES.indexOf(square[0]!), 8 - +square[1]!];
