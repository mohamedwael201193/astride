// Between what a visitor does and what is drawn: eases one pose into the next, waits as the real one waits, and rests
// when nobody looks.
import { click, ping, scene } from '../sound/pings';
import { Machine, type Tag } from './scene';
import { CHAPTERS, CPUS, HERO, HOME, PLAY, type Pose, ramp, SERVERS, SPARK, still, story, Toy, type View } from './state';

export type Said = { off: number[]; gone: boolean; losses: number; next: number; storm: boolean; /** The valve that is touched, or -1. */ valve: number; /** On which server the processor of that valve runs. */ runs: number | null; row: number };
export const NOTHING: Said = { off: [], gone: false, losses: 0, next: 2, storm: false, valve: -1, runs: null, row: -1 };
/** How long a server may say nothing before it is taken for gone, in seconds: as in the vmm. */
const SILENCE = 0.4;
/** After how long another server lends in this drawing. */
const AGAIN = 6;

export class Show {
  readonly machine: Machine;
  readonly toy = new Toy();
  private pose: Pose = still();
  private scrolled = 0;
  private wants = 0;
  private cuts: { server: number; at: number; told: boolean }[] = [];
  private storm = false;
  private stormAt = 0;
  private time = 0;
  private raf = 0;
  private before = 0;
  private slow = 0;
  private seen = false;
  private tags: Partial<Record<Tag, HTMLElement>> = {};
  private drag: { x: number; y: number; far: number } | null = null;
  private spin = { x: 0, y: 0 };
  private row = -1;
  /** As it is, or as it is printed. */
  glass = false;

  constructor(
    private host: HTMLElement,
    canvas: HTMLCanvasElement,
    colours: ConstructorParameters<typeof Machine>[1],
    private quiet: boolean,
    private says: (said: Said) => void,
    private pen: CanvasRenderingContext2D | null,
  ) {
    this.machine = new Machine(canvas, colours);
    if (!quiet) this.pose.lit.forEach((row) => row.fill(0));
    this.pose.world = 0;
    this.machine.fine = quiet ? 0 : 1;
  }

  tag(name: Tag, element: HTMLElement | null) {
    if (element) this.tags[name] = element;
  }
  resize() {
    const { clientWidth: w, clientHeight: h } = this.host;
    this.machine.resize(w, h);
    if (this.quiet) this.once();
  }
  /** Whether it is the visitor's now: in the hero, and after the story. */
  get free() {
    return this.wants < 0.5 || this.wants > CHAPTERS + 0.6;
  }
  /** How many screens of the story have gone by. */
  scroll(at: number) {
    const was = this.free;
    this.wants = at;
    if (was && !this.free) this.mends();
    if (this.quiet) this.once();
  }
  watch(seen: boolean) {
    this.seen = seen;
    cancelAnimationFrame(this.raf);
    if (!seen || this.quiet) return;
    this.before = performance.now();
    this.raf = requestAnimationFrame(this.loop);
  }

  // What the hand does.
  down(x: number, y: number) {
    this.drag = { x, y, far: 0 };
  }
  move(x: number, y: number, mouse: boolean) {
    const { drag, machine } = this;
    if (drag) {
      const [dx, dy] = [x - drag.x, y - drag.y];
      Object.assign(drag, { x, y, far: drag.far + Math.hypot(dx, dy) });
      if (drag.far > 7) {
        this.spin.x = dx * -0.0034;
        this.spin.y = mouse ? dy * 0.0024 : 0;
        this.turns();
      }
      if (this.quiet) this.once();
      return;
    }
    if (!mouse) return;
    const valve = this.free ? machine.valveAt(x, y) : -1;
    const { clientWidth: w, clientHeight: h } = this.host;
    const row = this.free ? machine.under(x / w, y / h) : -1;
    if (valve !== machine.touched) {
      machine.touched = valve;
      if (valve >= 0) ping(valve % CPUS, 0.8);
    } else if (row === this.row) return;
    this.row = row;
    machine.hover = row;
    this.tell();
  }
  /** It turns heavier the further it is turned: behind it stand the others. */
  private turns() {
    const { turned } = this.machine;
    const most = 0.95;
    turned.x += this.spin.x * Math.max(0, 1 - (turned.x * Math.sign(this.spin.x)) / most);
    turned.y = Math.min(0.5, Math.max(-0.1, turned.y + this.spin.y));
  }
  /** True if that was a press and not a turn. */
  up() {
    const { drag } = this;
    this.drag = null;
    return !!drag && drag.far <= 7;
  }
  leave() {
    this.drag = null;
    this.row = this.machine.hover = this.machine.touched = -1;
    this.tell();
  }

