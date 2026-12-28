import { motion, useReducedMotion } from 'framer-motion';

import { brand } from '../brand';
import { measured, type Row } from '../data/measured';
import { day, many, on, which } from '../lib/build';
import { Reveal } from '../ui/Reveal';
import { Rise } from '../ui/Rise';
import { Checked } from './Losses';

const EASE = [0.16, 1, 0.3, 1] as const;

/** How many times as fast on several servers as on one alone. The middle line is "no difference". */
export function Gains() {
  const { programs, speed } = measured;
  if (!programs && !speed) return null;
  return (
    <section className="gains" id="gains" aria-labelledby="gains-title">
      <div className="wrap">
        <div className="gains__head">
          <div id="gains-title">
            <Rise text={'What gains,\nand what loses.'} />
          </div>
          <Reveal>
            <p>A program gains when it computes on memory of its own. It loses when its threads write the same memory, or start, sleep and wake all the time.</p>
          </Reveal>
        </div>
        {speed && <Speed speed={speed} />}
        {programs && <Programs programs={programs} />}
        <Checked />
      </div>
    </section>
  );
}

function Speed({ speed }: { speed: NonNullable<typeof measured.speed> }) {
  const sizes = [...new Set(speed.rows.map((row) => row.servers))].sort((a, b) => a - b);
  const largest = sizes.at(-1)!;
  const still = useReducedMotion();
  return (
    <div className="speed">
      <h3>Programs that only compute</h3>
      <p>From a standing start, so the time in which everything moves over counts. 1× is {speed.build.earlier ? 'home' : 'the best server'} alone.</p>
      {sizes.map((size) => (
        <div className="speed__size" key={size}>
          <h4>On {many(size)} servers</h4>
          <ul>
            {speed.rows
              .filter((row) => row.servers === size)
              .map((row) => (
                <li key={row.seconds}>
                  <span className="num">for {row.seconds} s</span>
                  <span className="speed__lane" style={{ '--one': `${100 / largest}%` } as never} aria-hidden>
                    <motion.i style={{ width: `${(100 * row.times) / largest}%`, originX: 0 }} initial={still ? false : { scaleX: 0 }} whileInView={{ scaleX: 1 }} viewport={{ once: true }} transition={{ duration: 0.7, ease: EASE }} />
                  </span>
                  <b className="num">{row.times.toFixed(2)}×</b>
                  <small className="num">{row.share}% of what they do side by side</small>
                </li>
              ))}
          </ul>
        </div>
      ))}
      <p className="gains__note">
        {speed.few !== null && `With only as many programs as one server has processors it was ${speed.few.toFixed(2)}×. `}
        Measured on {day(speed.build.day)}, on {on(speed.build)}, with {which(speed.build)}.
      </p>
    </div>
  );
}

function Programs({ programs }: { programs: NonNullable<typeof measured.programs> }) {
  const rows = [...programs.rows].sort((a, b) => b.times - a.times);
  // By ratio: twice as slow is drawn as long as twice as fast.
  const [best, worst] = [Math.max(1.5, rows[0]!.times), Math.min(1 / 1.5, rows.at(-1)!.times)].map(Math.log) as [number, number];
  const scale = { one: (100 * -worst) / (best - worst), of: 100 / (best - worst) };
  const loses = rows.filter((row) => row.times < 1).length;
  return (
    <>
      <h3>Real programs</h3>
      <p className="gains__what">
        Each ran on a machine of one server&rsquo;s size and on one with the processors of {programs.build.servers === 2 ? 'both' : `all ${many(programs.build.servers)}`}. {loses} of the {rows.length} were slower for it. They were{' '}
        <a href={`${brand.source}/commits/main/worker/try/halves/programs`}>named in the repository first</a>, and none was left out after.
      </p>
      <ul className="bars" style={{ '--one': `${scale.one}%` } as never}>
        {rows.map((row, i) => (
          <Bar key={`${row.name} ${row.queue}`} row={row} scale={scale} at={i} />
        ))}
      </ul>
      <p className="gains__note">
        Against {programs.of} alone. {programs.rounds > 1 ? `Seconds are the middle of ${many(programs.rounds)} rounds.` : 'One round each: a small difference may be chance.'}{' '}
        {programs.failed > 0 && `${programs.failed} more did not run to their end somewhere. `}
        Measured on {day(programs.build.day)}, on {on(programs.build)}, with {which(programs.build)}.
      </p>
    </>
  );
}

function Bar({ row, scale, at }: { row: Row; scale: { one: number; of: number }; at: number }) {
  const still = useReducedMotion();
  const width = Math.abs(Math.log(row.times)) * scale.of;
  const left = row.times >= 1 ? scale.one : scale.one - width;
  return (
    <li className={row.times >= 1 ? '' : 'is-less'}>
      <span className="bars__name">
        {row.name}
        <small>{row.what}</small>
      </span>
      <span className="bars__lane" aria-hidden>
        <motion.i style={{ left: `${left}%`, width: `${Math.max(width, 0.4)}%`, originX: row.times >= 1 ? 0 : 1 }} initial={still ? false : { scaleX: 0 }} whileInView={{ scaleX: 1 }} viewport={{ once: true }} transition={{ duration: 0.7, delay: (at % 12) * 0.03, ease: EASE }} />
      </span>
      <b className="num">{row.times.toFixed(2)}×</b>
      <small className="bars__secs num">
        {row.alone.toFixed(0)} s to {row.many.toFixed(0)} s
      </small>
    </li>
  );
}
