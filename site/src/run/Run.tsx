import { useEffect, useMemo, useState } from 'react';

import { day, many, on, which } from '../lib/build';
import { late } from '../lib/late';
import { useFrames, useNear, useSeen, useStill } from '../lib/use';
import { Lit } from '../ui/Lit';
import { Flat, type State } from '../machine/Flat';
import { inShort, moment, type Record, said, told } from './record';
import './run.css';

/** What was recorded, played again: every valve is lit where that processor was at that moment. */
export function Run() {
  const [near, isNear] = useNear<HTMLElement>();
  const [runs, setRuns] = useState<Record[]>();
  const [at, setAt] = useState(0);
  useEffect(() => {
    if (isNear) void late(() => import('../data/runs.json')).then((all) => setRuns(all.default as unknown as Record[]), () => {});
  }, [isNear]);
  const record = runs?.[at];
  // Nothing recorded for this build yet: then nothing is said.
  if (runs && !record) return null;
  return (
    <section className="run" id="run" data-ground="night" aria-labelledby="run-title" ref={near}>
      <div className="wrap">
        <div className="run__head">
          <Lit id="run-title" lines={['This one happened.']} />
          {runs && runs.length > 1 && (
            <div className="run__tabs" role="group" aria-label="Recorded runs">
              {runs.map((one, i) => (
                <button key={i} aria-pressed={i === at} onClick={() => setAt(i)}>
                  {told(one).name}
                </button>
              ))}
            </div>
          )}
        </div>
        {record ? <Replay key={at} record={record} /> : <div className="run__wait" />}
      </div>
    </section>
  );
}

export function Replay({ record }: { record: Record }) {
  const loss = record.events.find((one) => one.what === 'die' || one.what === 'reset');
  // It begins shortly before what matters, and can be taken back to the start.
  const [t, setT] = useState(loss ? Math.max(0, loss.at - 6) : 0);
  const [plays, setPlays] = useState(true);
  const [box, seen] = useSeen<HTMLDivElement>('-20% 0px');
  const still = useStill();
  const runsNow = plays && !still;
  useFrames(runsNow && seen, (dt) => setT((now) => (now + dt >= record.seconds ? 0 : now + dt)));

  const now = moment(record, t);
  const cpus = record.servers.reduce((sum, one) => sum + one.runs.length, 0);
  const of = record.servers.map((_, i) =>
    Array.from({ length: cpus }, (_, cpu): State => {
      const lends = record.servers.findIndex((one) => one.runs.includes(cpu));
      const where = now.away.includes(cpu) ? lends : 0;
      return !now.ended && where === i ? 'runs' : 'sleeps';
    }),
  );
  const dark = now.stands.flatMap((stands, i) => (stands === 'on' ? [] : [i]));
  const lost = now.lost === null ? null : record.servers[now.lost]!.name;
  const says = now.ended
    ? `The machine ended, and said why: “${record.after!.why ?? 'no reason'}”.`
    : lost
      ? `${lost} is gone. Its processors go on at home until another server lends.`
      : now.away.length
        ? `${many(now.away.length)[0]!.toUpperCase()}${many(now.away.length).slice(1)} of ${many(cpus)} processors are on borrowed servers.`
        : `All ${many(cpus)} processors are at home.`;
  return (
    <div ref={box}>
      <div className="run__two">
        <Flat of={of} dark={dark} cpus={cpus} names={record.servers.map((one) => one.name)} says={says} />
        <div className="run__now">
          {record.alone ? (
            <p className="run__times num">
              <b>{(now.rate / record.alone).toFixed(1)}×</b>
              the work of the best server alone, in this tenth of a second
            </p>
          ) : (
            <p className="run__times num">
              <b>{now.rate.toFixed(0)}</b>
              thousand passes a second
            </p>
          )}
          <p className="run__says">{says}</p>
          <p className="run__about">
            {told(record).about} Recorded on {day(record.build.day)}, on {on(record.build)}, with {which(record.build)}.
          </p>
        </div>
      </div>
      <Chart
        record={record}
        t={t}
        onScrub={(next) => {
          setPlays(false);
          setT(next);
        }}
      >
        <button className="btn btn--sm" onClick={() => setPlays(!plays)} hidden={still}>
          {plays ? 'Pause' : 'Play'}
        </button>
      </Chart>
    </div>
  );
}

