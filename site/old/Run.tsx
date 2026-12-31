import { useReducedMotion } from 'framer-motion';
import { useEffect, useMemo, useRef, useState } from 'react';

import runs from '../data/runs.json';
import type { Engine } from '../hero/engine';
import { day, many, on, which } from '../lib/build';
import { token } from '../lib/token';
import { thousands, useFrames, useSeen } from '../lib/use';
import { Rise } from '../ui/Rise';
import { inShort, moment, type Record, said, told } from './record';
import './run.css';

const RUNS = runs as Record[];

/** The engine as it was at a moment: by moving there, or at once after a jump in time. */
function shows(engine: Engine, record: Record, t: number, jumped: boolean) {
  const now = moment(record, t);
  const how = jumped ? 'at once' : 'now';
  now.stands.forEach((wanted, server) => {
    const is = engine.stands(server);
    if (wanted === 'on') {
      if (is === 'lost' || is === 'going') engine.lifts(server, 'at once');
      engine.bolts(server, how);
    } else if (wanted === 'lost') {
      if (is !== 'lost') {
        engine.bolts(server, 'at once');
        engine.loses(server, how);
      }
    } else if (is !== 'off' && is !== 'going') {
      engine.loses(server, 'at once');
      engine.lifts(server, how);
    }
  });
  // Until a new block is on the shaft, nobody goes there.
  engine.away(
    now.away.filter((id) => record.servers.every((one, at) => !one.runs.includes(id) || ['on', 'lost'].includes(engine.stands(at)))),
    jumped ? 'at once' : 'cross',
  );
  engine.ends(now.ended);
  engine.runs(now.rate / (record.alone ?? Math.max(...record.tenths, 1) / record.servers.length));
}

export function Run() {
  const [at, setAt] = useState(0);
  const record = RUNS[at];
  if (!record) return null;
  return (
    <section className="run" id="run" aria-labelledby="run-title">
      <div className="wrap">
        <div className="run__head">
          <div id="run-title">
            <Rise text={'This is a real run.'} />
          </div>
          <div className="run__tabs" role="group" aria-label="Recorded runs">
            {RUNS.map((one, i) => (
              <button key={i} aria-pressed={i === at} onClick={() => setAt(i)}>
                {told(one).name}
                <small>
                  {many(one.servers.length)} servers{one.build.earlier && ', earlier build'}
                </small>
              </button>
            ))}
          </div>
        </div>
      </div>
      <Replay key={at} record={record} />
    </section>
  );
}

function Replay({ record }: { record: Record }) {
  const [t, setT] = useState(0);
  const [plays, setPlays] = useState(true);
  const [box, seen] = useSeen<HTMLDivElement>('-15% 0px');
  const still = useReducedMotion();
  const host = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const engine = useRef<Engine>();
  const [ready, setReady] = useState(false);
  const [failed, setFailed] = useState(false);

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
          still: !!still,
          gone: () => gone,
          home: token('--key-deep'),
          other: token('--other'),
          face: '"Big Shoulders Variable"',
          servers: record.servers,
          on: record.servers.length,
          camera: { from: [0.1, 5.4, 10.7], to: [-0.3, 1, 0], angle: 27, phoneDistance: record.servers.length > 2 ? 19 : 16 },
          turn: 0.36,
        });
        if (!made) return;
        engine.current = made;
        made.stage.play();
        setReady(true);
      } catch {
        // No WebGL: the numbers and the chart still tell it.
        setFailed(true);
      }
    };
    void begin();
    return () => {
      gone = true;
      engine.current?.destroy();
      engine.current = undefined;
    };
  }, [record, still]);

  // Without motion it goes on in steps of a second, for whoever presses Play.
  const [steps, setSteps] = useState(false);
  const runsNow = still ? steps : plays;
  const since = useRef(0);
  useFrames(runsNow && seen, (dt) => {
    since.current += dt;
    if (still && since.current < 1) return;
    const by = still ? 1 : dt;
    since.current = 0;
    setT((now) => (now + by >= record.seconds ? 0 : now + by));
  });

  const now = moment(record, t);
  // A big step in time is a jump of the hand, not a crossing.
  const before = useRef(-9);
  useEffect(() => {
    const jumped = !!still || t < before.current || t - before.current > 0.6;
    if (!engine.current) return;
    before.current = t;
    shows(engine.current, record, t, jumped);
    if (still) engine.current.still();
  }, [t, ready]); // eslint-disable-line

  const { about } = told(record);
  const lost = now.lost === null ? null : record.servers[now.lost]!.name;
  return (
    <>
      <div className="run__stage" ref={host} hidden={failed}>
        <canvas ref={canvas} role="img" aria-label={`${now.away.length} of the machine’s processors are on other servers${lost ? `, and ${lost} is lost` : ''}`} />
      </div>
      <div className="wrap" ref={box}>
        <div className="run__now">
          <p>{now.ended ? `Its record says: “${record.after!.why ?? 'it ended'}”.` : lost ? (record.after ? `${lost} is gone. The machine is ending.` : `${lost} is gone. What ran there goes on at home.`) : about}</p>
          <dl className="num">
            {record.alone ? (
              <div>
                <dt>Work, against one server alone</dt>
                <dd>{(now.rate / record.alone).toFixed(2)}×</dd>
              </div>
            ) : (
              <div>
                <dt>Work, in thousand passes a second</dt>
                <dd>{now.rate.toFixed(0)}</dd>
              </div>
            )}
            <div>
              <dt>Processors on other servers</dt>
              <dd>{now.ended ? '–' : now.away.length}</dd>
            </div>
            <div>
              <dt>Pages crossed in the last second</dt>
              <dd>{now.ended ? '–' : thousands(now.crossed)}</dd>
            </div>
          </dl>
        </div>
        <Chart
          record={record}
          t={t}
          onScrub={(next) => {
            setPlays(false);
            setSteps(false);
            setT(next);
          }}
        />
        <div className="run__foot">
          <button className="btn btn--line" onClick={() => (still ? setSteps(!steps) : setPlays(!plays))}>
            {runsNow ? 'Pause' : 'Play'}
          </button>
          <p>
            Recorded on {day(record.build.day)}, on {on(record.build)}, with {which(record.build)}. They are virtual servers with neighbours: read the shape, not the last percent.
          </p>
        </div>
      </div>
    </>
  );
}

