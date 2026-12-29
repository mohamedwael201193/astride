// What happens in the hero: blocks are bolted on one by one while the shaft turns, and whoever looks may pull the plug
// of one. What ran there goes on at home, in the bores that were kept for it, and after a while a new block takes the
// place.
import type { Engine, Server } from './engine';

export type Now = { on: number; lost: number | null; coming: boolean };

/** One machine of eight processors on four servers of two. */
export const SERVERS: Server[] = [0, 1, 2, 3].map((at) => ({ name: `worker-${at}`, runs: [2 * at, 2 * at + 1] }));

const LAST = SERVERS.length - 1;
/** Between a block that is there and the next one. */
const NEXT = 0.55;
/** A plug is out: its processors go on at home at once, the block is taken off, and a new one comes. */
const HOME = 0.14;
const OFF = 2.3;
const ANEW = 3.5;
/** How long all of it runs before a plug is pulled by itself, for whoever only looks. */
const CALM = 7;

export class Show {
  private lost: number | null = null;
  private since = 0;
  private step = 0;
  private there = 1;
  private settled = 0;
  private byHand = false;
  /** The one that is next to go, by itself or by the button. */
  victim = 2;

  constructor(private engine: Engine, private tells: (now: Now) => void) {
    this.settled = engine.stage.clock + 0.35;
  }

  /** All of them on, at once: for a picture that stands. */
  all() {
    for (let at = 1; at <= LAST; at++) this.engine.bolts(at, 'at once');
    this.there = SERVERS.length;
    this.spreads('at once');
    this.tell();
  }

  get isWhole() {
    return this.lost === null && this.there === SERVERS.length;
  }

  private tell() {
    this.tells({ on: this.there, lost: this.lost, coming: this.lost !== null && this.step > 2 });
  }

  /** Who is away: those whose server is there. */
  private spreads(how: 'cross' | 'at once' = 'cross') {
    const on = SERVERS.slice(1, this.lost === null ? this.there : undefined).filter((_, at) => at + 1 !== this.lost);
    this.engine.away(on.flatMap((one) => one.runs), how);
    this.engine.runs(on.length + 1);
  }

  /** Pulls this plug, if the block is there and no other one is out. */
  pulls(server: number, byHand = true) {
    if (!this.isWhole || server < 1 || this.engine.stands(server) !== 'on') return false;
    const { stage } = this.engine;
    this.byHand ||= byHand;
    this.lost = server;
    this.since = stage.clock;
    this.step = 0;
    this.engine.runs(LAST);
    this.engine.loses(server, stage.still ? 'at once' : 'now');
    if (stage.still) {
      this.spreads('at once');
      this.engine.still();
    }
    this.tell();
    return true;
  }

  /** With nothing that moves: the new block is there at once. */
  mends() {
    if (this.lost === null) return;
    this.engine.lifts(this.lost, 'at once');
    this.engine.bolts(this.lost, 'at once');
    this.ends();
    this.spreads('at once');
    this.engine.still();
    this.tell();
  }

  private ends() {
    this.victim = (this.lost! % LAST) + 1;
    this.lost = null;
    this.settled = this.engine.stage.clock;
  }

  /** On every frame. */
  goes() {
    const { engine } = this;
    const now = engine.stage.clock;
    if (this.lost !== null) {
      const t = now - this.since;
      const is = this.lost;
      if (this.step === 0 && t > HOME) {
        this.step = 1;
        this.spreads();
      } else if (this.step === 1 && t > OFF) {
        this.step = 2;
        engine.lifts(is);
      } else if (this.step === 2 && t > ANEW) {
        this.step = 3;
        engine.bolts(is);
        this.tell();
      } else if (this.step === 3 && engine.stands(is) === 'on') {
        this.ends();
        this.spreads();
        this.tell();
      }
    } else if (this.there <= LAST) {
      if (engine.stands(this.there) === 'off' && now > this.settled + NEXT) engine.bolts(this.there);
      if (engine.stands(this.there) === 'on') {
        this.there++;
        this.settled = now;
        this.spreads();
        this.tell();
      }
    } else if (!this.byHand && now > this.settled + CALM) this.pulls(this.victim, false);
  }
}
