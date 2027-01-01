import json from '../data/measured.json';
import type { Programs, Row } from '../data/measured';
import { day, many, on } from '../lib/build';
import { Valve } from '../ui/Dots';
import { Lit } from '../ui/Lit';
import { Plate } from '../ui/Plate';
import './limits.css';

const { programs } = json as unknown as { programs: Programs | null };
const IS: Record<string, string> = { gains: 'gains', 'the same': 'same', LOSES: 'loses' };
const SAYS: Record<string, string> = { gains: 'gains', same: 'stays the same', loses: 'is slower', failed: 'failed' };

/** What it is not for, before anybody finds out: every program that was tried is a valve, and only those that gained are lit. */
export function Limits() {
  if (!programs) return null;
  const { rows, builds, before } = programs;
  const of = (row: Row) => (row.times === null ? 'failed' : (IS[row.came] ?? 'same'));
  const gain = rows.filter((row) => of(row) === 'gains').length;
  return (
    <section className="limits" id="limits" data-ground="night" aria-labelledby="limits-title">
      <div className="wrap">
        <div className="limits__head">
          <Lit id="limits-title" lines={['Many programs', 'gain nothing.']} />
          <p>
            It is for long computations that share little between their threads, and need more processors than their server has. We named {many(rows.length)} programs before we ran them. {many(gain)[0]!.toUpperCase() + many(gain).slice(1)} were faster on all servers than on the best one.
          </p>
        </div>
        <ol>
          {rows.map((row, i) => (
            <li key={i} data-is={of(row)}>
              <Valve lit={of(row) === 'gains'} />
              <b className="num">{row.times === null ? 'failed' : `${row.times.toFixed(2)}×`}</b>
              <span>
                {row.name}
                {row.queue && ', a queue'}
              </span>
              <span className="sr-only">{SAYS[of(row)]}</span>
            </li>
          ))}
        </ol>
        <div className="limits__foot">
          <Plate>
            {builds[0] && `Recorded ${day(builds[0].day)}, one machine on ${on(builds[0])}`}
            {before && `, with an earlier build: the last that ran them all`}
          </Plate>
          <a className="link" href="/results#programs">
            All of them, with their times
          </a>
        </div>
      </div>
    </section>
  );
}
