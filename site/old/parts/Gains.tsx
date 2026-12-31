import { m, useReducedMotion } from 'framer-motion';
import { useState, type ReactNode } from 'react';
import { Code } from '../ui/Code';

import { type EarlierSpeed, type Gain, measured, type Programs as ProgramsOf, type Row, type Speed as SpeedOf } from '../data/measured';
import { day, many, on, which } from '../lib/build';
import { Reveal } from '../ui/Reveal';
import { Rise } from '../ui/Rise';
import { Checked } from './Losses';

const EASE = [0.16, 1, 0.3, 1] as const;

/** How many times as fast on several servers as on one alone. The middle line is "no difference". */
export function Gains() {
  const { programs, speed, daily, metal } = measured;
  if (!programs && !speed) return null;
  return (
    <section className="gains" id="gains" aria-labelledby="gains-title">
      <div className="wrap">
        <div className="gains__head">
          <div id="gains-title">
            <Rise text={'What gains,\nand what loses.'} />
          </div>
          <Reveal>
            <p>A program gains when it computes on memory of its own. It gains nothing, or loses, when its threads write the same memory, or when it starts processes all the time.</p>
          </Reveal>
        </div>
        {speed && ('earlier' in speed ? <Before speed={speed} /> : <Speed speed={speed} />)}
        {daily && <Daily daily={daily} />}
        {programs && <Programs programs={programs} title="Real programs" />}
        {metal?.speed && !('earlier' in metal.speed) && <Speed speed={metal.speed} title="Programs that only compute, on physical servers" />}
        {metal?.programs && <Programs programs={metal.programs} title="Real programs, on physical servers" />}
        <Checked />
      </div>
    </section>
  );
}

const times = (n: number) => `${n.toFixed(2)}×`;

function Speed({ speed, title = 'Programs that only compute' }: { speed: SpeedOf; title?: string }) {
  const largest = speed.on.at(-1)!;
  const processors = speed.build.each && speed.build.each * largest.servers;
  const most = Math.max(largest.servers, ...speed.on.map((one) => one.after), ...speed.programs.map((one) => one.after));
  return (
    <div className="speed">
      <h3>{title}</h3>
      <p>
        They begin at home and go to the other servers one at a time, once each has computed for a tenth of a second. 1× is the best server alone.
      </p>
      <Ramp speed={speed} />
      <Group title="As many programs as processors">
        {speed.on.map((one) => (
          <Bars key={one.servers} name={`${many(one.servers)} servers`} of={one} most={most} seconds={speed.seconds} />
        ))}
      </Group>
      {speed.programs.length > 0 && (
        <Group title={processors ? `More and fewer, on its ${processors} processors` : 'More and fewer programs'}>
          {speed.programs.map((one) => (
            <Bars key={one.programs} name={`${one.programs} programs`} of={one} most={most} seconds={speed.seconds} />
          ))}
        </Group>
      )}
      <p className="gains__note">
        The middle of {many(speed.rounds)} rounds. Measured on {day(speed.build.day)}, on {on(speed.build)}, with {which(speed.build)}.
      </p>
    </div>
  );
}

function Group({ title, children }: { title: string; children: ReactNode }) {
  return (
    <div className="speed__size">
      <h4>{title}</h4>
      <ul>{children}</ul>
    </div>
  );
}

function Lane({ width, one, faint }: { width: number; one: number; faint?: boolean }) {
  const still = useReducedMotion();
  return (
    <span className="speed__lane" data-faint={faint || undefined} style={{ '--one': `${one}%` } as never} aria-hidden>
      <m.i style={{ width: `${width}%`, originX: 0 }} initial={still ? false : { scaleX: 0 }} whileInView={{ scaleX: 1 }} viewport={{ once: true }} transition={{ duration: 0.7, ease: EASE }} />
    </span>
  );
}

function Bars({ name, of, most, seconds }: { name: string; of: Gain; most: number; seconds: number }) {
  return (
    <>
      <li className={of.after < 1 ? 'is-less' : ''}>
        <span>{name}</span>
        <Lane width={(100 * of.after) / most} one={100 / most} />
        <b className="num">{times(of.after)}</b>
        <small className="num">once they are spread{typeof of.ramp === 'number' && `, after ${of.ramp} s`}</small>
      </li>
      <li className={of.times < 1 ? 'is-less' : ''}>
        <span />
        <Lane width={(100 * of.times) / most} one={100 / most} faint />
        <b className="num">{times(of.times)}</b>
        <small className="num">over the whole run of {seconds} s</small>
      </li>
    </>
  );
}