const W = 1240;
const H = 250;
const TOP = 58;

function Chart({ record, t, onScrub }: { record: Record; t: number; onScrub: (t: number) => void }) {
  const most = Math.max(...record.tenths, (record.alone ?? 0) * 1.2) * 1.04;
  const x = (at: number) => (at / record.seconds) * W;
  const y = (rate: number) => TOP + (H - TOP) * (1 - rate / most);
  const bars = useMemo(
    () =>
      record.tenths.map((rate, i) => (
        <rect key={i} x={x(i / 10)} width={W / record.seconds / 10 + 0.6} y={y(rate)} height={H - y(rate)} className={moment(record, i / 10 + 0.05).away.length ? 'is-away' : ''} />
      )),
    [record], // eslint-disable-line
  );
  return (
    <>
      <div className="chart">
        <svg viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" aria-hidden>
          {bars}
          {record.alone && <line x1="0" x2={W} y1={y(record.alone)} y2={y(record.alone)} className="chart__alone" vectorEffect="non-scaling-stroke" />}
          <line x1={x(t)} x2={x(t)} y1={TOP - 14} y2={H} className="chart__now" vectorEffect="non-scaling-stroke" />
        </svg>
        {record.alone && (
          <span className="chart__word" style={{ top: `${(y(record.alone) / H) * 100}%` }}>
            what one server does alone
          </span>
        )}
        {record.events.map((one) => (
          <button key={one.at} className="chart__event" style={{ left: `${(one.at / record.seconds) * 100}%` }} data-on={(t >= one.at && t < one.at + 5) || undefined} onClick={() => onScrub(Math.max(0, one.at - 0.4))}>
            <code>{said(one, record)}</code>
            <i aria-hidden>{inShort(one)}</i>
          </button>
        ))}
        <input type="range" min={0} max={record.seconds} step={0.05} value={t} aria-label="Moment of the run, in seconds" aria-valuetext={`${t.toFixed(1)} seconds`} onChange={(e) => onScrub(+e.target.value)} />
      </div>
      {record.programs && (
        <div className="lanes">
          <p>Each program, tenth by tenth</p>
          <svg viewBox={`0 0 ${W} ${record.programs.length * 22}`} preserveAspectRatio="none" role="img" aria-label={`What each of ${record.programs.length} programs got done, tenth by tenth`}>
            {record.programs.map((one, row) => {
              const top = Math.max(...one, 1e-9);
              const d = one.map((rate, i) => `M${x(i / 10)} ${(row + 1) * 22 - 3}v${(-17 * rate) / top}`).join('');
              return <path key={row} d={d} strokeWidth={W / record.seconds / 10 + 0.4} />;
            })}
            <line x1={x(t)} x2={x(t)} y1="0" y2={record.programs.length * 22} className="chart__now" vectorEffect="non-scaling-stroke" />
          </svg>
        </div>
      )}
      <p className="chart__key">
        <span data-is="home">all processors at home</span>
        <span data-is="away">some on other servers</span>
      </p>
    </>
  );
}
