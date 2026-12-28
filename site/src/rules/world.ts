// One page of a machine's memory, two servers, and the words on their way between them. Every decision is made by the
// vmm's own pages.rs, compiled to WebAssembly (rules/). What is here is what the rules know nothing of: who waits, what
// the network holds, and which writing each copy of the page is of.

type Rules = {
  begin(): void;
  has(side: number): number;
  needs(side: number, what: number): number;
  may_answer(side: number): number;
  answers(side: number): number;
  hears(side: number, word: number): number;
  puts_back(): number;
};

export type Side = 0 | 1;
export const READ = 0;
export const WRITE = 1;
const BROKEN = 255;
const CAME = 256;
const OLD = 12;

export type Word = { id: number; word: number; written: number };
export type Mistake = 'none' | 'deaf' | 'empty' | 'overtakes';

/** What is said, as a person would. */
export const meaning: Record<number, string> = {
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
const carries = (word: number) => word === 5 || word === 6 || word === 9;

export async function openRules(): Promise<Rules> {
  const { instance } = await WebAssembly.instantiate(await (await fetch(`${import.meta.env.BASE_URL}rules.wasm`)).arrayBuffer());
  return instance.exports as unknown as Rules;
}

export class World {
  latest = 0;
  written: [number, number] = [0, 0];
  waits: [number | null, number | null] = [null, null];
  wires: [Word[], Word[]] = [[], []];
  uses = 0;
  heard = 0;
  steps: string[] = [];
  wrong: string | null = null;
  mistake: Mistake = 'none';
  private next = 1;

  constructor(readonly rules: Rules) {
    this.begin();
  }

  begin(mistake: Mistake = this.mistake) {
    this.rules.begin();
    Object.assign(this, { latest: 0, written: [0, 0], waits: [null, null], wires: [[], []], uses: 0, heard: 0, steps: [], wrong: null, mistake });
  }

  has(side: Side) {
    return this.rules.has(side);
  }
  private allows(side: Side, what: number) {
    return this.has(side) >= what + 1;
  }

  /** A copy that is old and that no word on its way says so of: what must never be. */
  private look() {
    for (const side of [0, 1] as const) {
      const told = side === 1 && this.wires[0].some((one) => one.word === OLD);
      if (this.has(side) && this.written[side] !== this.latest && !told) this.wrong ??= `${place[side]} reads writing ${this.written[side]}. The last one is ${this.latest}.`;
    }
    if (this.has(0) === 2 && this.has(1) === 2) this.wrong ??= 'Both servers may write the page.';
  }

  private note(step: string) {
    this.steps.push(step);
    if (this.steps.length > 60) this.steps.splice(0, 30);
  }

  private say(side: Side, word: number) {
    if (word === BROKEN) return void (this.wrong ??= 'The rules themselves refuse what they heard.');
    if (word) this.wires[side].push({ id: this.next++, word, written: this.written[side] });
  }

  private use(side: Side, what: number) {
    this.uses++;
    if (what === WRITE) this.written[side] = ++this.latest;
    this.note(`${place[side]} ${what ? `writes ${this.latest}` : `reads ${this.written[side]}`}`);
  }

  /** The machine's program on this server reads or writes. */
  program(side: Side, what: number) {
    if (this.wrong || this.waits[side] !== null) return;
    if (!this.allows(side, what)) {
      this.waits[side] = what;
      this.say(side, this.rules.needs(side, what));
    }
    this.goesOn(side);
  }

  private goesOn(side: Side) {
    const what = this.waits[side];
    if (what !== null && this.allows(side, what)) {
      this.waits[side] = null;
      this.use(side, what);
    } else if (what === null) return;
    this.look();
  }

  /** The network lets the next word of this side through. */
  through(from: Side, at = 0) {
    if (this.wrong) return;
    const [one] = this.wires[from].splice(this.mistake === 'overtakes' ? at : 0, 1);
    if (!one) return;
    const side = (1 - from) as Side;
    this.heard++;
    this.note(`${place[side]} hears “${meaning[one.word]}”`);
    if (this.mistake === 'deaf' && one.word === OLD) return this.look();
    const does = this.rules.hears(side, one.word);
    if (does === BROKEN) return void (this.wrong ??= `${place[side]} hears what cannot be true: “${meaning[one.word]}”`);
    if (carries(one.word) && this.mistake !== 'empty') this.written[side] = one.written;
    this.say(side, does & 255);
    // It came, but for less than is needed: it asks again.
    const what = this.waits[side];
    if (does & CAME && what !== null && !this.allows(side, what)) this.say(side, this.rules.needs(side, what));
    this.goesOn(side);
    this.answer();
    this.look();
  }

  /** Far has no more use for the page. */
  back() {
    if (this.wrong || this.waits[1] !== null) return;
    this.say(1, this.rules.puts_back());
    this.look();
  }

  answer() {
    for (const side of [0, 1] as const) if (!this.wrong && this.rules.may_answer(side)) this.say(side, this.rules.answers(side));
  }

  /** Many steps by chance. How far it went before something was wrong. */
  storm(steps: number) {
    for (let i = 0; i < steps && !this.wrong; i++) {
      const dice = Math.random();
      const side = (Math.random() < 0.5 ? 0 : 1) as Side;
      if (dice < 0.5) this.program(side, Math.random() < 0.6 ? READ : WRITE);
      else if (dice < 0.96) {
        if (this.wires[side].length) this.through(side, Math.floor(Math.random() * this.wires[side].length));
      } else if (this.wires[1].length < 3) this.back();
    }
  }
}

export const place = ['worker-0', 'worker-1'] as const;
