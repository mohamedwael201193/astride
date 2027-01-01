import { useEffect, useState } from 'react';

import { day, many } from '../lib/build';
import { late } from '../lib/late';
import { Lamps, Rack, title } from '../proof/Race';
import { haste, known, type Known, lanes } from '../proof/proofs';
import { Replay } from '../run/Run';
import type { Record } from '../run/record';
import { click, ping } from '../sound/pings';
import { Raw } from '../ui/Code';
import { Show, Window } from './Window';
import { usePasses, useTape } from './tape';

const LOSES = { power: 'loses its power', reset: 'is reset' } as const;

/** A number that everybody can look up, counted three times beside one another; and the second look at it: what every processor did in each tenth of a second. */
export function Count() {
  const [at, setAt] = useState(0);
  const of = known?.[at] ?? known?.[0];
  if (!known || !of?.with?.lost || !of.without) return null;
  const tabs = (
    <div className="window__tabs" role="group" aria-label="Which recording">
      {known.map((one, i) => (
        <button key={one.file} aria-pressed={at === i} onClick={() => setAt(i)}>
          {many(one.build.servers)} {one.build.physical ? 'physical' : 'virtual'} servers
        </button>
      ))}
      <button aria-pressed={at === known.length} onClick={() => setAt(known!.length)}>
        tenth by tenth
      </button>
    </div>
  );
  const { how } = of.with.lost;
  return (
    <Show
      id="count"
      title={[how === 'power' ? 'A server loses its power.' : 'A server is reset.', of.right === of.losses ? 'The count comes out right.' : `The count is right ${many(of.right)} of ${many(of.losses)} times.`]}
      words={
        <>
          Debian&rsquo;s own primesieve counts the primes below 10<sup>12</sup> in one machine. Anybody can <a href="https://oeis.org/A006880">look the answer up</a>. The program is told of nothing, and is not started again: {many(of.right)} of {many(of.losses)} times the number was right.
        </>
      }
      more={<a className="link" href="/results#speed">Every count, and what gains by it</a>}
    >
      {at === known.length ? (
        <Window name="The flight record" tabs={tabs} foot={<>Recorded ten times a second. <Raw file="worker/try/halves/results/flight.json" /></>}>
          <Flight />
        </Window>
      ) : (
        <Lanes key={at} of={of} tabs={tabs} />
      )}
    </Show>
  );
}

function Flight() {
  const [record, setRecord] = useState<Record>();
  useEffect(() => void late(() => import('../data/runs.json')).then((all) => setRecord((all.default as unknown as Record[])[0]), () => {}), []);
  return record ? <Replay record={record} /> : <div style={{ height: 600 }} />;
}

function Lanes({ of, tabs }: { of: Known; tabs: React.ReactNode }) {
  const all = lanes(of);
  const end = Math.max(...all.map((lane) => lane.count.seconds));
  const by = haste(end);
  const [box, tape] = useTape(end / by);
  const t = tape.t >= end / by - 0.01 ? end : tape.t * by;
  usePasses(
    t / by,
    all.flatMap(({ count }, i) => [...(count.lost ? [[count.lost.at / by, () => click(true)] as [number, () => void]] : []), [count.seconds / by, () => ping(2 + i * 2)] as [number, () => void]]),
  );
  // A lamp for each second, or for each two or three where the counts are long.
  const second = Math.ceil(end / 60);
  return (
    <Window
      name="primesieve 1e12"
      tabs={tabs}
      tape={tape}
      box={box}
      foot={
        <>
          Recorded {day(of.build.day)}, on {many(of.build.servers)} {of.build.physical ? 'physical' : 'virtual'} servers of {many(of.each)} processors. <Raw file={of.file} />
        </>
      }
    >
      <ol className="lanes">
        {all.map((lane) => {
          const now = Math.min(t, lane.count.seconds);
          const done = t >= lane.count.seconds;
          const { lost } = lane.count;
          const dark = !!lost && t >= lost.at;
          return (
            <li key={lane.what} data-what={lane.what} data-done={done || undefined}>
              <h3>{title(lane)}</h3>
              <p className="lanes__time num">
                <b>
                  {now.toFixed(1)}
                  <small> s</small>
                </b>
                <span>{done ? `${of.answer}, ${lane.count.right ? 'right' : 'WRONG'}` : 'it counts'}</span>
              </p>
              <Rack lane={lane} each={of.each} lost={dark} idle={tape.goes && done} />
              <div className="lanes__track">
                <Lamps many={Math.ceil(end / second)} lit={Math.ceil(now / second)} last={Math.ceil(lane.count.seconds / second)} />
                {lost && (
                  <span className="lanes__loss" data-on={dark || undefined} style={{ left: `${(lost.at / (Math.ceil(end / second) * second)) * 100}%` }}>
                    {lost.server} {LOSES[lost.how]}
                  </span>
                )}
              </div>
            </li>
          );
        })}
      </ol>
      <p className="lanes__note">
        {by > 1 && `Played ${by} times as fast. `}A lamp is {second === 1 ? 'a second' : `${many(second)} seconds`}. Of the runs of each kind the middle one is shown.
      </p>
    </Window>
  );
}
