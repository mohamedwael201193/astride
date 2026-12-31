// The machine as the site draws it: eight processors, four servers, and in every server a valve for each processor.
// A valve that glows is a processor that runs there; a cold one is its stand-in. Everything that is drawn, in three
// dimensions or flat, is one Pose; the hero makes it from what the visitor switched off, the story from how far one
// has scrolled, the replay from a recording.

export const SERVERS = 4;
export const CPUS = 8;
export const HOME = 0;
export const name = (server: number) => `worker-${server}`;
/** The server that is lent this processor while all of them are there. */
export const lenderOf = (cpu: number) => cpu >> 1;

export type Carried = { /** 0 at home, 1 at the other server. */ at: number; server: number; show: number };
export type View = { /** Around it, over it, how far, and what is looked at. */ turn: number; rise: number; far: number; x: number; y: number };
export type Pose = {
  /** For each server and each processor how bright its valve is there. */
  lit: number[][];
  power: number[];
  /** What home has been told of a processor that runs elsewhere: a faint ember in its stand-in. */
  ember: number[];
  /** How much is being answered to the world outside. */
  world: number;
  /** The row the home is in. */
  home: number;
  page: Carried;
  lot: Carried;
  /** The column that is pointed at, or -1. */
  column: number;
  view: View;
};

export const HERO: View = { turn: -0.3, rise: 0.075, far: 29.5, x: 0, y: 4.1 };
/** After the story, when it is the visitor's. */
export const PLAY: View = { turn: -0.36, rise: 0.13, far: 26, x: 0, y: 4 };
/** Where the page begins: before one filament. */
export const SPARK: View = { turn: 0.12, rise: 0.02, far: 3.1, x: -0.38, y: 5.32 };

const rows = (of: (server: number, cpu: number) => number) => Array.from({ length: SERVERS }, (_, server) => Array.from({ length: CPUS }, (_, cpu) => of(server, cpu)));

export const still = (): Pose => ({
  lit: rows((server, cpu) => +(lenderOf(cpu) === server)),
  power: [1, 1, 1, 1],
  ember: Array(CPUS).fill(0),
  world: 1,
  home: HOME,
  page: { at: 0, server: 1, show: 0 },
  lot: { at: 1, server: 2, show: 0 },
  column: -1,
  view: { ...HERO },
});

/** What the visitor does to it. */
export class Toy {
  on = [true, true, true, true];
  /** Which servers lend now. One that came back is asked again only after a while. */
  lends = [true, true, true, true];
  gone = false;
  losses = 0;

  /** Where a processor runs, or null when there is no machine any more. */
  runs(cpu: number): number | null {
    if (this.gone) return null;
    const lender = lenderOf(cpu);
    return this.on[lender] && this.lends[lender] ? lender : HOME;
  }
  at(server: number) {
    return Array.from({ length: CPUS }, (_, cpu) => cpu).filter((cpu) => this.runs(cpu) === server);
  }
  /** A server goes dark. True if there was anything to lose. */
  cut(server: number) {
    if (!this.on[server] || this.gone) return false;
    this.on[server] = false;
    this.lends[server] = false;
    this.losses++;
    if (server === HOME) this.gone = true;
    return true;
  }
  /** Power is back, or another server stands in its place. */
  back(server: number) {
    this.on[server] = true;
    this.lends[server] = true;
    if (server === HOME) this.gone = false;
  }
  /** The next one to switch off, for whoever presses the button and points at none. */
  get next() {
    for (const server of [2, 1, 3]) if (this.on[server]) return server;
    return HOME;
  }
  pose(): Pose {
    return {
      ...still(),
      lit: rows((server, cpu) => +(this.runs(cpu) === server)),
      power: this.on.map(Number),
      world: this.gone ? 0 : 1,
    };
  }
}

const clamp = (n: number) => Math.min(1, Math.max(0, n));
/** 0 before `from`, 1 after `to`, soft at both ends. */
export const ramp = (at: number, from: number, to: number) => {
  const t = clamp((at - from) / (to - from));
  return t * t * (3 - 2 * t);
};
const mix = (a: number, b: number, t: number) => a + (b - a) * t;

