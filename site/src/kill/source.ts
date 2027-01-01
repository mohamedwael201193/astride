// What the scene and the words of the page show of a game: they do not ask whether it is a recording or happens now.
import type { Look } from './games';

export type Told = {
  /** It can go on: the recording is here, or the servers answer. */
  there: boolean;
  live: boolean;
  /** One game, by a name: another name is another board. */
  name: string;
  /** All of its moves, and in `look` how many of them have been made. */
  moves: string[];
  look: Look;
  t: number;
  /** The server that is dark because of a button, or null. */
  pulled: number | null;
  /** Seconds since then. */
  since: number;
  /** The machine has not been heard since. */
  silent: boolean;
  /** Who was mated. */
  mate: 'you' | 'machine' | null;
  /** All of it has been seen. */
  over: boolean;
  faster: boolean;
  /** Positions looked at for this move, and in a second now. */
  seen: number;
  rate: number;
  /** Goes up whenever a server dies, so that it is seen to die once. */
  deaths: number;
};

export interface Source {
  told(): Told;
  /** Said at once, and whenever something in it has changed. */
  hears(one: (told: Told) => void): () => void;
  /** Time goes by. Called only while somebody looks. */
  goes(dt: number): void;
  /** For how long nobody is answered after a button, in seconds: how long a light is on its way home. */
  readonly silence: number;
  /** This server goes dark. */
  pull(server: number): void;
}

/** Tells all who listen, but only when something is another than before. */
export class Hearers {
  private all = new Set<(told: Told) => void>();
  private last = '';
  add(one: (told: Told) => void, now: Told) {
    this.all.add(one);
    one(now);
    return () => void this.all.delete(one);
  }
  tell(now: Told, key: string) {
    if (key === this.last) return;
    this.last = key;
    this.all.forEach((one) => one(now));
  }
}
