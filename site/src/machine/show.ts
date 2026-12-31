// Between what a visitor does and what is drawn: eases one pose into the next, waits as the real one waits, and rests
// when nobody looks.
import { Machine, type Tag } from './scene';
import { CPUS, HERO, HOME, type Pose, ramp, SERVERS, still, story, Toy } from './state';

export type Said = { lost: number | null; gone: boolean; coming: boolean; losses: number; next: number };
/** How long a server may say nothing before it is taken for gone, in seconds: as in the vmm. */
const SILENCE = 0.4;
/** After how long another server lends in this drawing. */
const AGAIN = 5.5;

export class Show {
  readonly machine: Machine;
  readonly toy = new Toy();
  private pose: Pose = still();
  private scrolled = 0;
  private wants = 0;
  private cutAt = -9;
  private lost: number | null = null;
  private time = 0;
  private raf = 0;
  private before = 0;
  private slow = 0;
  private seen = false;
  private tags: Partial<Record<Tag, HTMLElement>> = {};

  constructor(
    private host: HTMLElement,
    canvas: HTMLCanvasElement,
    colours: ConstructorParameters<typeof Machine>[1],
    private quiet: boolean,
    private says: (said: Said) => void,
  ) {
    this.machine = new Machine(canvas, colours);
    if (!quiet) this.pose.lit.forEach((row) => row.fill(0));
    this.pose.world = 0;
  }

  tag(name: Tag, element: HTMLElement | null) {
    if (element) this.tags[name] = element;
  }
  resize() {
    const { clientWidth: w, clientHeight: h } = this.host;
    this.machine.resize(w, h);
    if (this.quiet) this.once();
  }
  /** How many screens of the story have gone by. */
  scroll(at: number) {
    this.wants = at;
    if (at > 0.5 && this.lost !== null) this.mends();
    if (this.quiet) this.once();
  }
  watch(seen: boolean) {
    this.seen = seen;
    cancelAnimationFrame(this.raf);
    if (!seen || this.quiet) return;
    this.before = performance.now();
    this.raf = requestAnimationFrame(this.loop);
  }

  cut(server: number) {
    if (this.wants > 0.5 || server < 0 || !this.toy.cut(server)) return;
    this.cutAt = this.time;
    this.lost = server;
    this.tell();
    if (this.quiet) this.once();
  }
  mends() {
    if (this.lost === null) return;
    for (let server = 0; server < SERVERS; server++) this.toy.back(server);
    this.lost = null;
    this.tell();
    if (this.quiet) this.once();
  }
  tell() {
    this.says({ lost: this.lost, gone: this.toy.gone, coming: false, losses: this.toy.losses, next: this.toy.next });
  }

  private places() {
    const { machine, scrolled } = this;
    const { clientWidth: w, clientHeight: h } = this.host;
    const tall = w < 1000;
    const inStory = ramp(scrolled, 0.1, 0.8);
    const mix = (a: number, b: number) => a + (b - a) * inStory;
    // On a phone all of it is in the picture at every step.
    if (tall) this.pose.view.far = Math.max(this.pose.view.far, 26);
    if (tall) machine.place = { x: 0.5, y: mix(h < 760 ? 0.74 : 0.71, 0.33), zoom: Math.min(1, (h * 0.5) / w) };
    else {
      // Beside the words: they end at a third of the window or so, and the frame begins after them.
      const words = Math.max(0, (w - 1280) / 2 - w * 0.02) + Math.min(w * 0.044, 64) + (w < 1240 ? mix(440, 350) : mix(520, 450)) + 36;
      const half = 5.75;
      const zoom = Math.min(1, (w - words - 24) / (2 * half * machine.scale(HERO.far)));
      machine.place = { x: (words + half * zoom * machine.scale(this.pose.view.far)) / w, y: mix(0.51, 0.5), zoom };
    }
    machine.places();
  }

  private once() {
    this.scrolled = Math.round(this.wants);
    this.pose = this.scrolled ? story(this.scrolled) : this.toy.pose();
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
    this.scrolled += (this.wants - this.scrolled) * (1 - Math.exp(-dt * 8));
    if (this.scrolled > 0.06) this.pose = this.scrolled > 0.12 || this.lost === null ? this.warmed(story(this.scrolled)) : this.pose;
    else this.plays(dt);
    this.places();
    this.machine.draw(this.pose, dt);
    this.moves();
  };

  /** When the page opens, one valve after another gets warm. */
  private warmed(pose: Pose) {
    if (this.time < 3) for (const row of pose.lit) for (let cpu = 0; cpu < CPUS; cpu++) row[cpu]! *= ramp(this.time, 0.15 + cpu * 0.13, 0.8 + cpu * 0.13);
    return pose;
  }

  private plays(dt: number) {
    const since = this.time - this.cutAt;
    const wants = this.warmed(this.toy.pose());
    wants.view = { ...HERO, turn: HERO.turn + 0.035 * Math.sin(this.time * 0.22) };
    if (this.lost !== null && this.lost !== HOME) {
      // Until the silence is long enough, home does not know, and whoever asks waits.
      if (since < SILENCE) {
        wants.world = 0;
        for (let cpu = 0; cpu < CPUS; cpu++) if (this.toy.runs(cpu) === HOME && cpu > 1) wants.lit[HOME]![cpu] = 0;
      }
      if (since > AGAIN) this.mends();
    }
    const towards = (from: number, to: number) => from + (to - from) * (1 - Math.exp(-dt * (to < from ? 15 : 4.2)));
    this.pose = {
      ...wants,
      lit: wants.lit.map((row, server) => row.map((to, cpu) => towards(this.pose.lit[server]![cpu]!, to))),
      power: wants.power.map((to, server) => towards(this.pose.power[server]!, to)),
      world: towards(this.pose.world, wants.world),
    };
  }

  /** The words that go with what is carried. */
  private moves() {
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
