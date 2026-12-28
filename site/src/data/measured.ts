import type { Build } from '../lib/build';
import json from './measured.json';

export type Row = { name: string; what: string; queue: boolean; alone: number; many: number; times: number; expected: string };
/** The last line of a result: every number by its name. */
export type Numbers = { build: Build } & { [name: string]: number | string | Build };

type Measured = {
  speed: { build: Build; rows: { seconds: number; servers: number; times: number; share: number }[]; few: number | null } | null;
  programs: { build: Build; rounds: number; failed: number; of: string; rows: Row[] } | null;
} & Record<'lost' | 'reset' | 'safe' | 'memory' | 'secret' | 'order' | 'moves' | 'rules', Numbers | null>;

/** Written by data.py from the results. Null is what has no result, and the page says nothing of it. */
export const measured = json as unknown as Measured;

export const number = (from: Numbers, name: string) => Number(from[name]);
