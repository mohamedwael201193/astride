// Between what a visitor does and what is drawn: one canvas with the hall in it, that is turned by hand, rests when nobody
// looks, and gets coarser where a screen is slow. What happens in it is said by whoever extends this.
import { CPUS, type Pose, ramp, still } from './state';
import { Machine, type Tag } from './scene';

export type Place = { x: number; y: number; zoom: number };
export type Colours = ConstructorParameters<typeof Machine>[1];

export abstract class Show {
  readonly machine: Machine;
  protected pose: Pose = still();
  protected time = 0;
  protected drag: { x: number; y: number; far: number } | null = null;
  protected spin = { x: 0, y: 0 };
  protected row = -1;
  private raf = 0;
  private before = 0;
  private slow = 0;
  private seen = false;
  private tags: Partial<Record<Tag, HTMLElement>> = {};
  /** As it is, or as it is printed. */
  glass = true;

  constructor(
    protected host: HTMLElement,
    canvas: HTMLCanvasElement,
    colours: Colours,
    protected quiet: boolean,
    private pen: CanvasRenderingContext2D | null,
  ) {
    this.machine = new Machine(canvas, colours);
    this.machine.fine = 1;
  }

  /** The machine at this moment. */
  protected abstract poses(dt: number): Pose;
  /** The same for somebody who asked for no motion: at rest. */
  protected abstract rests(): Pose;
  /** Where the middle of the picture is on the canvas, and how large it is drawn. */
  protected abstract places(pose: Pose): Place;
  /** Whether it is the visitor's to touch now. */
  abstract get free(): boolean;
  /** How quickly it turns back by itself once it is let go, in parts of a second. */
  protected back = 0.12;
  protected touches(_valve: number) {}
  protected changed() {}
  /** What is written under a valve, and how bright the writing is. */
  protected under(row: number, cpu: number): { text: string; lit: boolean } | null {
    const lit = this.pose.lit[row]![cpu]! > 0.4 || this.machine.touched === row * CPUS + cpu;
    return { text: String(cpu), lit };
  }
  protected named(row: number, isHome: boolean, narrow: boolean) {
    return isHome ? 'home' : narrow ? `w-${row}` : `worker-${row}`;
  }
  protected shownWords = () => 1;

  tag(name: Tag, element: HTMLElement | null) {
    if (element) this.tags[name] = element;
  }
  resize() {
    const { clientWidth: w, clientHeight: h } = this.host;
    if (!w || !h) return;
    this.machine.resize(w, h);
    if (this.quiet || !this.seen) this.once();
  }
  watch(seen: boolean) {
    if (seen === this.seen && this.raf) return;
    this.seen = seen;
    cancelAnimationFrame(this.raf);
    this.raf = 0;
    if (!seen || this.quiet) return;
    this.before = performance.now();
    this.raf = requestAnimationFrame(this.loop);
  }
  get isSeen() {
    return this.seen;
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
    if (valve === machine.touched && row === this.row) return;
    if (valve !== machine.touched) this.touches(valve);
    machine.touched = valve;
    this.row = machine.hover = row;
    this.changed();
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
    this.changed();
  }

  /** One picture, for a person who wants none that move, or for the first. */
  once() {
    this.pose = this.rests();
    this.stands();
    // Twice: what moves with weight has come to rest.
    this.machine.draw(this.pose, 9);
    this.machine.draw(this.pose, 9);
    this.writes();
  }
  private stands() {
    this.machine.place = this.places(this.pose);
    this.machine.places();
  }

  private loop = (now: number) => {
    this.raf = requestAnimationFrame(this.loop);
    const real = (now - this.before) / 1000;
    this.before = now;
    const dt = Math.min(0.05, real);
    this.time += dt;
    // Many slow pictures in a row, not one: a page that has just been opened is always slow for a moment. What costs the
    // most and is missed the least goes soon; sharpness only after forty.
    this.slow = this.time > 0.8 && real > 0.021 && real < 0.2 ? this.slow + 1 : Math.max(0, this.slow - 2);
    if (this.slow > (this.machine.isLavish ? 12 : 40)) {
      this.slow = 0;
      this.machine.coarser();
    }
    const { machine, spin } = this;
    machine.fine += ((this.glass ? 1 : 0) - machine.fine) * (1 - Math.exp(-dt * 5));
    if (this.glass && machine.fine > 0.97) machine.fine = 1;
    // What was turned by hand goes on for a while, and comes back.
    if (!this.drag) {
      this.turns();
      const slows = Math.exp(-dt * 3.2);
      spin.x *= slows;
      spin.y *= slows;
      const back = Math.exp(-dt * (this.free ? this.back : 6));
      machine.turned.x *= back;
      machine.turned.y *= back;
    }
    this.pose = this.poses(dt);
    this.stands();
    machine.draw(this.pose, dt);
    this.writes();
  };

  /** The names and numbers lie over the picture, sharp. */
  private writes() {
    const { pen, machine, host, tags } = this;
    for (const name of ['page', 'lot', 'point'] as const) {
      const element = tags[name];
      if (!element) continue;
      const { show } = this.pose[name];
      element.style.opacity = show.toFixed(2);
      if (show < 0.01) continue;
      const { x, y } = machine.where(name);
      element.style.transform = `translate(${x.toFixed(1)}px, ${y.toFixed(1)}px) translate(-50%, -100%)`;
    }
    if (!pen) return;
    const ratio = Math.min(2, devicePixelRatio);
    const [w, h] = [host.clientWidth, host.clientHeight];
    if (pen.canvas.width !== Math.round(w * ratio) || pen.canvas.height !== Math.round(h * ratio)) {
      pen.canvas.width = Math.round(w * ratio);
      pen.canvas.height = Math.round(h * ratio);
    }
    pen.setTransform(ratio, 0, 0, ratio, 0, 0);
    pen.clearRect(0, 0, w, h);
    // Seen from the side or from behind there is no front to write on.
    const facing = ramp(Math.cos(this.pose.view.turn + machine.turned.x), 0.25, 0.5);
    const shown = facing * this.shownWords();
    if (shown < 0.01) return;
    const scale = machine.scale(this.pose.view.far);
    const size = Math.max(9, Math.min(36, scale * 0.45));
    const narrow = scale < 26;
    pen.textBaseline = 'middle';
    machine.words((row, cpu, x, y) => {
      if (x < -40 || x > w + 40 || y > h + 20) return;
      const isHome = Math.abs(this.pose.home - row) < 0.5;
      pen.globalAlpha = shown * (this.pose.power[row]! > 0.5 ? 1 : 0.42);
      if (cpu >= 0) {
        const word = this.under(row, cpu);
        if (!word) return;
        // A word is no wider than the place under its valve; one that would be too small to be read is left out.
        const fits = Math.min(size, scale / Math.max(1, word.text.length * 0.47));
        if (fits < 9.5) return;
        pen.font = `${fits}px "Jersey 25"`;
        pen.textAlign = 'center';
        pen.fillStyle = isHome ? '#140d04' : word.lit ? '#ffc477' : '#b9b2a4';
        pen.fillText(word.text, x, y);
        return;
      }
      pen.font = `${size * 0.94}px "Jersey 25"`;
      pen.textAlign = 'center';
      pen.fillStyle = isHome ? '#140d04' : '#f1ece0';
      pen.fillText(this.named(row, isHome, narrow), x, y);
    });
  }

  close() {
    cancelAnimationFrame(this.raf);
    this.machine.close();
  }
}
