// One page of a machine's memory, home and several other servers, and the words on their way between them. Every
// decision is made by the vmm's own pages.rs and star.rs, compiled to WebAssembly (rules/). What is here is what the
// rules know nothing of: who waits, what the network holds, and which writing each copy of the page is of.
//
// Any server but home may be lost at any moment. What it had shown nobody is done again at home, from what home was last
// told (kept.rs of the vmm, followed here and not compiled): so whatever a far half shows goes in one message with what
// home needs to go on without it.

type Rules = {
  begin(far: number): void;
  has(side: number): number;
  needs(side: number, what: number): void;
  said(): number;
  answers(far: number): number;
  answers_as_if_alone(far: number): number;
  hears(from: number, to: number, word: number): number;
  puts_back(far: number): void;
  is_lost(far: number): number;
};

export const READ = 0;
export const WRITE = 1;
const BROKEN = 255;
const CAME = 256;
const OLD = 12;
/** Said by a far half beside the rules: print this; what home needs without me; and both, as it is done. */
const PRINT = 20;
const KEPT = 21;
const LOT = 22;

/** `alone`: it was said by one that had the page alone, so home may be told what is in it. */
export type Word = { id: number; word: number; written: number; alone: boolean };
export type Mistake = 'none' | 'deaf' | 'empty' | 'overtakes' | 'forgets' | 'early';
export type Side = { lives: boolean; written: number; waits: number | null; to: Word[]; from: Word[] };

/** What is said, as a person would. */
const meaning: Record<number, string> = {
  1: 'May I read it?',
  2: 'May I write it?',
  3: 'You may read what you have',
  4: 'You may write what you have',
  5: 'Here it is, to read',
  6: 'Here it is, to write',
  7: 'I gave it to you already',
  8: 'I do not need it any more',
  9: 'Have it back',
  12: 'Your copy is old now',
};
export const says = ({ word, written }: Word) =>
  word === LOT ? `Print ${written}, with all you need without me` : word === PRINT ? `Print ${written}` : word === KEPT ? 'All you need without me' : meaning[word];
const carries = (word: number) => word === 5 || word === 6 || word === 9;
export const place = (side: number) => `worker-${side}`;

export async function openRules(): Promise<Rules> {
  const { instance } = await WebAssembly.instantiate(await (await fetch(`${import.meta.env.BASE_URL}rules.wasm`)).arrayBuffer());
  return instance.exports as unknown as Rules;
}

export class World {
  /** Home first. `to` and `from` are what is on its way from home to it, and from it to home. */
  sides: Side[] = [];
  latest = 0;
  uses = 0;
  heard = 0;
  steps: string[] = [];
  /** A rule was broken: what must never be. */
  wrong: string | null = null;
  /** The last thing that was read, if something newer was written elsewhere by then. */
  past: string | null = null;
  /** What came of the last server that was lost. */
  loss: string | null = null;
  losses = 0;
  /** The last writing that was printed: the world outside has seen it. */
  printed: number | null = null;
  mistake: Mistake = 'none';
  private next = 1;

  constructor(readonly rules: Rules, readonly far = 3) {
    this.begin();
  }

  begin(mistake: Mistake = this.mistake) {
    this.rules.begin(this.far);
    const sides = Array.from({ length: this.far + 1 }, (): Side => ({ lives: true, written: 0, waits: null, to: [], from: [] }));
    Object.assign(this, { sides, latest: 0, uses: 0, heard: 0, steps: [], wrong: null, loss: null, past: null, losses: 0, printed: null, mistake });
  }

  get over() {
    return !!this.wrong;
  }
  has(side: number) {
    return this.sides[side]!.lives ? this.rules.has(side) : 0;
  }
  /** Whether a word that says its copy is old is on its way to it. */
  isTold(side: number) {
    return this.sides[side]!.to.some((one) => one.word === OLD);
  }
  get onTheWay() {
    return this.sides.reduce((sum, one) => sum + one.to.length + one.from.length, 0);
  }

