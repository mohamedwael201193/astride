import { useState } from 'react';

import { many } from '../lib/build';
import { thousands } from '../lib/use';
import { Flat, rowsOf } from '../machine/Flat';
import { click, ping } from '../sound/pings';
import { Raw } from '../ui/Code';
import { Lit } from '../ui/Lit';
import { type Database as Of, database, row } from './proofs';
import './database.css';

const cap = (words: string) => words[0]!.toUpperCase() + words.slice(1);

/** A database that is told of nothing: what its clients saw confirmed, and what is there. */
export function Database() {
  const [at, setAt] = useState(0);
  const of = database?.[at];
  if (!database || !of) return null;
  return (
    <section className="database" id="database" data-ground="night" aria-labelledby="database-title">
      <div className="wrap">
        <div className="database__head">
          <Lit id="database-title" lines={of.right === of.losses ? ['What was confirmed', 'is there.'] : [`After ${of.right} of ${of.losses} losses`, 'all of it was there.']} />
          <p>
            PostgreSQL {of.version}, as its own project ships it, moves money for {of.clients} clients outside. {cap(many(of.losses))} times a server under it {of.steps.some((step) => step.lost?.how === 'power') ? 'loses its power' : 'is reset'}. The database is not told and not started again.
          </p>
        </div>
        {database.length > 1 && (
          <div className="race__where" role="group" aria-label="On which servers">
            {database.map((one, i) => (
              <button key={one.file} className="btn btn--line btn--sm" aria-pressed={i === at} onClick={() => setAt(i)}>
                {many(one.build.servers)} {one.build.physical ? 'physical' : 'virtual'} servers
              </button>
            ))}
          </div>
        )}
        <Steps key={at} of={of} />
      </div>
    </section>
  );
}

function Steps({ of }: { of: Of }) {
  const { steps, build } = of;
  // The end is what counts, so it begins there; from there one goes through it from the start.
  const [at, setAt] = useState(steps.length - 1);
  const step = steps[at]!;
  const each = build.each ?? 2;
  const lost = step.lost ? row(step.lost.server) : -1;
  const go = (to: number) => {
    setAt(to);
    if (steps[to]!.lost) click(true);
    else ping(4);
  };
  return (
    <>
      <div className="database__two">
        <Flat
          cpus={build.servers * each}
          of={rowsOf((cpu) => (Math.floor(cpu / each) === lost ? 0 : Math.floor(cpu / each)), build.servers, build.servers * each)}
          dark={lost < 0 ? [] : [lost]}
          says={`A drawing: the machine of the database on ${many(build.servers)} servers${step.lost ? `, with ${step.lost.server} dark` : ''}`}
        />
        <div>
          <dl className="database__count num" data-good={step.good || undefined}>
            <div>
              <dd>{thousands(step.of)}</dd>
              <dt>transactions that a client saw confirmed by then</dt>
            </div>
            <div>
              <dd>{thousands(step.rows)}</dd>
              <dt>rows in the database, one for each</dt>
            </div>
          </dl>
          <p className="database__says" role="status">
            {step.lost ? `${step.lost.server} ${step.lost.how === 'power' ? 'lost its power' : 'was reset'} ${step.lost.at} s into these forty. ` : 'Forty seconds without a loss. '}
            {step.good ? 'Every sum is right, and no connection broke.' : 'NOT ALL WAS AS IT SHOULD BE: the raw file says what.'}
          </p>
        </div>
      </div>
      <div className="database__go" role="group" aria-label="Which forty seconds">
        <button className="btn btn--live" onClick={() => go((at + 1) % steps.length)}>
          {at === steps.length - 1 ? 'From the beginning' : 'Lose the next server'}
        </button>
        <div>
          {steps.map((one, i) => (
            <button key={one.name} className="database__step" aria-pressed={i === at} data-past={i <= at || undefined} onClick={() => go(i)} aria-label={one.lost ? `Loss ${one.name}, of ${one.lost.server}` : 'Before any loss'}>
              {one.lost ? one.name : 'before'}
            </button>
          ))}
        </div>
      </div>
      <div className="database__foot">
        <p>
          {of.right} of {of.losses} losses left all of it there, and {of.broken ? thousands(of.broken) : 'no'} connections broke. {of.clean ? 'At the end PostgreSQL’s own pg_amcheck and pg_checksums found nothing wrong.' : 'PostgreSQL’s own pg_amcheck or pg_checksums FOUND SOMETHING WRONG.'}{' '}
          {of.still ? `For ${of.still} s at the longest nothing was confirmed.` : 'No whole second went by without a confirmed transaction.'}
        </p>
        <p>
          Each transaction leaves one row in a table of its own, so there have to be as many rows as clients counted, and the sums of all accounts, tellers and branches have to be one number. With one row taken out by hand the check says so. <Raw file={of.file} />.
        </p>
      </div>
    </>
  );
}
