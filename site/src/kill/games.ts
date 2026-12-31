/** One look at a recorded game: what `record` kept, as `data.py` wrote it shorter. */
export type Look = {
  t: number;
  /** How many moves have been made. */
  moves: number;
  thinks: boolean;
  /** Of each engine: the server that runs it, the positions it has looked at in this thought, and the move that it likes. */
  engines: [on: number, nodes: number, of: string | null][];
  /** Of each server, home first: h home, l lends, o its plug is out, c it is coming back. */
  servers: string;
};
export type Game = {
  /** The server that was reset, and in which of the machine's thoughts: none for the game that nobody disturbed. */
  server: number | null;
  thought: number;
  pulled: number | null;
  /** The longest that one question to the machine waited for its answer, in seconds. */
  longest: number;
  /** When the server lent again, in seconds from the pull. */
  back: number | null;
  /** How long the server's kernel had been up, by its own word, before and after. */
  up: [before: number, after: number] | null;
  looks: Look[];
};
export type Games = { day: string; tree: string; where: string; names: string[]; moves: string[]; begun: number; games: Game[] };

/** The last look at or before this moment. */
export function lookAt({ looks }: Game, t: number): Look {
  let [low, high] = [0, looks.length - 1];
  while (low < high) {
    const middle = (low + high + 1) >> 1;
    if (looks[middle]!.t <= t) low = middle;
    else high = middle - 1;
  }
  return looks[low]!;
}

/** Which of its thoughts the machine is in, from one on; between two of them, the next. */
export function thoughtAt(games: Games, look: Look) {
  const made = look.moves - games.begun;
  return Math.max(1, Math.ceil((made + (look.thinks ? 0 : 1)) / 2));
}

/** Positions in a second, by the looks of the last second and a half of this thought. */
export function speedAt(game: Game, t: number) {
  const now = lookAt(game, t);
  if (!now.thinks) return null;
  const from = game.looks.find((look) => look.t >= t - 1.5 && look.moves === now.moves && look.thinks);
  if (!from || now.t - from.t < 0.5) return null;
  const sum = (look: Look) => look.engines.reduce((all, [, nodes]) => all + nodes, 0);
  return (sum(now) - sum(from)) / (now.t - from.t);
}

/** The recorded game in which this plug was pulled in this thought. */
export const gameOf = (games: Games, server: number, thought: number) => games.games.find((game) => game.server === server && game.thought === thought);
export const nobodys = (games: Games) => games.games.find((game) => game.server === null)!;
