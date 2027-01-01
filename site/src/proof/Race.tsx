import { memo, useEffect, useRef, useState } from 'react';

import { many } from '../lib/build';
import { useFrames, useSeen, useStill } from '../lib/use';
import { click, ping } from '../sound/pings';
import { Code, Raw } from '../ui/Code';
import { Valve } from '../ui/Dots';
import { Lit } from '../ui/Lit';
import { haste, type How, known, type Known, type Lane, lanes, row, runs } from './proofs';
import './race.css';

const LOST: { [how in How]: string } = { power: 'lost its power', reset: 'was reset' };
const LOSES: { [how in How]: string } = { power: 'loses its power', reset: 'is reset' };
export const title = (lane: Lane) => (lane.what === 'alone' ? 'On one server' : lane.what === 'without' ? `On ${many(lane.servers)}` : `On ${many(lane.servers)}, and one ${LOSES[lane.count.lost!.how]}`);

/** A number that everybody can look up, counted three times beside one another, as it was. */
export function Race() {
  const [at, setAt] = useState(0);
  const of = known?.[at];
  if (!known || !of?.with?.lost || !of.without) return null;
  const { how } = of.with.lost;
  return (
    <section className="race" id="count" data-ground="night" aria-labelledby="race-title">
      <div className="wrap">
        <div className="race__head">
          <Lit id="race-title" lines={[`A server ${LOST[how]}.`, of.right === of.losses ? 'The count came out right.' : `${of.right} of ${of.losses} counts came out right.`]} />
          <p>
            Debian&rsquo;s own primesieve counts the primes below 10<sup>12</sup> in one machine. Everybody can look the answer up: <a href="https://oeis.org/A006880">{of.answer}</a>. The program is told of nothing, has no point that it could go back to, and is not started again.
          </p>
        </div>
        {known.length > 1 && (
          <div className="race__where" role="group" aria-label="On which servers">
            {known.map((one, i) => (
              <button key={one.file} className="btn btn--line btn--sm" aria-pressed={i === at} onClick={() => setAt(i)}>
                {many(one.build.servers)} {one.build.physical ? 'physical' : 'virtual'} servers of {many(one.each)} processors
              </button>
            ))}
          </div>
        )}
        <Count key={at} of={of} />
      </div>
    </section>
  );
}

function Count({ of }: { of: Known }) {
  const all = lanes(of);
  const end = Math.max(...all.map((lane) => lane.count.seconds));
  const by = haste(end);
  // What came of it stands there from the beginning; whoever wants to see it happen lets it run.
  const [t, setT] = useState(end);
  const [goes, setGoes] = useState(false);
  const [box, seen] = useSeen<HTMLDivElement>();
  const still = useStill();
  useFrames(goes && seen, (dt) =>
    setT((was) => {
      if (was + dt * by >= end) setGoes(false);
      return Math.min(end, was + dt * by);
    }),
  );
  const before = useRef(end);
  useEffect(() => {
    all.forEach(({ count }, i) => {
      const passed = (moment: number) => before.current < moment && t >= moment;
      if (count.lost && passed(count.lost.at)) click(true);
      if (passed(count.seconds)) ping(2 + i * 2);
    });
    before.current = t;
  }, [t]); // eslint-disable-line
  const { lost } = of.with!;
  // A lamp for each second, or for each two or three where the counts are long.
  const second = Math.ceil(end / 60);
  return (
    <div ref={box}>
      <ol className="race__lanes" data-goes={goes || undefined}>
        {all.map((lane) => {
          const now = Math.min(t, lane.count.seconds);
          const done = t >= lane.count.seconds;
          const dark = lane.count.lost && t >= lane.count.lost.at;
          return (
            <li key={lane.what} data-what={lane.what} data-done={done || undefined}>
              <h3>{title(lane)}</h3>
              <Rack lane={lane} each={of.each} lost={!!dark} idle={goes && done} />
              <div className="race__track">
                <Lamps many={Math.ceil(end / second)} lit={Math.ceil(now / second)} last={Math.ceil(lane.count.seconds / second)} />
                {lane.count.lost && (
                  <span className="race__loss" data-on={dark || undefined} style={{ left: `${(lane.count.lost.at / (Math.ceil(end / second) * second)) * 100}%` }}>
                    {lane.count.lost.server} {LOSES[lane.count.lost.how]} at {lane.count.lost.at} s
                  </span>
                )}
              </div>
              <p className="race__time num">
                <b>
                  {now.toFixed(1)}
                  <small> s</small>
                </b>
                <span>{done ? `${of.answer}, ${lane.count.right ? 'right' : 'WRONG'}` : 'counting'}</span>
              </p>
            </li>
          );
        })}
      </ol>
      <div className="race__foot">
        {!still && (
          <button
            className="btn btn--live"
            onClick={() => {
              before.current = goes ? end : -1;
              setT(goes ? end : 0);
              setGoes(!goes);
            }}
          >
            {goes ? 'Show the end' : 'Let them count'}
          </button>
        )}
        <p>
          Right {of.right} of {of.losses} times with a loss, after {of.worst} s at the most; the middle ones are shown, and one server alone was timed once. {!still && `They are played ${by} times as fast. `}A lamp is {second === 1 ? 'a second' : `${many(second)} seconds`}, not a part of the count: how far each was in between, nobody asked it.
        </p>
        <p>
          {many(of.build.servers)[0]!.toUpperCase() + many(of.build.servers).slice(1)}{' '}
          {of.build.physical ? <Code at="/blob/main/worker/try/halves/results/metal/hardware.md">physical servers</Code> : 'virtual servers'} of {many(of.each)} processors each. <Raw file={of.file} />.
          {lost!.how === 'power' && ' The power was taken by the provider’s own order.'}
        </p>
      </div>
    </div>
  );
}

export const Lamps = memo(function Lamps({ many: all, lit, last }: { many: number; lit: number; last: number }) {
  return (
    <div className="race__lamps" style={{ gridTemplateColumns: `repeat(${all}, minmax(0, 1fr))` }} aria-hidden>
      {Array.from({ length: all }, (_, i) => (
        <i key={i} data-is={i >= last ? 'none' : i < lit ? (i === lit - 1 && lit < last ? 'now' : 'on') : 'off'} />
      ))}
    </div>
  );
});

/** The servers of one count, home below, with all of the machine's processors on each: those glow that run there. */
export const Rack = memo(function Rack({ lane, each, lost, idle }: { lane: Lane; each: number; lost: boolean; idle: boolean }) {
  // Before and after the loss, whatever the second is.
  const t = idle ? Infinity : lost ? (lane.count.lost?.at ?? 0) : 0;
  const gone = lost ? row(lane.count.lost!.server) : -1;
  return (
    <div className="rack" role="img" aria-label={`A drawing: ${many(lane.cpus)} processors on ${many(lane.servers)} ${lane.servers > 1 ? 'servers' : 'server'}${lost ? `, one of them dark, and its processors at home` : ''}`}>
      {Array.from({ length: lane.servers }, (_, i) => lane.servers - 1 - i).map((server) => (
        <div key={server} data-home={!server || undefined} data-off={server === gone || undefined}>
          {Array.from({ length: lane.cpus }, (_, cpu) => (
            <Valve key={cpu} lit={runs(lane, each, cpu, t) === server} />
          ))}
        </div>
      ))}
    </div>
  );
});