/** Where the camera is when a chapter is read. The first is the hero's. */
const VIEWS: View[] = [
  HERO,
  { turn: -0.06, rise: 0.12, far: 26, x: 0, y: 3.9 },
  { turn: -0.62, rise: 0.1, far: 17.5, x: -1.2, y: 2.5 },
  { turn: 0.4, rise: 0.2, far: 28, x: 0, y: 3.9 },
  { turn: 0.14, rise: 0.3, far: 26, x: 0, y: 3.7 },
  { turn: -0.42, rise: 0.1, far: 27.5, x: 0, y: 3.9 },
];
export const CHAPTERS = VIEWS.length - 1;

/** The story as a function of how many screens have been scrolled: chapter n is read at n. */
export function story(at: number): Pose {
  const pose = still();
  const from = Math.min(CHAPTERS - 1, Math.max(0, Math.floor(at)));
  const t = ramp(at - from, 0.12, 0.88);
  const [a, b] = [VIEWS[from]!, VIEWS[from + 1]!];
  for (const key of ['turn', 'rise', 'far', 'x', 'y'] as const) pose.view[key] = mix(a[key], b[key], t);

  // 1. Every server has all eight: one column after another is pointed at.
  if (at > 0.72 && at < 1.42) pose.column = Math.min(CPUS - 1, Math.floor(((at - 0.72) / 0.7) * CPUS));

  // 2. One page goes to worker-1 and comes back, twice.
  pose.page.show = ramp(at, 1.58, 1.66) * (1 - ramp(at, 2.42, 2.5));
  const trip = clamp((at - 1.66) / 0.76) * 4;
  const leg = Math.floor(trip);
  pose.page.at = trip >= 4 ? 0 : leg % 2 ? 1 - ramp(trip - leg, 0.12, 0.88) : ramp(trip - leg, 0.12, 0.88);

  // 3. The processors of worker-2 are held, a lot goes home, and only then is the world answered.
  const held = ramp(at, 2.62, 2.7) * (1 - ramp(at, 3.12, 3.2));
  const told = ramp(at, 3.02, 3.1);
  pose.lot.show = ramp(at, 2.7, 2.76) * (1 - ramp(at, 3.06, 3.12));
  pose.lot.at = 1 - ramp(at, 2.76, 3.06);
  pose.world = 1 - ramp(at, 2.6, 2.66) * (1 - ramp(at, 3.14, 3.18));

  // 4. worker-2 goes dark. What ran there goes on at home.
  const dark = ramp(at, 3.66, 3.7) * (1 - ramp(at, 4.42, 4.5));
  const takes = ramp(at, 3.8, 3.98) * (1 - ramp(at, 4.5, 4.58));
  pose.power[2] = 1 - dark;
  pose.world *= 1 - ramp(at, 3.68, 3.7) * (1 - ramp(at, 3.86, 3.92));
  for (const cpu of [4, 5]) {
    pose.lit[2]![cpu] = at < 3.75 ? (1 - 0.72 * held) * (1 - dark) : ramp(at, 4.5, 4.6);
    pose.lit[HOME]![cpu] = takes;
    pose.ember[cpu] = told * (1 - takes) * (1 - ramp(at, 4.5, 4.58));
  }

  // 5. The home is left for another server that has room, and only then switched off.
  pose.home = ramp(at, 4.64, 4.86);
  for (const cpu of [0, 1]) {
    pose.lit[0]![cpu] = 1 - ramp(at, 4.66, 4.76);
    pose.lit[1]![cpu] = ramp(at, 4.74, 4.86);
  }
  pose.power[0] = 1 - ramp(at, 5, 5.04);
  return pose;
}

/** How much of each processor is anywhere: one that is nowhere would be a machine that stands still. */
export const somewhere = (pose: Pose, cpu: number) => Math.max(...pose.lit.map((row) => row[cpu]!));
