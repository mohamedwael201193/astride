import { useState } from 'react';

import json from '../data/measured.json';
import type { Programs, Row, Speed } from '../data/measured';
import said from '../data/said.json';
import { day, many, on } from '../lib/build';
import { Lit } from '../ui/Lit';
import { Flat, rowsOf } from '../machine/Flat';
import { ping } from '../sound/pings';
import './gains.css';

const { speed, programs, metal } = json as unknown as { speed: (Speed & { on?: unknown }) | null; programs: Programs | null; metal: { programs: Programs | null; speed: Speed | null } | null };

/** How much more several servers get done than the best one of them. */
export function Speedup() {
  const curves = speed && 'curves' in speed ? speed : null;
  if (!curves) return null;
  const best = curves.on.at(-1)!;
  return (
    <section className="gains" id="speed" data-ground="night" aria-labelledby="speed-title">
      <div className="wrap">
        <div className="gains__head">
          <Lit id="speed-title" lines={[`${best.after.toFixed(2)} times the work`, `on ${many(best.servers)} servers.`]} />
          <p>That is the most there is to gain: our own test program, whose threads share nothing. It is held against the best of the same servers alone.</p>
        </div>
        <Curves of={curves} />
        {metal?.speed && 'curves' in metal.speed && <Curves of={metal.speed} />}
      </div>
    </section>
  );
}

/** What gains on several servers, and what loses. */
export function Tried() {
  if (!programs) return null;
  return (
    <section className="gains" id="programs" data-ground="night" aria-labelledby="gains-title">
      <div className="wrap">
        <div className="gains__head">
          <Lit id="gains-title" lines={['What gains,', 'what loses.']} />
          <p>It is for long computations that are in one machine already, share little between their threads, and need more processors than its server has. Work that splits into separate machines is simpler that way.</p>
        </div>
        <Table of={programs} />
        {metal?.programs && <Table of={metal.programs} picked />}
      </div>
    </section>
  );
}

const [W, H] = [1000, 380];

/** As in the data sheet of a valve: a family of curves, one for each number of servers. */
function Curves({ of }: { of: Speed }) {
  const [at, setAt] = useState<number>();
  const [servers, setServers] = useState(of.curves.length);
  const picked = of.on.find((one) => one.servers === servers);
  const most = of.curves.length;
  const x = (second: number) => (second / (of.seconds - 1)) * W;
  const y = (times: number) => H - (times / most) * H;
  const read = at ?? of.seconds - 1;
  return (
    <>
    <div className="spread">
      <Flat of={rowsOf((cpu) => (cpu >> 1 < servers ? cpu >> 1 : null), most)} dark={Array.from({ length: most }, (_, i) => i).filter((i) => i >= servers)} says={`A drawing: a machine on ${many(servers)} of ${many(most)} servers`} />
      <div className="spread__now">
        <div className="spread__pick" role="group" aria-label="How many servers">
          {of.curves.map((one) => (
            <button key={one.servers} aria-pressed={one.servers === servers} onClick={() => {
              setServers(one.servers);
              for (let i = 0; i < one.servers; i++) setTimeout(() => ping(i * 2, 0.8), i * 90);
            }}>
              {one.servers}
            </button>
          ))}
          <span>{servers > 1 ? 'servers' : 'server'}</span>
        </div>
        <p className="spread__times num">
          <b>{(picked?.after ?? 1).toFixed(2)}×</b>
          {picked ? `the work of the best one alone, once it is spread. With the ${picked.ramp ?? 'first'} seconds that this takes, ${picked.times.toFixed(2)} times in ${of.seconds} seconds.` : 'the work of the best one alone: this is that one.'}
        </p>
      </div>
    </div>
    <figure className="curves">
      <div className="curves__plot">
        <svg viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" role="img" aria-label={`Work done in each second against one server: ${of.on.map((one) => `on ${many(one.servers)} servers ${one.after} times once it is spread`).join(', ')}.`}>
          {of.curves.map((one) => (
            <line key={one.servers} className="curves__grid" x1="0" x2={W} y1={y(one.servers)} y2={y(one.servers)} vectorEffect="non-scaling-stroke" />
          ))}
          {of.curves.map((one) => (
            <path key={one.servers} data-on={one.servers === servers || undefined} className="curves__line" d={one.times.map((times, i) => `${i ? 'L' : 'M'}${x(i).toFixed(1)} ${y(times).toFixed(1)}`).join('')} vectorEffect="non-scaling-stroke" />
          ))}
          {at !== undefined && <line className="curves__now" x1={x(at)} x2={x(at)} y1="0" y2={H} vectorEffect="non-scaling-stroke" />}
        </svg>
        {of.curves.map((one) => (
          <span key={one.servers} className="curves__name num" style={{ top: `${(y(one.times.at(-1)!) / H) * 100}%` }}>
            <b>{(at === undefined ? (of.on.find((all) => all.servers === one.servers)?.after ?? 1) : one.times[read]!).toFixed(2)}×</b> {many(one.servers)} {one.servers > 1 ? 'servers' : 'server'}
          </span>
        ))}
        <input type="range" min={0} max={of.seconds - 1} value={read} aria-label="Second of the run" aria-valuetext={`Second ${read + 1}`} onChange={(event) => setAt(+event.target.value)} onPointerMove={(event) => {
            const box = event.currentTarget.getBoundingClientRect();
            setAt(Math.round(Math.min(1, Math.max(0, (event.clientX - box.left) / box.width)) * (of.seconds - 1)));
          }} onPointerLeave={() => setAt(undefined)} />
      </div>
      <figcaption>
        <h3>
          {at === undefined ? 'The same, second by second' : `In second ${at + 1}`}
        </h3>
        <p>
          Our own test program, a loop on 16 KiB, with a program for each processor. {many(of.rounds)[0]!.toUpperCase() + many(of.rounds).slice(1)} {of.rounds === 1 ? 'round' : 'rounds, and the middle one of each second'}. {day(of.build.day)}, on {on(of.build)}.
        </p>
      </figcaption>
    </figure>
    </>
  );
}

