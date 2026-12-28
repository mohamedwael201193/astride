import { useReducedMotion } from 'framer-motion';
import { useEffect, useMemo, useRef, useState } from 'react';

import dies from '../data/run-dies.json';
import moves from '../data/run-moves.json';
import type { Engine } from '../hero/engine';
import { token } from '../lib/token';
import { thousands, useFrames, useSeen } from '../lib/use';
import { Rise } from '../ui/Rise';
import './run.css';

/** One recorded run: what was looked at ten times a second, and what the programs did in each tenth. */
type Record = {
  processors: number;
  each: number;
  alone: number;
  seconds: number;
  tenths: number[];
  events: { at: number; took: number; what: string }[];
  looks: number[][];
  after?: { phase: string; why?: string; at: number };
};

const RUNS = [
  { name: 'Home, and over again', record: moves as Record, about: 'Eight programs compute on eight processors. Half of these are fetched home and sent over again, by order, and nothing stops for it.' },
  { name: 'The other server dies', record: dies as Record, about: 'The vmm on worker-1 is killed while four processors are there. Part of the memory went with it, so the machine ends and says why.' },
];

const said = (what: string) => (what === 'die' ? 'the vmm on worker-1 is killed' : `halves ${what} web 4 5 6 7`);

/** The look that was true at this moment. */
function at(record: Record, t: number) {
  let low = 0;
  let high = record.looks.length - 1;
  while (low < high) {
    const mid = (low + high + 1) >> 1;
    if (record.looks[mid]![0]! <= t) low = mid;
    else high = mid - 1;
  }
  return record.looks[low]!;
}

export function Run() {
  const [which, setWhich] = useState(0);
  const { record, about } = RUNS[which]!;
  const [t, setT] = useState(0);
  const [plays, setPlays] = useState(true);
  const [box, seen] = useSeen<HTMLDivElement>('-15% 0px');
  const still = useReducedMotion();
  const host = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const engine = useRef<Engine>();
  const [ready, setReady] = useState(false);

  useEffect(() => {
    if (!host.current || !canvas.current) return;
    let gone = false;
    const begin = async () => {
      try {
        const { openEngine } = await import('../hero/engine');
        const made = await openEngine(host.current!, canvas.current!, {
          ground: token('--mist'),
          glow: '#eef3f6',
          shadow: '#23303d',
          home: token('--key-deep'),
          other: token('--other'),
          face: '"Big Shoulders Variable"',
          camera: { from: [0.1, 5.6, 11.4], to: [-0.4, 0.98, 0], angle: 27, phoneDistance: 18.5 },
          turn: 0.36,
        });
        if (gone) return made.destroy();
        engine.current = made;
        made.stage.play();
        setReady(true);
      } catch {
        // No WebGL: the numbers and the chart still tell it.
      }
    };
    void begin();
    return () => {
      gone = true;
      engine.current?.destroy();
      engine.current = undefined;
    };
  }, []);

  useFrames(plays && seen && !still, (dt) => setT((now) => (now + dt >= record.seconds ? 0 : now + dt)));

  const look = at(record, t);
  const away = Array.from({ length: record.processors }, (_, id) => id).filter((id) => look[1]! & (1 << id));
  const rate = record.tenths[Math.floor(t * 10)] ?? 0;
  const ended = !!record.after && t >= record.after.at;
  const killed = record.events.find((one) => one.what === 'die');
  const lost = !!killed && t >= killed.at;
  const crossed = useMemo(() => (t < 1 ? 0 : look[2]! + look[3]! - at(record, t - 1)[2]! - at(record, t - 1)[3]!), [record, t, look]);

  // A big step in time is a jump of the hand, not a crossing.
  const before = useRef(0);
  useEffect(() => {
    const jumped = Math.abs(t - before.current) > 0.6;
    before.current = t;
    if (!engine.current) return;
    engine.current.away(ended ? [4, 5, 6, 7] : away, jumped || !ready ? 'at once' : 'cross');
    engine.current.breaks(lost);
    engine.current.runs(rate / record.alone);
  }, [t, ready]); // eslint-disable-line

  const choose = (next: number) => {
    setWhich(next);
    setT(0);
    setPlays(true);
  };

  return (
    <section className="run" id="run" aria-labelledby="run-title">
      <div className="wrap">
        <div className="run__head">
          <div id="run-title">
            <Rise text={'This is a real run.'} />
          </div>
          <div className="run__tabs" role="tablist" aria-label="Recorded runs">
            {RUNS.map((one, i) => (
              <button key={one.name} role="tab" aria-selected={i === which} onClick={() => choose(i)}>
                {one.name}
              </button>
            ))}
          </div>
        </div>
      </div>
      <div className="run__stage" ref={host}>
        <canvas ref={canvas} role="img" aria-label={`${away.length} of ${record.processors} processors are on worker-1`} />
      </div>
      <div className="wrap" ref={box}>
        <div className="run__now">
          <p>{ended ? record.after!.why ?? 'The machine ended.' : lost ? 'worker-1 is gone. The machine is ending.' : about}</p>
          <dl className="num">
            <div>
              <dt>Work, against one server alone</dt>
              <dd>{(rate / record.alone).toFixed(2)}×</dd>
            </div>
            <div>
              <dt>Processors on the other server</dt>
              <dd>{lost ? '–' : away.length}</dd>
            </div>
            <div>
              <dt>Pages crossed in the last second</dt>
              <dd>{lost ? '–' : thousands(Math.max(0, crossed))}</dd>
            </div>
          </dl>
        </div>
        <Chart record={record} t={t} onScrub={(next) => { setPlays(false); setT(next); }} />
        <div className="run__foot">
          <button className="btn btn--line" onClick={() => setPlays(!plays)}>
            {plays && !still ? 'Pause' : 'Play'}
          </button>
          <p>
            Recorded on two AMD servers of Google Cloud, four virtual processors each, 28 December 2026. Virtual servers with neighbours: read the shape, not the last percent.
          </p>
        </div>
      </div>
    </section>
  );
}

