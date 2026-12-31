// A recorded run: what was looked at ten times a second, and what the programs did in each tenth. data.py makes it from
// what the servers wrote down.
import type { Build } from '../lib/build';

/** A server of the recording, with the processors that it lends, or that never leave it. */
export type Server = { name: string; runs: number[] };
export type Event = { at: number; took: number; what: string; server?: number };
export type Record = {
  build: Build;
  /** Home first, each with the processors it runs. */
  servers: Server[];
  /** The best one server did alone; null when that was not measured on such servers. */
  alone: number | null;
  seconds: number;
  /** Thousand passes a second. */
  tenths: number[];
  events: Event[];
  /** The same for each program alone, if that was recorded. */
  programs?: number[][];
  /** When, a bit for each processor that is away, pages asked for and given in all, other servers that have a part. */
  looks: number[][];
  after?: { phase: string; why: string | null; at: number };
};
export type Stands = 'on' | 'lost' | 'off';

/** How long what is left of a lost server is shown. */
const LEFT = 1.9;

/** The look that was true at this moment. */
function look(record: Record, t: number) {
  let low = 0;
  let high = record.looks.length - 1;
  while (low < high) {
    const mid = (low + high + 1) >> 1;
    if (record.looks[mid]![0]! <= t) low = mid;
    else high = mid - 1;
  }
  return record.looks[low]!;
}

const loses = (one: Event) => one.what === 'die' || one.what === 'reset';

/** When another server had taken the place of the one that was lost, if ever: fewer had a part of it, and then as many again. */
function again(record: Record, one: Event) {
  const all = record.servers.length - 1;
  const fewer = record.looks.find((row) => row[0]! > one.at && row[3]! < all);
  return (fewer && record.looks.find((row) => row[0]! > fewer[0]! && row[3]! >= all)?.[0]) ?? Infinity;
}

export type Moment = {
  away: number[];
  stands: Stands[];
  /** Thousand passes a second in this tenth. */
  rate: number;
  /** Pages that crossed in the second before. */
  crossed: number;
  ended: boolean;
  /** The server that is lost now, and not replaced. */
  lost: number | null;
};

export function moment(record: Record, t: number): Moment {
  const now = look(record, t);
  const ended = !!record.after && t >= record.after.at;
  const stands = record.servers.map((): Stands => 'on');
  let lost: number | null = null;
  for (const one of record.events) {
    if (!loses(one) || !one.server || t < one.at || t >= again(record, one)) continue;
    // Of a machine that ends with it, all stays as it was.
    stands[one.server] = record.after || t < one.at + LEFT ? 'lost' : 'off';
    lost = one.server;
  }
  const ids = record.servers.flatMap((one) => one.runs);
  return {
    away: ids.filter((id) => Math.floor(now[1]! / 2 ** id) % 2 === 1),
    stands,
    rate: record.tenths[Math.floor(t * 10 + 1e-6)] ?? 0,
    crossed: t < 1 ? 0 : Math.max(0, now[2]! - look(record, t - 1)[2]!),
    ended,
    lost,
  };
}

const list = (names: string[]) => (names.length > 1 ? `${names.slice(0, -1).join(', ')} and ${names.at(-1)}` : (names[0] ?? ''));

/** What the recording shows, in a name and two sentences. */
export function told(record: Record) {
  const processors = record.servers.reduce((sum, one) => sum + one.runs.length, 0);
  const others = list(record.servers.slice(1).map((one) => one.name));
  const work = `${processors} programs compute on ${processors} processors.`;
  const dead = record.events.find(loses);
  if (dead) {
    const name = record.servers[dead.server ?? 1]!.name;
    const there = moment(record, dead.at - 0.05).away.filter((id) => record.servers[dead.server ?? 1]!.runs.includes(id)).length;
    const how = dead.what === 'reset' ? `${name} is reset` : `The vmm on ${name} is killed`;
    return record.after
      ? { name: 'A server is lost, and the machine ends', about: `${how} while ${there} processors are there. ${record.build.earlier ? 'What this page describes came after this build, which could not go on without it' : 'What was lost was not programs’ alone'}: the machine ends and says why.` }
      : { name: 'A server is lost, and the machine goes on', about: `${how} while ${there} processors are there. What ran on them goes on at home, and the machine is lent others.` };
  }
  const moves = record.events.some((one) => one.what === 'fetch');
  return moves
    ? { name: 'Home, and over again', about: `${work} Those that are on ${others} are fetched home and sent over again, by order, and nothing stops for it.` }
    : { name: `On ${record.servers.length} servers`, about: `${work} The machine takes them to ${others} by itself.` };
}

export const said = (one: Event, record: Record) => (loses(one) ? `${record.servers[one.server ?? 1]!.name}${one.what === 'die' ? ': vmm killed' : ' is reset'}` : `halves ${one.what}`);
export const inShort = (one: Event) => (one.what === 'die' ? 'killed' : one.what);
