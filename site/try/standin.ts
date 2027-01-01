// A stand-in for the real servers, to build and to test the live game without them: it answers as `worker/try/plug/plugs`
// and `chess` do, and plays badly. It is never in the built page.
//   node try/standin.ts [port], then LIVE=http://localhost:8790 npx vite --port 5260
import { createServer } from 'node:http';
import { pathToFileURL } from 'node:url';

type Board = (string | null)[];
type State = { board: Board; side: 'w' | 'b'; castles: string; behind: number };
const at = (square: string) => square.charCodeAt(0) - 97 + (Number(square[1]) - 1) * 8;
const named = (i: number) => `${'abcdefgh'[i % 8]}${Math.floor(i / 8) + 1}`;
const white = (piece: string) => piece === piece.toUpperCase();
const LINES = { n: [[1, 2], [2, 1], [-1, 2], [-2, 1], [1, -2], [2, -1], [-1, -2], [-2, -1]], b: [[1, 1], [1, -1], [-1, 1], [-1, -1]], r: [[1, 0], [-1, 0], [0, 1], [0, -1]] } as const;
const WAYS: Record<string, readonly (readonly [number, number] | readonly number[])[]> = { n: LINES.n, b: LINES.b, r: LINES.r, q: [...LINES.b, ...LINES.r], k: [...LINES.b, ...LINES.r] };

const begins = (): State => {
  const board: Board = Array(64).fill(null);
  [...'RNBQKBNR'].forEach((piece, file) => ((board[file] = piece), (board[8 + file] = 'P'), (board[48 + file] = 'p'), (board[56 + file] = piece.toLowerCase())));
  return { board, side: 'w', castles: 'KQkq', behind: -1 };
};
const step = (from: number, dx: number, dy: number) => {
  const [x, y] = [(from % 8) + dx, Math.floor(from / 8) + dy];
  return x < 0 || y < 0 || x > 7 || y > 7 ? -1 : y * 8 + x;
};
const isHit = ({ board }: State, square: number, by: 'w' | 'b') => {
  const is = (i: number, kinds: string) => i >= 0 && !!board[i] && white(board[i]!) === (by === 'w') && kinds.includes(board[i]!.toLowerCase());
  for (const dx of [-1, 1]) if (is(step(square, dx, by === 'w' ? -1 : 1), 'p')) return true;
  for (const [dx, dy] of WAYS.n!) if (is(step(square, dx!, dy!), 'n')) return true;
  for (const [dx, dy] of WAYS.k!) {
    if (is(step(square, dx!, dy!), 'k')) return true;
    for (let i = step(square, dx!, dy!); i >= 0; i = step(i, dx!, dy!)) {
      if (!board[i]) continue;
      if (is(i, dx && dy ? 'bq' : 'rq')) return true;
      break;
    }
  }
  return false;
};
const goes = (state: State, move: string): State => {
  const [from, to] = [at(move.slice(0, 2)), at(move.slice(2, 4))];
  const board = [...state.board];
  const piece = board[from]!;
  board[to] = move[4] ? (white(piece) ? move[4].toUpperCase() : move[4]) : piece;
  board[from] = null;
  const kind = piece.toLowerCase();
  if (kind === 'p' && to === state.behind) board[to + (white(piece) ? -8 : 8)] = null;
  if (kind === 'k' && Math.abs(to - from) === 2) {
    const [rook, beside] = to > from ? [to + 1, to - 1] : [to - 2, to + 1];
    board[beside] = board[rook]!;
    board[rook] = null;
  }
  const touched = `${move.slice(0, 2)} ${move.slice(2, 4)}`;
  const castles = [...state.castles].filter((one) => !touched.includes({ K: 'h1', Q: 'a1', k: 'h8', q: 'a8' }[one]!) && !touched.includes(one < 'a' ? 'e1' : 'e8')).join('');
  return { board, side: state.side === 'w' ? 'b' : 'w', castles, behind: kind === 'p' && Math.abs(to - from) === 16 ? (from + to) / 2 : -1 };
};
const inCheck = (state: State, side: 'w' | 'b') => isHit(state, state.board.indexOf(side === 'w' ? 'K' : 'k'), side === 'w' ? 'b' : 'w');
export function may(state: State): string[] {
  const { board, side, castles, behind } = state;
  const all: string[] = [];
  board.forEach((piece, from) => {
    if (!piece || white(piece) !== (side === 'w')) return;
    const kind = piece.toLowerCase();
    const add = (to: number) => {
      const last = kind === 'p' && (to < 8 || to > 55);
      for (const as of last ? ['q', 'r', 'b', 'n'] : ['']) all.push(named(from) + named(to) + as);
    };
    if (kind === 'p') {
      const up = side === 'w' ? 1 : -1;
      const one = step(from, 0, up);
      if (one >= 0 && !board[one]) {
        add(one);
        const two = step(one, 0, up);
        if (Math.floor(from / 8) === (side === 'w' ? 1 : 6) && !board[two]) add(two);
      }
      for (const dx of [-1, 1]) {
        const to = step(from, dx, up);
        if (to >= 0 && ((board[to] && white(board[to]!) !== white(piece)) || to === behind)) add(to);
      }
      return;
    }
    for (const [dx, dy] of WAYS[kind]!)
      for (let to = step(from, dx!, dy!); to >= 0; to = step(to, dx!, dy!)) {
        if (board[to] && white(board[to]!) === white(piece)) break;
        add(to);
        if (board[to] || 'nk'.includes(kind)) break;
      }
    if (kind === 'k' && !inCheck(state, side)) {
      const [short, long] = side === 'w' ? ['K', 'Q'] : ['k', 'q'];
      const by = side === 'w' ? 'b' : 'w';
      if (castles.includes(short!) && !board[from + 1] && !board[from + 2] && !isHit(state, from + 1, by)) add(from + 2);
      if (castles.includes(long!) && !board[from - 1] && !board[from - 2] && !board[from - 3] && !isHit(state, from - 1, by)) add(from - 2);
    }
  });
  return all.filter((move) => !inCheck(goes(state, move), side));
}