const W = 1240;
const H = 250;
const TOP = 58;

function Chart({ record, t, onScrub }: { record: Record; t: number; onScrub: (t: number) => void }) {
  const most = Math.max(...record.tenths, record.alone * 2) * 1.04;
  const x = (at: number) => (at / record.seconds) * W;
  const y = (rate: number) => TOP + (H - TOP) * (1 - rate / most);
  const bars = useMemo(
    () =>
      record.tenths.map((rate, i) => {
        const away = at(record, i / 10 + 0.05)[1]! > 0;
        return <rect key={i} x={x(i / 10)} width={W / record.seconds / 10 + 0.6} y={y(rate)} height={H - y(rate)} className={away ? 'is-away' : ''} />;
      }),
    [record], // eslint-disable-line
  );
  return (
    <div className="chart">
      <svg viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" aria-hidden>
        {bars}
        <line x1="0" x2={W} y1={y(record.alone)} y2={y(record.alone)} className="chart__alone" vectorEffect="non-scaling-stroke" />
        <line x1={x(t)} x2={x(t)} y1={TOP - 14} y2={H} className="chart__now" vectorEffect="non-scaling-stroke" />
      </svg>
      <span className="chart__word" style={{ top: `${(y(record.alone) / H) * 100}%` }}>
        what one server does alone
      </span>
      {record.events.map((one) => (
        <button key={one.at} className="chart__event" style={{ left: `${(one.at / record.seconds) * 100}%` }} data-on={(t >= one.at && t < one.at + 5) || undefined} onClick={() => onScrub(Math.max(0, one.at - 0.4))}>
          <code>{said(one.what)}</code>
          <i aria-hidden>{one.what === 'die' ? 'killed' : one.what}</i>
        </button>
      ))}
      <input type="range" min={0} max={record.seconds} step={0.05} value={t} aria-label="Moment of the run, in seconds" aria-valuetext={`${t.toFixed(1)} seconds`} onChange={(e) => onScrub(+e.target.value)} />
    </div>
  );
}
