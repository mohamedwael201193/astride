// The same game against the machine itself, as it is at this moment: what `worker/try/plug/plugs` says of the servers and
// `chess` of its engines, asked some twice a second while somebody looks. Nothing is shown that was not heard.
import type { Look } from './games';
import { Hearers, type Source, type Told } from './source';

type Server = { name: string; home: boolean; lends: number; state: 'home' | 'lends' | 'out' | 'comes' };
export type Plugs = { servers: Server[]; away: number[]; pulled: number; out: { name: string; for: number; late: boolean } | null; last: { name: string; back: number }[]; longest: number; now: number };
type Engine = { on: number; nodes: number; of: string | null; thinks: boolean };
type Machine = { processors: number; running: number; answered: number; engines: Engine[]; thinks: boolean };
type Over = { how: string; won: 'machine' | 'you' | 'nobody' };
type Game = { game?: string; board: string; moves: string[]; can: string[]; thinks: boolean; check: boolean; over: Over | null; before?: number; machine?: Machine };
export type Ask = (path: string, said?: string) => Promise<{ status: number; body: unknown }>;

const BASE = '/live';
/** How often it is asked, and after how long without an answer it is taken to be silent, and then to be gone, in seconds. */
const EACH = 0.45;
const SILENT = 1.3;
export const GONE = 10;
/** For how long after a loss silence is put down to the loss. The longest that was ever measured is below it. */
const STUNNED = 3;

const overHttp: Ask = async (path, said) => {
  const calls = new AbortController();
  const ends = setTimeout(() => calls.abort(), 9000);
  try {
    const answer = await fetch(`${BASE}${path}`, { method: said === undefined ? 'GET' : 'POST', body: said, signal: calls.signal, cache: 'no-store' });
    return { status: answer.status, body: await answer.json() };
  } finally {
    clearTimeout(ends);
  }
};

const isPlugs = (one: unknown): one is Plugs => {
  const of = one as Plugs | null;
  return !!of && typeof of === 'object' && Array.isArray(of.servers) && of.servers.length === 4 && of.servers.every((server) => typeof server?.name === 'string' && ['home', 'lends', 'out', 'comes'].includes(server.state)) && of.servers[0]!.home && Array.isArray(of.away) && typeof of.now === 'number';
};

/** Whether the real servers are there now: asked once, with some patience, and quiet about it if they are not. */
export async function isLive(ask: Ask = overHttp, patience = 2500): Promise<Live | null> {
  try {
    const late = new Promise<never>((_, no) => setTimeout(() => no(new Error('late')), patience));
    const { status, body } = await Promise.race([ask('/plugs'), late]);
    return status === 200 && isPlugs(body) ? new Live(body, ask) : null;
  } catch {
    return null;
  }
}

const LETTER = { home: 'h', lends: 'l', out: 'o', comes: 'c' } as const;

export type Said = {
  /** The game's own words: whose move it is, and how many wait before it. */
  can: string[];
  thinks: boolean;
  before: number;
  check: boolean;
  over: Over | null;
  names: string[];
  /** The server without power, for how long, and whether this visitor did it. */
  out: { name: string; for: number; mine: boolean; late: boolean } | null;
  /** Whether a button may be pressed now. */
  may: boolean;
  /** How long the last one that was killed took to come back, in seconds. */
  back: number | null;
  /** How many have been killed so far, and the longest that the machine was ever silent, in seconds. */
  pulled: number;
  longest: number;
  /** It has not been heard since a server went dark, and that was only just now: later the silence may have any reason. */
  stunned: boolean;
  /** For how long the machine has been running, in seconds. */
  running: number;
  /** What a button or a move was answered, if that was no. */
  no: string | null;
  /** Seconds since anything was heard, once that is long. */
  unheard: number;
  gone: boolean;
  /** A word is on its way. */
  waits: boolean;
};

export class Live implements Source {
  private plugs: Plugs;
  private machine: Machine | null = null;
  private game: Game | null = null;
  private name = '';
  private hearers = new Hearers();
  private clock = 0;
  private heardAt = 0;
  private plugsAt = 0;
  private asks = { plugs: false, machine: false };
  private next = 0;
  private deaths = 0;
  private dark: { server: number; at: number } | null = null;
  private mine: string | null = null;
  private no: string | null = null;
  private sent = false;
  private counts: { at: number; nodes: number }[] = [];
  silence = 0.7;

  constructor(plugs: Plugs, private ask: Ask) {
    this.plugs = plugs;
  }

  private get each() {
    return Math.max(1, this.plugs.servers[0]!.lends);
  }
  /** The server that runs this processor: one that is away is at the server that lends it, unless that has no power. */
  private runs(cpu: number) {
    const lender = Math.floor(cpu / this.each);
    return this.plugs.away.includes(cpu) && this.plugs.servers[lender]?.state === 'lends' ? lender : 0;
  }

  /** A new game, the visitor's move. */
  async begins() {
    await this.says('/game', '', (body) => {
      const game = body as Game;
      this.name = game.game ?? '';
      this.game = game;
      this.counts = [];
    });
  }
  /** One of the moves that may be made: from a square to another. */
  async moves(from: string, to: string) {
    const can = this.game?.can.filter((move) => move.startsWith(from + to)) ?? [];
    const move = can.find((one) => one.endsWith('q')) ?? can[0];
    if (!move || this.sent) return;
    await this.says(`/game/${this.name}`, move, (body) => {
      this.game = { ...(body as Game), before: 0 };
      this.counts = [];
    });
  }
  pull(server: number) {
    const name = this.plugs.servers[server]?.name;
    if (!name || !this.said().may) return;
    void this.says(`/pull/${name}`, '', (body) => {
      this.mine = name;
      this.takes(body as Plugs);
    });
  }
  /** Says something, and takes the answer only if it is a yes. */
  private async says(path: string, what: string, yes: (body: unknown) => void) {
    this.sent = true;
    this.no = null;
    this.tells();
    try {
      const { status, body } = await this.ask(path, what);
      if (status === 200) {
        this.heardAt = this.clock;
        yes(body);
      } else this.no = (body as { said?: string; error?: string }).said ?? (body as { error?: string }).error ?? `it said ${status}`;
      if (status !== 200 && isPlugs(body)) this.takes(body);
    } catch {
      this.no = 'nobody answered';
    }
    this.sent = false;
    this.tells();
  }