/** Second by second from the start: the ramp is what the first seconds cost. */
function Ramp({ speed }: { speed: SpeedOf }) {
  const [w, h] = [1000, 260];
  const longest = Math.max(...speed.curves.map((one) => one.times.length));
  const most = Math.max(...speed.curves.flatMap((one) => one.times)) * 1.06;
  // Names stand beside where the curves end, and no two on one another.
  const names = [...speed.curves]
    .sort((a, b) => b.times.at(-1)! - a.times.at(-1)!)
    .reduce<{ servers: number; top: number }[]>((above, one) => [...above, { servers: one.servers, top: Math.max(100 - (100 * one.times.at(-1)!) / most, above.length ? above.at(-1)!.top + 9 : 0) }], []);
  const at = (i: number, value: number) => `${((i + 0.5) / longest) * w} ${h - (value / most) * h}`;
  return (
    <figure className="ramp">
      <div className="ramp__plot">
        <svg viewBox={`0 0 ${w} ${h}`} preserveAspectRatio="none" role="img" aria-label={`Work in each second. ${speed.on.map((one) => `${many(one.servers)} servers reach ${times(one.after)}`).join(', ')}`}>
          {speed.curves.map((one) => (
            <polyline key={one.servers} points={one.times.map((value, i) => at(i, value)).join(' ')} className={one.servers === 1 ? 'is-one' : ''} style={{ opacity: one.servers === 1 ? 1 : 0.4 + (0.6 * one.servers) / speed.curves.length }} vectorEffect="non-scaling-stroke" />
          ))}
        </svg>
        {names.map((one) => (
          <span key={one.servers} style={{ top: `${one.top}%` }}>
            {one.servers === 1 ? 'one alone' : `${one.servers} servers`}
          </span>
        ))}
      </div>
      <figcaption className="num">
        <span>start</span>
        <span>{longest} s</span>
      </figcaption>
    </figure>
  );
}

function Before({ speed }: { speed: EarlierSpeed }) {
  return (
    <div className="speed">
      <h3>Programs that only compute</h3>
      <p>From a standing start, so the time in which everything moves over counts. 1× is home alone.</p>
      <Group title="On two servers">
        {speed.earlier.map((row) => (
          <li key={row.seconds}>
            <span className="num">for {row.seconds} s</span>
            <Lane width={(100 * row.times) / 2} one={50} />
            <b className="num">{times(row.times)}</b>
            <small className="num">{row.share}% of what they do side by side</small>
          </li>
        ))}
      </Group>
      <p className="gains__note">
        Measured on {day(speed.build.day)}, on {on(speed.build)}, with {which(speed.build)}.
      </p>
    </div>
  );
}

