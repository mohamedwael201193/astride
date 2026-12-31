import type { Build } from '../lib/build';
import json from './measured.json';

/** `times` is null of one that failed or was not reached; `why` says where and how often it failed, or made something else (`other`). */
export type Row = { name: string; what: string; queue: boolean; rounds: number; alone: number | null; many: number | null; times: number | null; came: string; expected: string | null; why?: { where: string; failed: number; other: number; of: number }[] };
export type Programs = { builds: Build[]; of: string; rows: Row[]; before?: string };
/** The last line of a result: every number by its name. */
export type Numbers = { build: Build } & { [name: string]: number | string | Build };
/** Over the whole run, and once the programs are spread over the servers. `ramp`: seconds until nine tenths of that. */
export type Gain = { times: number; after: number; ramp?: number | string | null; share?: number | null };
export type Loss = {
  build: Build;
  /** The file it is from. What follows `silence` is of all kinds in it. */
  result: string;
  kind: string;
  reset: boolean;
  at_once: number;
  losses: number;
  nothing: number;
  connections: number;
  programs: number;
  machine: number;
  unknown: number;
  silence: number;
  other: number;
  files: number;
  files_lost: number;
  bad: number;
};
export type Speed = {
  build: Build;
  rounds: number;
  seconds: number;
  on: (Gain & { servers: number })[];
  programs: (Gain & { programs: number })[];
  curves: { servers: number; times: number[] }[];
};
export type EarlierSpeed = { build: Build; earlier: { seconds: number; times: number; share: number }[] };

export type Marathon = {
  where: string;
  real: boolean;
  how: 'reset' | 'killed' | 'power';
  day: string;
  tree: string;
  runs: number;
  failed: number;
  losses: number;
  orders: number;
  connections: number;
  broken: number;
  wrong: number;
  hours: number;
  /** For how many seconds nobody at all was answered after a loss, where the runs wrote that down. */
  waited: { middle: number; longest: number } | null;
  /** Five minutes of the longest run: orders confirmed in each second, and when a server was lost. */
  line: number[];
  lost_at: number[];
};

/** One loss as the run wrote it. `cost`: '' if home said nothing would be lost,
 *  why the machine would end if it said that, null if it did not say the same of
 *  every half. `there`: the processors of the lost half, where the file shows them. */
export type Receipt = {
  why: string;
  loss: number;
  ms: number;
  server: string;
  there: number[] | null;
  away: number[];
  cost: string | null;
  after: number;
  confirmed: number;
  line: number;
  raw: string;
};
export type Receipts = { file: string; where: string; real: boolean; how: 'reset' | 'killed'; losses: number; drawn: Receipt[] };

export type HomesOf = { died: Numbers; left: Numbers; steps: { what: string; silence: number }[] };
/** Of these, what physical servers did has the same form. */
export type Told = {
  speed: Speed | EarlierSpeed | null;
  losses: Loss[] | null;
  /** The last lines of `measure home` and `measure replaced`, and the steps of one round of the second. */
  homes: HomesOf | null;
  goes_back: Numbers | null;
  beside: Numbers | null;
  programs: Programs | null;
  memory: Numbers | null;
};

type Measured = Told & {
  metal: Told | null;
  marathons: Marathon[] | null;
  receipts: Receipts | null;
  daily: { build: Build; rounds: number; rows: { what: string; beside: number; one: number; all: number }[] } | null;
} & Record<'secret' | 'order' | 'moves' | 'asked' | 'rules', Numbers | null>;

/** Written by data.py from the results. Null is what has no result, and the page says nothing of it. */
export const measured = json as unknown as Measured;

export const number = (from: Numbers, name: string) => Number(from[name]);
