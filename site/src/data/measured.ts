import type { Build } from '../lib/build';
import json from './measured.json';

export type Row = { name: string; what: string; queue: boolean; alone: number; many: number; times: number; expected: string };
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
  how: 'reset' | 'killed';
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
  /** Five minutes of the longest run: orders confirmed in each second, and when a server was lost. */
  line: number[];
  lost_at: number[];
};

type Measured = {
  marathons: Marathon[] | null;
  speed: Speed | EarlierSpeed | null;
  daily: { build: Build; rounds: number; rows: { what: string; beside: number; one: number; all: number }[] } | null;
  losses: Loss[] | null;
  programs: { build: Build; rounds: number; failed: number; of: string; rows: Row[] } | null;
} & Record<'memory' | 'secret' | 'order' | 'moves' | 'asked' | 'rules', Numbers | null>;

/** Written by data.py from the results. Null is what has no result, and the page says nothing of it. */
export const measured = json as unknown as Measured;

export const number = (from: Numbers, name: string) => Number(from[name]);