const W = 1200;
const H = 220;

function Chart({ record, t, onScrub, children }: { record: Record; t: number; onScrub: (t: number) => void; children: React.ReactNode }) {
  const { tenths, seconds, alone } = record;
  const one = alone ?? Math.max(...tenths, 1);
  const steps = alone ? Math.ceil(Math.max(...tenths) / one) : 1;
  const most = steps * one;
  const [x, y] = [(at: number) => (at / seconds) * W, (rate: number) => H * (1 - rate / most)];
  const line = useMemo(() => tenths.map((rate, i) => `${i ? 'L' : 'M'}${x(i / 10).toFixed(1)} ${y(rate).toFixed(1)}`).join(''), [record]); // eslint-disable-line
  const lanes = useMemo(
    () =>
      record.programs?.map((all) => {
        const top = Math.max(...all, 1e-9);
        // Two tenths together, so that 70 seconds fit a phone.
        return all.flatMap((rate, i) => (i % 2 ? [] : [`M${x(i / 10).toFixed(1)} 20v${((-18 * (rate + (all[i + 1] ?? rate))) / 2 / top).toFixed(1)}`])).join('');
      }),
    [record], // eslint-disable-line
  );
  return (
    <figure className="tape">
      <figcaption>
        <h3>Work done, tenth by tenth</h3>
        {children}
      </figcaption>
      <div className="tape__plot">
        <svg viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" aria-hidden>
          {alone && Array.from({ length: steps }, (_, i) => <line key={i} className={i ? 'tape__grid' : 'tape__one'} x1="0" x2={W} y1={y(one * (i + 1))} y2={y(one * (i + 1))} vectorEffect="non-scaling-stroke" />)}
          <path className="tape__area" d={`${line}L${W} ${H}L0 ${H}Z`} />
          <path className="tape__line" d={line} vectorEffect="non-scaling-stroke" />
          <line className="tape__now" x1={x(t)} x2={x(t)} y1="0" y2={H} vectorEffect="non-scaling-stroke" />
        </svg>
        {alone && (
          <span className="tape__word" style={{ top: `${(y(one) / H) * 100}%` }}>
            one server alone
          </span>
        )}
        {record.events.map((event) => (
          <button key={event.at} className="tape__event" aria-label={said(event, record)} data-edge={event.at / seconds > 0.8 || undefined} style={{ left: `${(event.at / seconds) * 100}%` }} onClick={() => onScrub(Math.max(0, event.at - 0.5))}>
            <span>{said(event, record)}</span>
            <i aria-hidden>{inShort(event)}</i>
          </button>
        ))}
        <input type="range" min={0} max={seconds} step={0.05} value={t} aria-label="Moment of the run, in seconds" aria-valuetext={`${t.toFixed(1)} seconds`} onChange={(event) => onScrub(+event.target.value)} />
      </div>
      {lanes && (
        <div className="tape__lanes">
          <h3>Each program by itself</h3>
          <svg viewBox={`0 0 ${W} ${lanes.length * 22}`} preserveAspectRatio="none" role="img" aria-label={`What each of ${lanes.length} programs got done in each fifth of a second`}>
            {lanes.map((d, i) => (
              <path key={i} d={d} transform={`translate(0 ${i * 22})`} />
            ))}
            <line className="tape__now" x1={x(t)} x2={x(t)} y1="0" y2={lanes.length * 22} vectorEffect="non-scaling-stroke" />
          </svg>
        </div>
      )}
    </figure>
  );
}