/** `picked`: not all that were named, but some of those that gain. It has to say so. */
function Table({ of, picked = false }: { of: Programs; picked?: boolean }) {
  const rows = of.rows.filter((row) => row.times !== null) as (Row & { times: number })[];
  const others = of.rows.filter((row) => row.times === null);
  const far = Math.max(1, ...rows.map((row) => Math.abs(Math.log2(row.times))));
  // As the result itself has it, from the seconds and not from the two digits that are shown.
  const sum = (came: string) => rows.filter((row) => row.came === came).length;
  const { build } = { build: of.builds[0] };
  return (
    <div className="programs">
      <h3>
        {picked ? <>{many(of.rows.length)[0]!.toUpperCase() + many(of.rows.length).slice(1)} that gain, on physical servers</> : <>Of {of.rows.length} real programs, {sum('gains')} gain, {sum('the same')} stay the same and {sum('LOSES')} lose{others.length ? `. ${others.length} failed or were not reached` : ''}</>}
      </h3>
      <p className="programs__about">
        {picked ? 'Only programs that gain in the table above were asked of these servers.' : `Each was named before it was run, and none was left out after.${of.before ? ` This is of an earlier build, ${of.before}: the last that ran them all.` : ''}`} One machine {build ? `on ${on(build)}` : 'on all servers'}, against the best of them alone{said.rounds ? `, run ${said.rounds}` : ''}.
      </p>
      <ol>
        {rows.map((row, i) => {
          const by = Math.log2(row.times) / far;
          return (
            <li key={i} data-is={row.came === 'gains' ? 'gains' : row.came === 'LOSES' ? 'loses' : 'same'}>
              <span className="programs__name">
                <b>{row.name}</b> {row.what}
              </span>
              <span className="programs__bar" aria-hidden>
                <i style={{ [by < 0 ? 'right' : 'left']: '50%', width: `${Math.max(0.6, Math.abs(by) * 50)}%` }} />
              </span>
              <span className="programs__time num">
                {row.alone?.toFixed(0)} s to {row.many?.toFixed(0)} s
              </span>
              <b className="programs__times num">{row.times.toFixed(2)}×</b>
            </li>
          );
        })}
        {others.map((row, i) => (
          <li key={`other-${i}`} data-is="failed">
            <span className="programs__name">
              <b>{row.name}</b> {row.what}
            </span>
            <span className="programs__why">{row.why?.length ? row.why.map((one) => `${one.failed ? `failed ${one.failed}` : `made something else ${one.other}`} of ${one.of} times ${one.where}`).join(', ') : 'not reached in the time there was'}</span>
          </li>
        ))}
      </ol>
    </div>
  );
}