  cut(server: number) {
    if (!this.free || server < 0) return;
    if (!this.toy.on[server]) return this.mends(server);
    const there = this.toy.at(server);
    if (!this.toy.cut(server)) return;
    this.cuts.push({ server, at: this.time, told: false });
    for (const cpu of there) this.machine.bursts(server, cpu, 34, 0.3);
    if (server === HOME) {
      this.storm = false;
      for (let row = 1; row < SERVERS; row++) for (const cpu of [row * 2, row * 2 + 1]) this.machine.bursts(row, cpu, 16, 0.3);
    }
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

  private places() {
    const { machine, scrolled } = this;
    const { clientWidth: w, clientHeight: h } = this.host;
    const tall = w < 1000;
    const inStory = ramp(scrolled, 0.1, 0.8) * (1 - ramp(scrolled, CHAPTERS + 0.15, CHAPTERS + 0.85));
    const after = ramp(scrolled, CHAPTERS + 0.15, CHAPTERS + 0.85);
    const mix = (a: number, b: number) => a + (b - a) * inStory;
    // On a phone all of it is in the picture at every step.
    if (tall) this.pose.view.far = Math.max(this.pose.view.far, 29);
    if (tall) machine.place = { x: 0.5, y: 0.3 + 0.08 * after, zoom: Math.min(1, (h - 360) / w) };
    else {
      // In the hero it stands in the middle, over the words. In the story it stands beside them: they end at a third of
      // the window or so, and the frame begins after them.
      const words = Math.max(0, (w - 1280) / 2 - w * 0.02) + Math.min(w * 0.044, 64) + (w < 1240 ? 350 : 450) + 36;
      const half = 5.75;
      const beside = Math.min(1, (w - words - 24) / (2 * half * machine.scale(HERO.far)));
      const alone = Math.min(0.89 - 0.06 * after, w / h / 1.3);
      machine.place = { x: mix(0.5, (words + half * beside * machine.scale(this.pose.view.far)) / w), y: mix(0.4 + 0.025 * after, 0.5), zoom: mix(alone, beside) };
    }
    machine.places();
    this.host.style.setProperty('--shade', inStory.toFixed(2));
    this.host.style.setProperty('--floor', (1 - ramp(scrolled, 0.1, 0.8)).toFixed(2));
  }

  private once() {
    this.scrolled = Math.round(this.wants);
    this.pose = this.free ? { ...this.toy.pose(), view: { ...(this.scrolled ? PLAY : HERO) } } : story(this.scrolled);
    this.places();
    // Twice: what moves with weight has come to rest.
    this.machine.draw(this.pose, 9);
    this.machine.draw(this.pose, 9);
    this.moves();
  }

  private loop = (now: number) => {
    this.raf = requestAnimationFrame(this.loop);
    const real = (now - this.before) / 1000;
    this.before = now;
    const dt = Math.min(0.05, real);
    this.time += dt;
    // Forty slow pictures in a row, not one: a page that has just been opened is always slow for a moment.
    this.slow = this.time > 2.5 && real > 0.021 && real < 0.2 ? this.slow + 1 : Math.max(0, this.slow - 2);
    if (this.slow > 40) {
      this.slow = 0;
      this.machine.coarser();
    }
    const { machine, spin } = this;
    // It opens as glass, and is printed as the camera draws back.
    const fine = Math.max(1 - ramp(this.time, 1.5, 3.3), this.glass ? 1 : 0);
    machine.fine += (fine - machine.fine) * (this.time < 3.4 ? 1 : 1 - Math.exp(-dt * 5));
    this.scrolled += (this.wants - this.scrolled) * (1 - Math.exp(-dt * 8));
    // What was turned by hand goes on for a while, and comes back once the story goes on.
    if (!this.drag) {
      this.turns();
      const slows = Math.exp(-dt * 3.2);
      spin.x *= slows;
      spin.y *= slows;
      const back = Math.exp(-dt * (this.free ? 0.12 : 6));
      machine.turned.x *= back;
      machine.turned.y *= back;
    }
    const after = this.scrolled > CHAPTERS + 0.12;
    if (this.scrolled < 0.1) this.plays(dt, HERO);
    else if (after) this.plays(dt, PLAY, ramp(this.scrolled, CHAPTERS + 0.1, CHAPTERS + 0.9));
    else this.pose = this.warmed(story(this.scrolled));
    this.places();
    machine.draw(this.pose, dt);
    this.moves();
  };

  /** When the page opens one filament gets hot, and as the camera draws back the others follow, from it outwards. */
  private warmed(pose: Pose) {
    if (this.time > 5) return pose;
    for (const row of pose.lit)
      for (let cpu = 0; cpu < CPUS; cpu++) {
        const late = cpu === 4 ? 0.1 : 1.1 + 0.17 * Math.abs(cpu - 4.2);
        row[cpu]! *= ramp(this.time, late, late + 0.55);
      }
    pose.world *= ramp(this.time, 2.4, 2.8);
    const t = ramp(this.time, 0.7, 3.5);
    // Slow to leave, slow to arrive; the distance by its logarithm, as an eye has it.
    for (const key of ['turn', 'rise', 'x', 'y'] as const) pose.view[key] = SPARK[key] + (pose.view[key] - SPARK[key]) * t;
    pose.view.far = SPARK.far * (pose.view.far / SPARK.far) ** t;
    return pose;
  }

  private plays(dt: number, view: View, arrives = 1) {
    const { toy } = this;
    if (this.storm && this.time > this.stormAt) {
      this.stormAt = this.time + 0.55 + Math.random() * 0.8;
      const some = 1 + Math.floor(Math.random() * 3);
      if (toy.on[some]) this.cut(some);
      else this.mends(some);
    }
    for (const one of this.cuts) {
      // Until the silence is long enough, home does not know, and whoever asks waits.
      if (!one.told && this.time - one.at > SILENCE) {
        one.told = true;
        if (one.server !== HOME) for (const cpu of [one.server * 2, one.server * 2 + 1]) {
          this.machine.bursts(HOME, cpu, 9, 1.4);
          ping(cpu, 0.7);
        }
      }
    }
    const old = this.cuts.find((one) => one.server !== HOME && this.time - one.at > AGAIN);
    if (old && !this.storm) this.mends(old.server);

    const wants = toy.pose();
    if (this.cuts.some((one) => !one.told)) wants.world = 0;
    for (const { server, told } of this.cuts) if (!told && server !== HOME) for (const cpu of [server * 2, server * 2 + 1]) wants.lit[HOME]![cpu] = 0;
    const from = story(CHAPTERS).view;
    wants.view = { ...view, turn: view.turn + 0.06 * Math.sin(this.time * 0.2) };
    if (arrives < 1) for (const key of ['turn', 'rise', 'far', 'x', 'y'] as const) wants.view[key] = from[key] + (wants.view[key] - from[key]) * arrives;
    this.warmed(wants);
    const towards = (is: number, to: number) => is + (to - is) * (1 - Math.exp(-dt * (to < is ? 15 : 5.5)));
    this.pose = {
      ...wants,
      lit: wants.lit.map((row, server) => row.map((to, cpu) => towards(this.pose.lit[server]![cpu]!, to))),
      power: wants.power.map((to, server) => towards(this.pose.power[server]!, to)),
      world: towards(this.pose.world, wants.world),
      home: towards(this.pose.home, 0),
    };
  }

  /** The names and numbers lie over the picture, sharp, as the dots are too coarse for them. */
  private writes() {
    const { pen, machine, host } = this;
    if (!pen) return;
    const ratio = Math.min(2, devicePixelRatio);
    const [w, h] = [host.clientWidth, host.clientHeight];
    if (pen.canvas.width !== Math.round(w * ratio) || pen.canvas.height !== Math.round(h * ratio)) {
      pen.canvas.width = Math.round(w * ratio);
      pen.canvas.height = Math.round(h * ratio);
    }
    pen.setTransform(ratio, 0, 0, ratio, 0, 0);
    pen.clearRect(0, 0, w, h);
    const shown = this.quiet ? 1 : ramp(this.time, 2.6, 3.4);
    // Seen from the side or from behind there is no front to write on.
    const facing = Math.cos(this.pose.view.turn + machine.turned.x);
    if (!shown || facing < 0.25) return;
    const scale = machine.scale(this.pose.view.far) * machine.place.zoom;
    // On a phone all of it is as wide as the window, however far away that is.
    const size = w < 1000 ? Math.min(24, Math.round(w * 0.042)) : Math.max(9, Math.min(30, Math.round(scale * 0.31)));
    const beside = this.scrolled > 0.3 && this.scrolled < CHAPTERS + 0.5 && w >= 1000;
    pen.textBaseline = 'middle';
    pen.font = `${size}px "Jersey 25"`;
    machine.words((row, cpu, x, y) => {
      if (x < (beside ? w * 0.36 : 0) || x > w || y > h * (w < 1000 ? 0.56 : 1)) return;
      if (cpu >= 0 && (scale < 34 || w < 1000)) return;
      const isHome = Math.abs(this.pose.home - row) < 0.5;
      const lit = cpu >= 0 ? this.pose.lit[row]![cpu]! : 0;
      pen.globalAlpha = shown * (this.pose.power[row]! > 0.5 ? 1 : 0.5);
      pen.fillStyle = isHome ? '#140d04' : lit > 0.4 || machine.touched === row * CPUS + cpu ? '#ffc477' : '#f1ece0';
      pen.textAlign = cpu < 0 ? 'left' : 'center';
      if (cpu >= 0) return pen.fillText(String(cpu), x, y);
      // A phone has no room for the whole name, so it has the number, and home its own.
      if (w < 1000) return pen.fillText(isHome ? 'home' : `w-${row}`, x, y);
      const half = isHome ? size * 0.42 : 0;
      pen.fillText(`worker-${row}`, x, y - half);
      if (isHome) pen.fillText('home', x, y + half);
    });
  }

  /** The words that go with what is carried. */
  private moves() {
    this.writes();
    for (const name of ['page', 'lot'] as const) {
      const element = this.tags[name];
      if (!element) continue;
      const { show } = this.pose[name];
      element.style.opacity = String(show);
      if (show < 0.01) continue;
      const { x, y } = this.machine.where(name);
      element.style.transform = `translate(${x}px, ${y}px) translate(-50%, -100%)`;
    }
  }

  close() {
    cancelAnimationFrame(this.raf);
    this.machine.close();
  }
  get isSeen() {
    return this.seen;
  }
}
