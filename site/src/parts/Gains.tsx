import { motion, useReducedMotion } from 'framer-motion';

import { brand } from '../brand';
import data from '../data/programs.json';
import { Reveal } from '../ui/Reveal';
import { Rise } from '../ui/Rise';

type Row = { name: string; what: string; home: number; other: number; both: number; expected: string; queue: boolean };

/** How many times as fast on both servers as on worker-0 alone. The middle line is "no difference". */
export function Gains() {
  const rows = [...(data.rows as Row[])].map((row) => ({ ...row, times: row.home / row.both })).sort((a, b) => b.times - a.times);
  const most = Math.max(2, ...rows.map((row) => row.times));
  return (
    <section className="gains" id="gains" aria-labelledby="gains-title">
      <div className="wrap">
        <div className="gains__head">
          <div id="gains-title">
            <Rise text={'What gains,\nand what loses.'} />
          </div>
          <Reveal>
            <p>
              {rows.length} runs of real programs, each on the largest machine one server holds and on one of twice as many processors. They were <a href={`${brand.source}/commits/main/worker/try/halves/programs`}>named in the repository first</a>, and none was left out after.
            </p>
          </Reveal>
        </div>
        <ul className="bars">
          {rows.map((row, i) => (
            <Bar key={`${row.name} ${row.queue}`} row={row} most={most} at={i} />
          ))}
        </ul>
        <p className="gains__note">
          Seconds are the middle of {data.rounds} rounds. Two servers are not worth two: the best a program can do here is about twice.
        </p>
      </div>
    </section>
  );
}

function Bar({ row, most, at }: { row: Row & { times: number }; most: number; at: number }) {
  const still = useReducedMotion();
  // The line of 1 stands at 40%: there is more room for what gains.
  const width = row.times >= 1 ? ((row.times - 1) / (most - 1)) * 60 : (1 - row.times) * 40;
  const left = row.times >= 1 ? 40 : 40 - width;
  return (
    <li className={row.times >= 1 ? '' : 'is-less'}>
      <span className="bars__name">
        {row.name}
        <small>{row.what}</small>
      </span>
      <span className="bars__lane" aria-hidden>
        <motion.i style={{ left: `${left}%`, width: `${Math.max(width, 0.4)}%`, originX: row.times >= 1 ? 0 : 1 }} initial={still ? false : { scaleX: 0 }} whileInView={{ scaleX: 1 }} viewport={{ once: true }} transition={{ duration: 0.7, delay: (at % 12) * 0.03, ease: [0.16, 1, 0.3, 1] }} />
      </span>
      <b className="num">{row.times.toFixed(2)}×</b>
      <small className="bars__secs num">
        {row.home.toFixed(0)} s to {row.both.toFixed(0)} s
      </small>
    </li>
  );
}