  /** A copy that is old and that no word on its way says so of: what must never be. */
  private look() {
    if (this.over) return;
    const writers = this.sides.filter((_, side) => this.has(side) === 2);
    if (writers.length > 1) this.wrong = 'Two servers may write the page at once.';
    this.sides.forEach((one, side) => {
      if (this.has(side) && one.written !== this.latest && !this.isTold(side)) this.wrong ??= `${place(side)} reads writing ${one.written}. The last one is ${this.latest}.`;
    });
    const somewhere = this.sides.some((one, side) => (this.has(side) && one.written === this.latest) || [...one.to, ...one.from].some((word) => carries(word.word) && word.written === this.latest));
    if (!somewhere) this.wrong ??= 'The last writing is nowhere.';
  }

  private note(step: string) {
    this.steps.push(step);
    if (this.steps.length > 60) this.steps.splice(0, 30);
  }

  /** What the rules said goes on its way. */
  private sends() {
    for (let one = this.rules.said(); one; one = this.rules.said()) {
      const [from, to] = [one >> 16, (one >> 8) & 255];
      const word = { id: this.next++, word: one & 255, written: this.sides[from]!.written, alone: false };
      if (from) this.sides[from]!.from.push(word);
      else this.sides[to]!.to.push(word);
    }
  }

  private needs(side: number, what: number) {
    this.rules.needs(side, what);
    this.sends();
  }

  /** The machine's program on this server reads or writes. */
  program(side: number, what: number) {
    const one = this.sides[side]!;
    if (this.over || !one.lives || one.waits !== null) return;
    one.waits = what;
    if (this.has(side) <= what) this.needs(side, what);
    this.goesOn(side);
    this.answer();
    this.look();
  }

  private goesOn(side: number) {
    const one = this.sides[side]!;
    if (one.waits === null || this.has(side) <= one.waits) return;
    this.uses++;
    if (one.waits === WRITE) one.written = ++this.latest;
    // It may: the word that its copy is old is still on its way, and nothing that it heard before is younger than that copy.
    this.past = one.waits === READ && one.written !== this.latest ? `${place(side)} reads ${one.written}, and ${this.latest} is written already. It may: the word that its copy is old is still on its way, and it has heard of nothing newer. So no program can tell.` : null;
    this.note(`${place(side)} ${one.waits ? `writes ${this.latest}` : `reads ${one.written}`}`);
    one.waits = null;
  }

  /** The network lets the next word through: to this far half, or from it. */
  through(far: number, way: 'to' | 'from', at = 0) {
    if (this.over) return;
    const [one] = this.sides[far]![way].splice(this.mistake === 'overtakes' ? at : 0, 1);
    if (!one) return;
    const [from, to] = way === 'to' ? [0, far] : [far, 0];
    this.heard++;
    this.past = null;
    this.note(`${place(to)} hears from ${place(from)}: “${says(one)}”`);
    if (one.word >= PRINT) return this.lot(one);
    if (this.mistake === 'deaf' && one.word === OLD && to === 2) return this.look();
    const does = this.rules.hears(from, to, one.word);
    if (does === BROKEN) return void (this.wrong = `${place(to)} hears what cannot be true: “${says(one)}”`);
    const side = this.sides[to]!;
    if (carries(one.word) && this.mistake !== 'empty') side.written = one.written;
    this.sends();
    // It came, but for less than is needed: it asks again.
    if (does & CAME && side.waits !== null && this.has(to) <= side.waits) this.needs(to, side.waits);
    this.goesOn(to);
    this.answer();
    this.look();
  }

  /** Everybody answers what they may by now. */
  private answer() {
    for (let far = 1; far <= this.far; far++) {
      if (!this.sides[far]!.lives) continue;
      if (this.mistake === 'forgets') this.rules.answers_as_if_alone(far);
      if (this.rules.answers(far) === BROKEN) this.wrong ??= 'The rules themselves refuse what they heard.';
      this.sends();
    }
  }

