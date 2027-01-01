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
export type View = { /** Around it, over it, how far, and what is looked at. */ turn: number; rise: number; far: number; x: number; y: number; z: number };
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
  /** All of the machine at one moment: 0 at the home it is of, 1 in the pool, 2 at the server that goes on from it. */
  point: { at: number; from: number; to: number; show: number };
  /** The column that is pointed at, or -1. */
  column: number;
  /** How much of the chess table is there, and of the red buttons. */
  table: number;
  buttons: number;
  view: View;
};

/** Across the table from it: where the page begins. */
export const TABLE: View = { turn: -0.13, rise: 0.43, far: 40, x: 0, y: 2.9, z: 4.6 };
/** A little more from above, for whoever plays: the squares are as large as a finger needs them. */
export const LEANS: View = { turn: -0.04, rise: 0.74, far: 40, x: 0, y: 2.6, z: 5.4 };
/** When it is the visitor's. */
export const PLAY: View = { turn: -0.3, rise: 0.1, far: 28, x: 0, y: 4.7, z: 0 };

const rows = (of: (server: number, cpu: number) => number) => Array.from({ length: SERVERS }, (_, server) => Array.from({ length: CPUS }, (_, cpu) => of(server, cpu)));

export const still = (): Pose => ({
  lit: rows((server, cpu) => +(lenderOf(cpu) === server)),
  power: [1, 1, 1, 1],
  ember: Array(CPUS).fill(0),
  world: 1,
  home: HOME,
  page: { at: 0, server: 1, show: 0 },
  lot: { at: 1, server: 2, show: 0 },
  point: { at: 0, from: HOME, to: 1, show: 0 },
  column: -1,
  table: 0,
  buttons: 0,
  view: { ...PLAY },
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

/** Where the camera is when a chapter is read. The first is the table. */
const VIEWS: View[] = [
  TABLE,
  // Before one filament that is lit, and the cold ones beside it.
  { turn: 0.16, rise: 0.05, far: 7.4, x: -0.38, y: 6.32, z: 0 },
  { turn: -0.08, rise: 0.11, far: 27, x: 0, y: 4.7, z: 0 },
  { turn: -0.62, rise: 0.1, far: 17.5, x: -1.2, y: 3.4, z: 0 },
  { turn: 0.38, rise: 0.19, far: 28, x: 0, y: 4.7, z: 0 },
  { turn: 0.14, rise: 0.28, far: 28, x: 0, y: 4.5, z: 0 },
  { turn: -0.3, rise: 0.21, far: 31, x: 0.2, y: 3.8, z: 1 },
];
export const CHAPTERS = VIEWS.length - 1;
/** How far the last of them goes on after it is read. */
export const ENDS = 0.8;
/** At which chapter each thing of the story is read. */
const [COLUMNS, PAGE, LOT, LOSS, HOMES] = [2, 3, 4, 5, 6];
/** The server that the machine goes on at when its home has died. */
export const NEXT = 1;
export const KEYS = ['turn', 'rise', 'far', 'x', 'y', 'z'] as const;

/** The story as a function of how many screens have been scrolled: chapter n is read at n. */
export function story(at: number): Pose {
  const pose = still();
  const from = Math.min(CHAPTERS - 1, Math.max(0, Math.floor(at)));
  const t = ramp(at - from, 0.12, 0.88);
  const [a, b] = [VIEWS[from]!, VIEWS[from + 1]!];
  for (const key of KEYS) pose.view[key] = key === 'far' ? a.far * (b.far / a.far) ** t : mix(a[key], b[key], t);

  // 0. The table is left behind: its pieces sink, and the red buttons with them.
  pose.table = 1 - ramp(at, 0.08, 0.42);
  pose.buttons = 1 - ramp(at, 0.2, 0.55);

  // 2. Every server has all eight: one column after another is pointed at.
  const column = at - (COLUMNS - 0.28);
  if (column > 0 && column < 0.7) pose.column = Math.min(CPUS - 1, Math.floor((column / 0.7) * CPUS));

  // 3. One page goes to worker-1 and comes back, twice.
  const page = at - PAGE;
  pose.page.show = ramp(page, -0.42, -0.34) * (1 - ramp(page, 0.42, 0.5));
  const trip = clamp((page + 0.34) / 0.76) * 4;
  const leg = Math.floor(trip);
  pose.page.at = trip >= 4 ? 0 : leg % 2 ? 1 - ramp(trip - leg, 0.12, 0.88) : ramp(trip - leg, 0.12, 0.88);

  // 4. The processors of worker-2 are held, a lot goes home, and only then is the world answered.
  const lot = at - LOT;
  const held = ramp(lot, -0.38, -0.3) * (1 - ramp(lot, 0.12, 0.2));
  const told = ramp(lot, 0.02, 0.1);
  pose.lot.show = ramp(lot, -0.3, -0.24) * (1 - ramp(lot, 0.06, 0.12));
  pose.lot.at = 1 - ramp(lot, -0.24, 0.06);
  pose.world = 1 - ramp(lot, -0.4, -0.34) * (1 - ramp(lot, 0.14, 0.18));

  // 5. worker-2 goes dark. What ran there goes on at home.
  const loss = at - LOSS;
  const dark = ramp(loss, -0.34, -0.3) * (1 - ramp(loss, 0.42, 0.5));
  const takes = ramp(loss, -0.2, -0.02) * (1 - ramp(loss, 0.5, 0.58));
  pose.power[2] = 1 - dark;
  pose.world *= 1 - ramp(loss, -0.32, -0.3) * (1 - ramp(loss, -0.14, -0.08));
  for (const cpu of [4, 5]) {
    pose.lit[2]![cpu] = loss < -0.25 ? (1 - 0.72 * held) * (1 - dark) : ramp(loss, 0.5, 0.6);
    pose.lit[HOME]![cpu] = takes;
    pose.ember[cpu] = told * (1 - takes) * (1 - ramp(loss, 0.5, 0.58));
  }

  // 6. A point of the whole machine lies in the pool. Its home dies, and all of it goes dark. From the point it goes on
  // at another server, first all there, and then it is lent processors again.
  const homes = at - HOMES;
  if (homes > -0.4) {
    pose.point.show = ramp(homes, -0.38, -0.33) * (1 - ramp(homes, 0.36, 0.42));
    pose.point.at = ramp(homes, -0.33, -0.16) + ramp(homes, 0.2, 0.38);
    const out = ramp(homes, -0.06, -0.02);
    const again = ramp(homes, 0.38, 0.46);
    const lent = ramp(homes, 0.56, 0.7);
    pose.power[HOME] = 1 - out;
    pose.home = ramp(homes, 0.28, 0.4) * NEXT;
    pose.world = (1 - out) + again;
    for (let cpu = 0; cpu < CPUS; cpu++) {
      const lender = lenderOf(cpu);
      for (let server = 0; server < SERVERS; server++) {
        const before = +(lender === server) * (1 - out);
        // The old home is dark, so what was home's own stays at the new one.
        const there = lender === HOME ? NEXT : lender;
        pose.lit[server]![cpu] = before + again * (server === NEXT ? (there === NEXT ? 1 : 1 - ramp(lent, 0, 0.5)) : +(there === server) * ramp(lent, 0.5, 1));
      }
    }
  }
  return pose;
}

/** How much of each processor is anywhere: one that is nowhere would be a machine that stands still. */
export const somewhere = (pose: Pose, cpu: number) => Math.max(...pose.lit.map((row) => row[cpu]!));

/** Where a point of the hall is in the picture, in units of it at the distance that is looked at, from the middle of the picture, down being more.
 *  The same as the camera of the scene does, so that the page can lay its buttons before there is a scene. */
export function seenAt(view: View, x: number, y: number, z: number): [x: number, y: number] {
  const [sa, ca, sb, cb] = [Math.sin(view.turn), Math.cos(view.turn), Math.sin(view.rise), Math.cos(view.rise)];
  const [dx, dy, dz] = [x - view.x, y - view.y, z - view.z];
  const right = dx * ca - dz * sa;
  const towards = (dx * sa + dz * ca) * cb + dy * sb;
  const up = dy * cb - (dx * sa + dz * ca) * sb;
  const by = view.far / (view.far - towards);
  return [right * by, -up * by];
}
