// The hall when it is the visitor's: any server may be switched off, its home too. A drawing, that waits as the real one waits.
import { type Colours, type Place, Show } from '../machine/show';
import { CPUS, HOME, PLAY, type Pose, SERVERS, still, Toy } from '../machine/state';
import { click, ping, scene } from '../sound/pings';

export type Said = { off: number[]; gone: boolean; losses: number; next: number; storm: boolean; /** The valve that is touched, or -1. */ valve: number; /** On which server the processor of that valve runs. */ runs: number | null; row: number };
export const NOTHING: Said = { off: [], gone: false, losses: 0, next: 2, storm: false, valve: -1, runs: null, row: -1 };
/** How long a server may say nothing before it is taken for gone, in seconds: as in the vmm. */
const SILENCE = 0.4;
/** After how long another server lends in this drawing. */
const AGAIN = 6;
/** How high the frame is from its lowest server to its top, as it is seen, in units of the hall. */
const TALL = 10;

export class Hall extends Show {
  readonly toy = new Toy();
  /** How much of the canvas is written on from below, in pixels. */
  written = 200;
  private cuts: { server: number; at: number; told: boolean }[] = [];
  private storm = false;
  private stormAt = 0;

  constructor(host: HTMLElement, canvas: HTMLCanvasElement, colours: Colours, quiet: boolean, pen: CanvasRenderingContext2D | null, private says: (said: Said) => void) {
    super(host, canvas, colours, quiet, pen);
    this.pose = this.rests();
  }
  get free() {
    return true;
  }
  protected override touches(valve: number) {
    if (valve >= 0) ping(valve % CPUS, 0.8);
  }
  protected override changed() {
    this.tell();
  }

  cut(server: number) {
    if (server < 0) return;
    if (!this.toy.on[server]) return this.mends(server);
    const there = this.toy.at(server);
    if (!this.toy.cut(server)) return;
    this.cuts.push({ server, at: this.time, told: false });
    this.machine.shakes = this.quiet ? 0 : 0.8;
    for (const cpu of there) this.machine.bursts(server, cpu, 40, 0.4);
    if (server === HOME) {
      this.storm = false;
      for (let row = 1; row < SERVERS; row++) for (const cpu of [row * 2, row * 2 + 1]) this.machine.bursts(row, cpu, 16, 0.3);
    } else for (const cpu of there) this.machine.flyTo([server, cpu], [HOME, cpu], SILENCE + 0.06, () => this.machine.bursts(HOME, cpu, 9, 1.4));
    click(true);
    this.tell();
    if (this.quiet) this.once();
  }
  /** Power again, for one of them or for all. */
  mends(server?: number) {
    const gone = this.toy.gone;
    for (let one = 0; one < SERVERS; one++) if (gone || server === undefined || one === server) this.toy.back(one);
    this.cuts = gone || server === undefined ? [] : this.cuts.filter((one) => one.server !== server);
    if (server !== undefined) click(false);
    this.tell();
    if (this.quiet) this.once();
  }
  storms(on: boolean) {
    if (on && this.toy.gone) this.mends();
    this.storm = on;
    this.stormAt = this.time;
    this.tell();
  }
  tell() {
    const { toy, machine } = this;
    scene({ runs: Array.from({ length: CPUS }, (_, cpu) => toy.runs(cpu)), world: !toy.gone });
    const valve = machine.touched;
    this.says({ off: toy.on.flatMap((on, server) => (on ? [] : [server])), gone: toy.gone, losses: toy.losses, next: toy.next, storm: this.storm, valve, runs: valve < 0 ? null : toy.runs(valve % CPUS), row: this.row });
  }

  protected places(): Place {
    const { clientWidth: w, clientHeight: h } = this.host;
    const unit = h / (2 * PLAY.far * Math.tan(Math.PI / 15));
    // All of it is in the picture, between the head of the page and what is written under it.
    const [head, foot] = [74, this.written];
    const room = Math.max(160, h - head - foot);
    return { x: 0.5, y: (head + room / 2) / h, zoom: Math.min(0.96, w / (12.9 * unit), room / (TALL * unit)) };
  }
  protected rests(): Pose {
    return { ...this.toy.pose(), buttons: 1, view: { ...PLAY } };
  }
  protected poses(dt: number): Pose {
    const { toy } = this;
    if (this.storm && this.time > this.stormAt) {
      this.stormAt = this.time + 0.55 + Math.random() * 0.8;
      const some = 1 + Math.floor(Math.random() * 3);
      if (toy.on[some]) this.cut(some);
      else this.mends(some);
    }
    for (const one of this.cuts) {
      // Until the silence is long enough, home does not know, and whoever asks waits.
      if (one.told || this.time - one.at <= SILENCE) continue;
      one.told = true;
      if (one.server !== HOME) for (const cpu of [one.server * 2, one.server * 2 + 1]) ping(cpu, 0.7);
    }
    const old = this.cuts.find((one) => one.server !== HOME && this.time - one.at > AGAIN);
    if (old && !this.storm) this.mends(old.server);

    this.machine.asks = toy.gone ? 0 : 0.7;
    for (let row = 1; row < SERVERS; row++) this.machine.pressed[row] = toy.on[row] ? 0 : 1;
    const wants = { ...still(), ...toy.pose(), buttons: 1 };
    if (this.cuts.some((one) => !one.told)) wants.world = 0;
    for (const { server, told } of this.cuts) if (!told && server !== HOME) for (const cpu of [server * 2, server * 2 + 1]) wants.lit[HOME]![cpu] = 0;
    wants.view = { ...PLAY, turn: PLAY.turn + 0.06 * Math.sin(this.time * 0.2) };
    const towards = (is: number, to: number) => is + (to - is) * (1 - Math.exp(-dt * (to < is ? 15 : 5.5)));
    return {
      ...wants,
      lit: wants.lit.map((row, server) => row.map((to, cpu) => towards(this.pose.lit[server]![cpu]!, to))),
      power: wants.power.map((to, server) => towards(this.pose.power[server]!, to)),
      world: towards(this.pose.world, wants.world),
    };
  }
}
