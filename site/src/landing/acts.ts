// What happens in the hall of the first page: first the recorded game over the chess table, then, as one scrolls, the story.
import type { Source, Told } from '../kill/source';
import { type Colours, type Place, Show } from '../machine/show';
import { type Box, boxOf, SHAPE } from '../machine/size';
import { CPUS, HOME, KEYS, LEANS, lenderOf, type Pose, ramp, SERVERS, still, story, TABLE, type View } from '../machine/state';
import { click, ping, scene } from '../sound/pings';

/** Positions in a second at which the needle stands far to the right. */
const FULL = 19e6;
const mix = (a: number, b: number, t: number) => a + (b - a) * t;

/** The machine as the recorded game has it at this moment: where each of its engines runs. */
export function posed(told: Told): Pose {
  const pose = still();
  const { look, rate, silent, pulled } = told;
  pose.lit.forEach((row) => row.fill(0));
  // Until it is heard again, what was heard last still has the lost server in it.
  pose.power = [...look.servers].map((is, server) => (is === 'o' || (silent && server === pulled) ? 0 : 1));
  for (const [on, , , cpu] of look.engines) if (pose.power[on]) pose.lit[on]![cpu] = look.thinks ? 1 : 0.5;
  pose.world = told.there || told.live ? (look.thinks ? Math.min(1, rate / FULL) : 0.12) : 0.75;
  pose.table = 1;
  pose.buttons = 1;
  pose.view = { ...TABLE };
  return pose;
}

export class Acts extends Show {
  private wants = 0;
  private scrolled = 0;
  private told: Told;
  private deaths = 0;
  private mateAt = 0;
  /** Nobody is answered: the whole hall holds its breath. */
  private hush = 0;
  private hero = { left: 0, top: 0, width: 1 };
  /** How much of the window is above the words of the story on a phone, and how much was a moment ago. */
  words = 0.61;
  private above = 0.61;
  /** Said where each red button is now, in pixels of the canvas, and how much of it is there. */
  button: (row: number, x: number, y: number, there: number) => void = () => {};
  protected override back = 1.6;

  constructor(
    host: HTMLElement,
    canvas: HTMLCanvasElement,
    colours: Colours,
    quiet: boolean,
    pen: CanvasRenderingContext2D | null,
    public source: Source,
  ) {
    super(host, canvas, colours, quiet, pen);
    this.told = source.told();
    this.pose = posed(this.told);
    this.machine.table.lands = () => ping(5, 0.5);
  }

  /** How far one leans over the table to play: 0 while it is a recording that is looked at. */
  private over = 0;
  private table(): View {
    const view = { ...TABLE };
    if (this.over > 0.001) for (const key of KEYS) view[key] = mix(TABLE[key], LEANS[key], this.over * this.over * (3 - 2 * this.over));
    return view;
  }
  /** For somebody who wants no motion: a new picture whenever something has changed. */
  quietly(source: Source) {
    return this.quiet ? source.hears(() => this.once()) : undefined;
  }
  /** What the visitor has taken up, and where it may go. */
  picks(square: string | null, to: string[]) {
    this.machine.table.picks(square, to);
    if (this.quiet) this.once();
  }

  /** The place that the page keeps for the computer, in pixels of the canvas. */
  stand(left: number, top: number, width: number) {
    this.hero = { left, top, width };
  }
  scroll(at: number) {
    this.wants = at;
    if (this.quiet) this.once();
  }
  get free() {
    return this.wants < 0.3;
  }
  /** Which server a press on the canvas means, or -1. */
  pressedAt(x: number, y: number) {
    return this.free ? this.machine.under(x / this.host.clientWidth, y / this.host.clientHeight) : -1;
  }
  protected override touches(valve: number) {
    if (valve >= 0) ping(valve % CPUS, 0.8);
  }
  protected override under(row: number, cpu: number) {
    if (this.scrolled > 0.4) return super.under(row, cpu);
    // Over the table: the move that the engine on this processor looks at.
    const engine = this.told.look.engines.find((one) => one[0] === row && one[3] === cpu);
    if (!engine || this.pose.power[row]! < 0.5) return null;
    return this.told.look.thinks && engine[2] ? { text: engine[2].slice(0, 4), lit: true } : { text: '····', lit: false };
  }

  /** What has just happened in the game is made to be seen. */
  private follows(dt: number) {
    const { source, machine } = this;
    const told = source.told();
    const { look } = told;
    this.told = told;
    machine.table.stands(told.moves, look.moves, told.name);
    const { silent } = told;
    this.hush += ((silent ? 1 : 0) - this.hush) * (1 - Math.exp(-dt * (silent ? 16 : 5)));
    machine.table.thinks(
      look.engines.map(([on, , of]) => (look.thinks && of && !(silent && on === told.pulled) ? of : null)),
      look.engines.map(() => (silent ? 0.3 : 0.8)),
    );
    machine.asks = told.pulled === null && (told.live || !told.mate) ? 1 : 0;
    for (let row = 1; row < SERVERS; row++) machine.pressed[row] = told.pulled === row && !told.over ? 1 : 0;
    if (told.deaths !== this.deaths) {
      this.deaths = told.deaths;
      if (told.pulled !== null) this.dies(told);
    }
    this.mateAt = told.mate ? this.mateAt + dt : 0;
    if (this.mateAt > 0.8) machine.table.mate(told.mate === 'you' ? 0 : 1);
  }
  private dies(told: Told) {
    const { machine, source } = this;
    const row = told.pulled!;
    machine.shakes = this.quiet ? 0 : 1;
    machine.flash(row);
    for (let cpu = 0; cpu < CPUS; cpu++) {
      if (lenderOf(cpu) !== row) continue;
      machine.bursts(row, cpu, 52, 0.5);
      // For as long as nobody was answered, its light is on the way.
      machine.flyTo([row, cpu], [HOME, cpu], Math.max(0.25, source.silence), () => {
        machine.bursts(HOME, cpu, 14, 1.4);
        ping(cpu, 0.9);
      });
    }
    click(true);
  }