  private takes(plugs: Plugs) {
    if (!isPlugs(plugs)) return;
    const was = this.plugs;
    this.plugs = plugs;
    this.plugsAt = this.clock;
    const out = plugs.servers.findIndex((one) => one.state === 'out');
    if (out > 0 && was.servers[out]?.state !== 'out') {
      this.deaths++;
      this.dark = { server: out, at: this.clock };
      // What was heard before it does not count as an answer.
      this.heardAt = Math.min(this.heardAt, this.clock - 0.01);
    }
    if (out < 0) this.dark = null;
    else this.dark ??= { server: out, at: this.clock - (plugs.out?.for ?? 0) };
    if (!plugs.out) this.mine = null;
  }

  goes(dt: number) {
    this.clock += dt;
    if (this.clock >= this.next) {
      this.next = this.clock + EACH;
      void this.polls();
    }
    this.tells();
  }
  private async polls() {
    if (!this.asks.plugs) {
      this.asks.plugs = true;
      this.ask('/plugs')
        .then(({ status, body }) => status === 200 && isPlugs(body) && this.takes(body))
        .catch(() => {})
        .finally(() => (this.asks.plugs = false));
    }
    if (this.asks.machine) return;
    this.asks.machine = true;
    try {
      const inGame = this.game?.thinks && !this.sent;
      const { name } = this;
      const { status, body } = await this.ask(inGame ? `/game/${name}` : '/machine');
      if (status === 200) {
        const machine = inGame ? (body as Game).machine : (body as Machine);
        if (inGame && name === this.name && this.game?.thinks) this.game = body as Game;
        if (machine?.engines) {
          this.machine = machine;
          this.heardAt = this.clock;
          const nodes = machine.engines.reduce((sum, one) => sum + one.nodes, 0);
          if (this.counts.length && nodes < this.counts.at(-1)!.nodes) this.counts = [];
          this.counts = [...this.counts.slice(-7), { at: this.clock, nodes }];
        }
      } else if (status === 404 && inGame) {
        this.game = null;
        this.no = 'this game is not there any more';
      }
    } catch {
      // Not heard: the time since the last answer says so.
    } finally {
      this.asks.machine = false;
    }
  }

  private look(): Look {
    const { game, machine, plugs } = this;
    const servers = plugs.servers.map((one) => LETTER[one.state]).join('');
    // What its engines look at is drawn on this board only while it is this board that they think about.
    const ours = !!game?.thinks && !game.before;
    return { t: this.clock, moves: game?.moves.length ?? 0, thinks: ours || !!machine?.engines.some((one) => one.thinks), servers, engines: (machine?.engines ?? []).map((one) => [this.runs(one.on), one.nodes, ours ? one.of : null, one.on]) };
  }
  private get unheard() {
    return this.clock - this.heardAt;
  }
  private rate() {
    const [first, last] = [this.counts[0], this.counts.at(-1)];
    return !first || !last || last.at - first.at < 0.3 || this.unheard > SILENT ? 0 : (last.nodes - first.nodes) / (last.at - first.at);
  }
  told(): Told {
    const { game, dark } = this;
    const mate = game?.over?.how === 'checkmate' ? (game.over.won === 'you' ? 'machine' : 'you') : null;
    return {
      there: !!game,
      live: true,
      name: this.name || 'live',
      moves: game?.moves ?? [],
      look: this.look(),
      t: this.clock,
      pulled: dark?.server ?? null,
      since: dark ? this.clock - dark.at : 0,
      silent: this.unheard > SILENT || (!!dark && this.heardAt < dark.at),
      mate,
      over: !!game?.over,
      faster: false,
      seen: this.counts.at(-1)?.nodes ?? 0,
      rate: this.rate(),
      deaths: this.deaths,
    };
  }
  said(): Said {
    const { game, plugs } = this;
    const { out } = plugs;
    return {
      can: game?.can ?? [],
      thinks: !!game?.thinks,
      before: game?.before ?? 0,
      check: !!game?.check,
      over: game?.over ?? null,
      names: plugs.servers.map((one) => one.name),
      out: out && { name: out.name, for: out.for + this.clock - this.plugsAt, mine: this.mine === out.name, late: out.late },
      may: !out && !this.sent && plugs.servers.every((one) => one.home || one.state === 'lends'),
      back: plugs.last.at(-1)?.back ?? null,
      pulled: plugs.pulled,
      longest: plugs.longest,
      stunned: !!this.dark && this.heardAt < this.dark.at && this.clock - this.dark.at < STUNNED,
      running: this.machine?.running ?? 0,
      no: this.no,
      unheard: this.unheard,
      gone: this.unheard > GONE,
      waits: this.sent,
    };
  }
  hears(one: (told: Told) => void) {
    return this.hearers.add(one, this.told());
  }
  private tells() {
    const [now, said] = [this.told(), this.said()];
    this.hearers.tell(now, [now.name, now.look.moves, now.look.thinks, now.look.servers, now.silent, now.seen, now.mate, said.no, said.waits, said.before, said.gone, Math.floor(said.unheard), said.out && Math.floor(said.out.for), said.can.length].join(' '));
  }
}
