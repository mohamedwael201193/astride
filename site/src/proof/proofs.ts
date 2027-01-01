import json from '../data/proofs.json';
import type { Build } from '../lib/build';

export type How = 'power' | 'reset';
export type Lost = { server: string; how: How; at: number };
/** One count of the primes. */
export type Count = { n: number; seconds: number; right: boolean; lost?: Lost & { ran: number[] } };
export type Known = {
  build: Build;
  file: string;
  version: string | null;
  answer: string;
  /** Seconds on one server, and how many processors that has. */
  alone: number;
  each: number;
  without: Count | null;
  with: Count | null;
  losses: number;
  right: number;
  worst: number;
};
export type Step = { name: string; confirmed: number; a_second: number; still: number; rows: number; of: number; good: boolean; lost?: Lost };
export type Database = {
  build: Build;
  file: string;
  version: string | null;
  clients: string | null;
  steps: Step[];
  alone: number;
  without: number;
  with: number;
  confirmed: number;
  losses: number;
  right: number;
  broken: number;
  still: number;
  clean: boolean;
};

/** A home that was taken away for good with connections open to the machine. */
export type Round = { n: number; home: string; away: number; of: number; share: number; first: number; runs: number; on: string; same: boolean; went: number; answers: number; wrong: number; longest: number; each: number; missing: number; lines: number; lines_wrong: number };
export type Held = { build: Build; file: string; cut: boolean; rounds: Round[]; open: number; went: number; answers: number; wrong: number; missing: number; every: number; first: number; after: number; waited: number; each: number; alone: number; share: number };
/** Every server lost at the same moment. */
export type Together = { build: Build; file: string; times: number; went: number; answers: number; missing: number; wrong: number; after: number; most: number };
/** The same count as above with its home taken away, and the machine kept by points. */
export type Kept = { build: Build; file: string; homes: number; went: number; right: number; after: number; back: number; every: number };

export const { known, database, held, together = null, known_home: kept } = json as unknown as { known: Known[] | null; database: Database[] | null; held: Held[] | null; together?: Together | null; known_home: Kept | null };

/** A name of a server as the results have it, to its row: worker-0 is home. */
export const row = (server: string) => Number(/\d+$/.exec(server)?.[0] ?? 0);

/** How many times faster than it was the count is played: all of it in ten seconds or so, by a round number. */
export const haste = (seconds: number) => [1, 2, 4, 5, 10, 20, 25, 50].find((by) => seconds / by <= 11) ?? 100;

export type Lane = { what: 'alone' | 'without' | 'with'; servers: number; cpus: number; count: Count };
export const lanes = (of: Known): Lane[] => {
  const all = of.build.servers * of.each;
  return [
    { what: 'alone', servers: 1, cpus: of.each, count: { n: 1, seconds: of.alone, right: true } },
    ...(of.without ? [{ what: 'without' as const, servers: of.build.servers, cpus: all, count: of.without }] : []),
    ...(of.with ? [{ what: 'with' as const, servers: of.build.servers, cpus: all, count: of.with }] : []),
  ];
};
/** On which server a processor runs at a moment of a count, or null once it is done. */
export function runs(lane: Lane, each: number, cpu: number, t: number) {
  if (t >= lane.count.seconds) return null;
  const lender = Math.floor(cpu / each);
  const { lost } = lane.count;
  return lost && t >= lost.at && lender === row(lost.server) ? 0 : lender;
}