  /** A far half has no more use for the page. */
  back(far: number) {
    const one = this.sides[far]!;
    if (this.over || !one.lives || one.waits !== null) return;
    this.rules.puts_back(far);
    this.sends();
    this.look();
  }

  /** A program on this server writes what it reads there to the machine's console, which is at home. */
  prints(side: number) {
    const one = this.sides[side]!;
    const has = this.has(side);
    if (this.over || !has || one.waits !== null) return;
    this.note(`${place(side)} prints ${one.written}`);
    if (!side) return this.sees(one.written);
    const word = (word: number) => one.from.push({ id: this.next++, word, written: one.written, alone: has === 2 });
    if (this.mistake !== 'early') return void word(LOT);
    word(PRINT);
    word(KEPT);
  }

  private sees(written: number) {
    this.printed = Math.max(this.printed ?? 0, written);
  }

  /** Home hears what a far half shows, or what home needs to go on without it. The page is not home's to read yet. */
  private lot(one: Word) {
    if (one.word !== PRINT && one.alone) this.sides[0]!.written = one.written;
    if (one.word !== KEPT) this.sees(one.written);
  }

  /** The server is lost, with all that was on its way to it and from it. What ran there goes on at home. */
  loses(far: number) {
    const one = this.sides[far]!;
    if (this.over || !one.lives) return;
    const waited = one.waits;
    const unheard = one.from.filter((word) => word.word === LOT || word.word === PRINT).map((word) => word.written);
    Object.assign(one, { lives: false, waits: null, to: [], from: [] });
    this.losses++;
    this.note(`${place(far)} is lost`);
    const alone = this.rules.is_lost(far) === 1;
    const home = this.sides[0]!;
    this.loss = `${place(far)} is gone, and the machine has all it needs: what ran there goes on at home.`;
    if (alone && home.written < this.latest) {
      const from = home.written;
      if ((this.printed ?? 0) > from) {
        this.wrong = `Writing ${this.printed} was printed, and home knows of none after ${from}. The world has seen what is undone.`;
        return;
      }
      // Its processors go on from what home was told, and nobody can tell.
      home.written = this.latest;
      this.loss = `${place(far)} is gone. Nobody had seen what it did after writing ${from}, so home goes on from there and does it once more.`;
      this.note(`${place(0)} goes on from ${from} and writes ${this.latest}`);
    }
    unheard.forEach((written) => this.sees(written));
    // A program that waited there waits here.
    if (waited !== null) {
      home.waits = Math.max(home.waits ?? READ, waited);
      if (this.has(0) <= home.waits) this.needs(0, home.waits);
    }
    this.goesOn(0);
    this.answer();
    this.look();
  }

  /** Another server takes its place, and has nothing of the page yet. */
  joins(far: number) {
    if (this.over || this.sides[far]!.lives) return;
    Object.assign(this.sides[far]!, { lives: true, written: 0 });
    this.loss = null;
    this.note(`${place(far)} is there again, with nothing`);
  }

  /** Many steps by chance. How far it went before something was wrong. */
  storm(steps: number) {
    const some = (many: number) => Math.floor(Math.random() * many);
    for (let i = 0; i < steps && !this.over; i++) {
      const dice = Math.random();
      const side = some(this.far + 1);
      if (dice < 0.4) this.program(side, Math.random() < 0.6 ? READ : WRITE);
      else if (side) {
        const way = Math.random() < 0.5 ? 'to' : 'from';
        if (!this.sides[side]!.lives) {
          if (dice > 0.9) this.joins(side);
        } else if (dice < 0.93) this.through(side, way, some(this.sides[side]![way].length));
        else if (dice < 0.936) this.loses(side);
        else if (this.sides[side]!.from.length > 2) continue;
        else if (dice < 0.96) this.prints(side);
        else this.back(side);
      } else if (dice > 0.95) this.prints(0);
    }
  }
}