  private posesAt(at: number) {
    const pose = story(at);
    const part = 1 - ramp(at, 0.14, 0.5);
    if (at < 1 && this.over > 0) {
      const [from, t] = [this.table(), 1 - ramp(at, 0.12, 0.88)];
      for (const key of KEYS) pose.view[key] += (from[key] - TABLE[key]) * t;
    }
    if (part > 0) {
      const game = posed(this.told);
      game.lit = game.lit.map((row) => row.map((one) => one * (1 - 0.62 * this.hush)));
      game.lit.forEach((row, server) => row.forEach((one, cpu) => (pose.lit[server]![cpu] = mix(pose.lit[server]![cpu]!, one, part))));
      pose.power = pose.power.map((one, server) => mix(one, game.power[server]!, part));
      pose.world = mix(pose.world, game.world, part);
    }
    return pose;
  }
  protected poses(dt: number) {
    this.scrolled += (this.wants - this.scrolled) * (1 - Math.exp(-dt * 9));
    this.above += (this.words - this.above) * (1 - Math.exp(-dt * 5));
    if (this.wants < 0.9) this.follows(dt);
    this.over = Math.min(1, Math.max(0, this.over + (this.told.live ? dt : -dt) * 1.1));
    const pose = this.posesAt(this.scrolled);
    if (this.scrolled < 0.5) {
      // Lamps take a moment, and go out faster than they come.
      const towards = (is: number, to: number) => is + (to - is) * (1 - Math.exp(-dt * (to < is ? 19 : 9)));
      pose.lit = pose.lit.map((row, server) => row.map((to, cpu) => towards(this.pose.lit[server]![cpu]!, to)));
      pose.power = pose.power.map((to, server) => towards(this.pose.power[server]!, to));
      pose.world = towards(this.pose.world, pose.world);
    }
    // It is never quite still.
    const sway = 1 - ramp(this.scrolled, 0, 0.3);
    pose.view.turn += 0.012 * Math.sin(this.time * 0.35) * sway;
    this.machine.leaning = 0.35 + 0.65 * (1 - sway);
    scene({ runs: Array.from({ length: CPUS }, (_, cpu) => [0, 1, 2, 3].find((row) => pose.lit[row]![cpu]! > 0.3) ?? null), world: pose.world > 0.05 });
    return pose;
  }
  protected rests() {
    this.scrolled = Math.round(this.wants);
    this.above = this.words;
    this.over = this.told.live ? 1 : 0;
    if (this.scrolled < 1) this.follows(0);
    return this.posesAt(this.scrolled);
  }

  protected places(pose: Pose): Place {
    const { clientWidth: w, clientHeight: h } = this.host;
    const { machine, hero } = this;
    const box: Box = boxOf(this.table());
    // How many pixels a unit of the hall takes with nothing drawn larger or smaller.
    const unit = machine.scale(pose.view.far) / machine.place.zoom;
    // At the table the page keeps a box for it, and it is put into the middle of that, however one looks at it.
    const high = hero.width / SHAPE;
    const by = Math.min(hero.width / (box.x1 - box.x0), high / (box.y1 - box.y0));
    const spare = { x: (hero.width - by * (box.x1 - box.x0)) / 2, y: (high - by * (box.y1 - box.y0)) / 2 };
    const at = { x: (hero.left + spare.x - box.x0 * by) / w, y: (hero.top + spare.y - box.y0 * by) / h, zoom: by / (h / (2 * TABLE.far * Math.tan(Math.PI / 15))) };
    const t = ramp(this.scrolled, 0.06, 0.9);
    let then: Place;
    if (w < 1000) {
      // On a phone it is above the words, as wide as the window, and no higher than what they leave.
      const near = h / (2 * 27 * Math.tan(Math.PI / 15));
      const head = 62;
      const room = Math.max(120, this.above * h - head);
      const all = Math.min(w / 12.6 / near, room / (10.4 * (h / (2 * pose.view.far * Math.tan(Math.PI / 15)))));
      const whole = ramp(this.scrolled, 1, 1.9);
      then = { x: 0.5 - 0.02 * whole, y: mix(0.325, (head + room / 2) / h, whole), zoom: mix(1.05, all, whole) };
    } else {
      // Beside the words, which end at a third of the window or so.
      const words = Math.max(Math.min(w * 0.044, 64), (w - 1480) / 2) + (w < 1240 ? 350 : 450) + 36;
      const half = 5.75;
      const beside = Math.min(1, (w - words - 24) / (2 * half * (h / (2 * 27 * Math.tan(Math.PI / 15)))));
      then = { x: mix(0.68, (words + half * beside * unit) / w, ramp(this.scrolled, 1, 1.9)), y: 0.5, zoom: beside };
    }
    this.host.style.setProperty('--shade', ramp(this.scrolled, 0.3, 0.9).toFixed(2));
    for (let row = 1; row < SERVERS; row++) {
      const { x, y } = machine.buttonAt(row);
      this.button(row, x, y, pose.buttons);
    }
    return { x: mix(at.x, then.x, t), y: mix(at.y, then.y, t), zoom: at.zoom * (then.zoom / at.zoom) ** t };
  }
}