type Game = { state: State; moves: string[]; thinks: boolean; until: number };
const NAMES = ['worker-0', 'worker-1', 'worker-2', 'worker-3'];

/** The servers and the machine, by a clock that is given. */
export class StandIn {
  private games = new Map<string, Game>();
  private out: { name: string; at: number } | null = null;
  private pulled = 3;
  private last: { name: string; at: number; back: number }[] = [];
  private nodes = 0;
  private was: number;
  private began: number;
  private now: () => number;
  private thinks: number;
  private back: number;
  private silence: number;
  constructor(now: () => number, thinks = 6, back = 30, silence = 0.6) {
    this.now = now;
    this.thinks = thinks;
    this.back = back;
    this.silence = silence;
    this.was = this.began = now();
  }

  private plugs() {
    const now = this.now();
    if (this.out && now - this.out.at > this.back) {
      this.last.push({ ...this.out, back: now - this.out.at });
      this.out = null;
    }
    return {
      servers: NAMES.map((name, i) => ({ name, home: !i, lends: this.out?.name === name ? 0 : 2, state: !i ? 'home' : this.out?.name === name ? 'out' : 'lends' })),
      away: [2, 3, 4, 5, 6, 7].filter((cpu) => NAMES[cpu >> 1] !== this.out?.name),
      pulled: this.pulled, out: this.out && { name: this.out.name, for: Math.round((now - this.out.at) * 10) / 10, late: false }, last: this.last.slice(-5), longest: 0.86, now,
    };
  }
  private machine() {
    const now = this.now();
    for (const game of this.games.values())
      if (game.thinks && now >= game.until) {
        const can = may(game.state);
        // It takes what it can, or anything.
        const move = can.find((one) => game.state.board[at(one.slice(2, 4))]) ?? can[Math.floor(can.length / 3)]!;
        game.state = goes(game.state, move);
        game.moves.push(move);
        game.thinks = false;
      }
    const asked = [...this.games.values()].find((game) => game.thinks);
    this.nodes += (now - this.was) * (this.out ? 1.4e6 : 2e6);
    this.was = now;
    const can = asked ? may(asked.state) : [];
    return { processors: 8, running: Math.round(now - this.began + 7000), answered: 12, games: this.games.size, thinks: !!asked, broken: null, engines: Array.from({ length: 8 }, (_, on) => ({ on, nodes: Math.round(this.nodes * (1 + on / 40)), depth: 9, score: 0, of: can[(on * 3) % Math.max(1, can.length)] ?? null, thinks: true })) };
  }
  private says(game: Game) {
    const can = may(game.state);
    const check = inCheck(game.state, game.state.side);
    const over = can.length ? null : check ? { how: 'checkmate', won: game.state.side === 'w' ? 'machine' : 'you' } : { how: 'stalemate', won: 'nobody' };
    return { board: '', moves: game.moves, can: game.thinks || over || game.state.side === 'b' ? [] : can, thinks: game.thinks, check, over };
  }
  /** Whether the machine says nothing now, as in the moment after a loss. */
  get isSilent() {
    return !!this.out && this.now() - this.out.at < this.silence;
  }
  answers(path: string, said?: string): { status: number; body: unknown } {
    if (path === '/plugs') return { status: 200, body: this.plugs() };
    if (path.startsWith('/pull/')) {
      const name = path.slice(6);
      if (!NAMES.slice(1).includes(name)) return { status: 404, body: { said: 'no such plug', ...this.plugs() } };
      this.plugs();
      if (this.out) return { status: 409, body: { said: `${this.out.name} is out already: one at a time`, ...this.plugs() } };
      this.out = { name, at: this.now() };
      this.pulled++;
      return { status: 200, body: { said: 'pulled', ...this.plugs() } };
    }
    const machine = this.machine();
    if (path === '/machine') return { status: 200, body: machine };
    if (path === '/game' && said !== undefined) {
      const game: Game = { state: begins(), moves: [], thinks: false, until: 0 };
      for (const move of said.split(' ').filter(Boolean)) {
        if (!may(game.state).includes(move)) return { status: 400, body: { error: 'a game cannot begin so' } };
        game.state = goes(game.state, move);
        game.moves.push(move);
      }
      const name = `game-${this.games.size + 1}`;
      this.games.set(name, game);
      return { status: 200, body: { game: name, ...this.says(game) } };
    }
    const game = this.games.get(path.slice('/game/'.length));
    if (!game) return { status: 404, body: { error: 'no such game' } };
    if (said === undefined) return { status: 200, body: { ...this.says(game), before: 0, machine } };
    if (!this.says(game).can.includes(said)) return { status: 409, body: { error: 'that move cannot be made now' } };
    game.state = goes(game.state, said);
    game.moves.push(said);
    game.thinks = may(game.state).length > 0;
    game.until = this.now() + this.thinks;
    return { status: 200, body: this.says(game) };
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const port = Number(process.argv[2] ?? 8790);
  const all = new StandIn(() => Date.now() / 1000);
  createServer(async (request, response) => {
    let said = '';
    for await (const part of request) said += part;
    const path = request.url!;
    // The machine itself answers late after a loss; what the home says of the servers does not wait for it.
    while (all.isSilent && !path.startsWith('/plugs') && !path.startsWith('/pull')) await new Promise((on) => setTimeout(on, 40));
    const { status, body } = all.answers(path, request.method === 'POST' ? said.trim() : undefined);
    response.writeHead(status, { 'Content-Type': 'application/json' }).end(JSON.stringify(body));
  }).listen(port, () => console.log(`a stand-in for the live servers: http://localhost:${port}`));
}
