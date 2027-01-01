// What the page plays: one of the recorded games at one moment of it. The scene looks at it for every picture, the words
// of the page only when something in it changed.
import { type Game, type Games, gameOf, type Look, lookAt, nobodys, rateAt, returned, seenAt, seenIn, sum, thoughtAt } from './games';

/** What is there before the games are: enough for the first picture. */
export type Head = Omit<Games, 'games'> & { first: Look; many: number; resets: number };
export type Told = {
  there: boolean;
  game: Game | null;
  look: Look;
  t: number;
  /** The server that the visitor switched off in this game, or null. */
  pulled: number | null;
  /** Seconds since then. */
  since: number;
  /** Nobody has been answered since then. */
  silent: boolean;
  mate: boolean;
  /** All of the recording has been seen. */
  over: boolean;
  faster: boolean;
  /** The thought it is in, from 1 on. */
  thought: number;
  /** Positions looked at for this move, in a second now, and for the same move in the game that nobody disturbed. */
  seen: number;
  rate: number;
  usual: number;
  /** How many games this visitor has begun. */
  began: number;
};

/** After the mate nothing is left to see but the server coming back: that goes by faster, and the page says so. */
export const FASTER = 8;
/** How long the mate is looked at before that. */
const STAYS = 4;
/** After how long a game that nobody touched begins again by itself. */
const AGAIN = 7;

export class Play {
  private games: Games | null = null;
  private game: Game | null = null;
  private heard = new Set<(told: Told) => void>();
  private asked: number | null = null;
  private last = '';
  private mated = Infinity;
  private usual: number[] = [];
  private rested = 0;
  t = 0;
  began = 0;
  /** Nothing moves by itself for a person who asked for that, until they press. */
  waits = false;

  constructor(readonly head: Head) {}

  /** The games are here. It goes on from the first picture, in which the machine thinks already. */
  has(games: Games, at = this.head.first.t) {
    this.games = games;
    this.usual = [1, 2, 3].map((thought) => seenIn(nobodys(games), games.begun, thought));
    this.begins(nobodys(games), at);
    if (this.asked !== null) this.pull(this.asked);
  }
  private begins(game: Game, t: number) {
    this.game = game;
    this.rested = 0;
    this.t = t;
    this.mated = game.looks.find((look) => look.moves === this.head.moves.length)?.t ?? Infinity;
    this.tells();
  }

  /** This server goes dark, in the thought that the machine is in. A press before the games are here is kept. */
  pull(server: number): boolean {
    if (!this.games || !this.game) {
      this.asked = server;
      return false;
    }
    this.asked = null;
    const now = this.told();
    if (now.pulled !== null || now.mate) return false;
    const game = gameOf(this.games, server, Math.min(3, now.thought));
    if (!game) return false;
    this.waits = false;
    this.began++;
    this.begins(game, game.pulled!);
    return true;
  }
  again() {
    if (!this.games) return;
    this.waits = false;
    this.begins(nobodys(this.games), 0);
  }
  /** Time goes by. */
  goes(dt: number) {
    const { game } = this;
    if (!game || this.waits) return;
    const end = game.looks.at(-1)!.t;
    if (this.t >= end) {
      this.rested += dt;
      if (!this.began && this.rested > AGAIN) this.begins(nobodys(this.games!), 0);
      return;
    }
    this.t = Math.min(end, this.t + dt * (this.t > this.mated + STAYS ? FASTER : 1));
    this.tells();
  }

  told(): Told {
    const { game, t, head } = this;
    const look = game ? lookAt(game, t) : head.first;
    const thought = Math.min(3, thoughtAt(head, look));
    const pulled = game?.server != null && t >= game.pulled! ? game.server : null;
    return {
      there: !!game,
      game,
      look,
      t,
      pulled,
      since: pulled === null ? 0 : t - game!.pulled!,
      silent: pulled !== null && look.t <= game!.pulled!,
      mate: look.moves === head.moves.length,
      over: !!game && t >= game.looks.at(-1)!.t,
      faster: t > this.mated + STAYS,
      thought,
      seen: game ? seenAt(game, t) : sum(head.first),
      rate: game ? rateAt(game, t) : 0,
      usual: this.usual[thought - 1] ?? 0,
      began: this.began,
    };
  }
  /** For how long nobody is answered after the plug, in seconds. */
  get silent() {
    return this.game?.pulled != null ? returned(this.game) - this.game.pulled : 0;
  }

  hears(one: (told: Told) => void) {
    this.heard.add(one);
    one(this.told());
    return () => void this.heard.delete(one);
  }
  private tells() {
    const now = this.told();
    const key = `${now.look.t} ${now.pulled} ${now.silent} ${now.faster} ${now.over} ${Math.floor(now.since)}`;
    if (key === this.last) return;
    this.last = key;
    this.heard.forEach((one) => one(now));
  }
}