function Daily({ daily }: { daily: NonNullable<typeof measured.daily> }) {
  const slower = daily.rows.filter((row) => row.all > row.one).length;
  const things = [...new Set(daily.rows.map((row) => row.what))];
  const time = (ms: number) => (ms < 1000 ? `${ms.toFixed(0)} ms` : `${(ms / 1000).toFixed(1)} s`);
  return (
    <div className="daily">
      <h3>What one does with it all day</h3>
      <p className="gains__what">
        {slower === daily.rows.length ? 'All of this' : `${slower} of these ${daily.rows.length}`} took longer than on a machine of one server. From the order to its end, the middle of all tries.
      </p>
      <table>
        <thead>
          <tr>
            <th scope="col">What</th>
            <th scope="col">Beside it</th>
            <th scope="col">One server</th>
            <th scope="col">All {many(daily.build.servers)}</th>
            <th scope="col">Takes</th>
          </tr>
        </thead>
        {things.map((thing) => (
          <tbody key={thing}>
            {daily.rows
              .filter((row) => row.what === thing)
              .map((row, i, rows) => (
                <tr key={row.beside}>
                  {!i && (
                    <th scope="rowgroup" rowSpan={rows.length}>
                      {thing.replace(/`/g, '')}
                    </th>
                  )}
                  <td>{row.beside ? `${row.beside} programs compute` : 'nothing'}</td>
                  <td className="num">{time(row.one)}</td>
                  <td className="num">{time(row.all)}</td>
                  <td className={`num ${row.all > row.one ? 'is-less' : ''}`}>
                    <b>{(row.all / row.one).toFixed(1)}×</b> as long
                  </td>
                </tr>
              ))}
          </tbody>
        ))}
      </table>
      <p className="gains__note">
        Measured on {day(daily.build.day)}, on {on(daily.build)}, with {which(daily.build)}.
      </p>
    </div>
  );
}

type Ran = Row & { times: number; alone: number; many: number };

function Programs({ programs, title }: { programs: ProgramsOf; title: string }) {
  // What gains most first, as data.py has them; those without a time come after.
  const rows = programs.rows.filter((row): row is Ran => row.times !== null);
  const others = programs.rows.filter((row) => row.times === null);
  const failed = others.filter((row) => row.why?.length).length;
  const { servers } = programs.builds[0]!;
  // By ratio: twice as slow is drawn as long as twice as fast.
  const [best, worst] = [Math.max(1.5, rows[0]?.times ?? 1), Math.min(1 / 1.5, rows.at(-1)?.times ?? 1)].map(Math.log) as [number, number];
  const scale = { one: (100 * -worst) / (best - worst), of: 100 / (best - worst) };
  const loses = rows.filter((row) => row.times < 1).length;
  const [every, setEvery] = useState(false);
  // The five that gain most and all that lose; the ones between on request.
  const between = rows.filter((row, i) => i >= 5 && row.times >= 1);
  const shown = every ? rows : rows.filter((row) => !between.includes(row));
  return (
    <>
      <h3>{title}</h3>
      <p className="gains__what">
        Each ran on a machine of one server&rsquo;s size and on one with the processors of {servers === 2 ? 'both' : `all ${many(servers)}`}. {loses} of the {programs.rows.length} ran slower for it{failed > 0 && `, and ${failed} did not do ${failed === 1 ? 'its' : 'their'} work somewhere`}. They were{' '}
        <Code at="/commits/main/worker/try/halves/programs">named in the repository first</Code>, and none was left out after.
      </p>
      <ul className="bars" style={{ '--one': `${scale.one}%` } as never}>
        {shown.map((row, i) => (
          <Bar key={`${row.name} ${row.queue} ${row.rounds}`} row={row} scale={scale} at={i} />
        ))}
        {others.map((row) => (
          <Failed key={`${row.name} ${row.queue} ${row.rounds}`} row={row} />
        ))}
      </ul>
      {between.length > 0 && (
        <button className="bars__more" aria-expanded={every} onClick={() => setEvery(!every)}>
          {every ? 'Show fewer' : `Show ${between.length} more, from ${times(between[0]!.times)} to ${times(between.at(-1)!.times)}`}
        </button>
      )}
      <p className="gains__note">
        Against {programs.of} alone. Seconds are the middle of the rounds that each was run.{programs.rows.some((row) => row.rounds === 1) && ' Of one round a small difference may be chance.'}{' '}
        {[...new Set(programs.builds.map((build) => `Measured on ${day(build.day)}, on ${on(build)}, with ${which(build)}.`))].join(' ')}
      </p>
    </>
  );
}

const rounds = (n: number) => (n === 1 ? 'one round' : `${many(n)} rounds`);

function Name({ row }: { row: Row }) {
  return (
    <span className="bars__name">
      {row.name}
      <small>{row.what}</small>
    </span>
  );
}

/** One that has no time to compare: where it failed and how often, in place of a bar. */
function Failed({ row }: { row: Row }) {
  const often = (some: number, of: number) => (of === 1 ? 'in its one round' : `in ${many(some)} of ${many(of)} rounds`);
  const why = row.why?.map((one) => [one.failed && `failed ${one.where} ${often(one.failed, one.of)}`, one.other && `made something else ${one.where} ${often(one.other, one.of)}`].filter(Boolean).join(', '));
  return (
    <li className="is-less">
      <Name row={row} />
      <span className="bars__why">{why?.length ? `It ${why.join(', ')}.` : 'There was no time left for it.'}</span>
      <b>{why?.length ? 'failed' : 'not run'}</b>
      <small className="bars__secs num">{row.rounds > 0 && rounds(row.rounds)}</small>
    </li>
  );
}

function Bar({ row, scale, at }: { row: Ran; scale: { one: number; of: number }; at: number }) {
  const still = useReducedMotion();
  const width = Math.abs(Math.log(row.times)) * scale.of;
  const left = row.times >= 1 ? scale.one : scale.one - width;
  return (
    <li className={row.times >= 1 ? '' : 'is-less'}>
      <Name row={row} />
      <span className="bars__lane" aria-hidden>
        <m.i style={{ left: `${left}%`, width: `${Math.max(width, 0.4)}%`, originX: row.times >= 1 ? 0 : 1 }} initial={still ? false : { scaleX: 0 }} whileInView={{ scaleX: 1 }} viewport={{ once: true }} transition={{ duration: 0.7, delay: (at % 12) * 0.03, ease: EASE }} />
      </span>
      <b className="num">{row.times.toFixed(2)}×</b>
      <small className="bars__secs num">
        {row.alone.toFixed(0)} s to {row.many.toFixed(0)} s<span>{rounds(row.rounds)}</span>
      </small>
    </li>
  );
}
