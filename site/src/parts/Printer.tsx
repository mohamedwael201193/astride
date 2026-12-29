import { AnimatePresence, motion, useReducedMotion } from 'framer-motion';
import { useEffect, useRef, useState } from 'react';

import type { Receipt, Receipts } from '../data/measured';
import { thousands } from '../lib/use';
import './printer.css';

const HOW = { reset: 'server reset', killed: 'vmm killed' } as const;
const utc = (ms: number) => new Date(ms).toISOString().replace('T', ' ').replace('Z', '');
const cpus = (all: number[]) => all.join(', ');

const why = (one: Receipt) =>
  one.why === 'first' ? 'the first of the run' : one.why === 'longest' ? 'the longest wait of the run' : `${one.why} of the way through the run`;

const cost = (one: Receipt) => (one.cost === null ? 'not the same for every server: see the line' : one.cost === '' ? 'nothing would be lost' : `the machine would end: ${one.cost}`);

/** The losses of one run, printed one at a time as they were written. */
export function Printer({ of }: { of: Receipts }) {
  const still = useReducedMotion();
  const n = of.drawn.length;
  const track = useRef<HTMLDivElement>(null);
  const [printed, setPrinted] = useState(0);
  const [shown, setShown] = useState(0);

  // Scrolling on through prints the next one. Nothing printed is taken back.
  useEffect(() => {
    if (still) return;
    let most = 0;
    const look = () => {
      const top = track.current?.getBoundingClientRect().top ?? innerHeight;
      if (top > innerHeight * 0.55) return;
      const at = Math.min(n, 1 + Math.max(0, Math.floor((84 - top) / (innerHeight * 0.17))));
      if (at > most) {
        most = at;
        setPrinted((had) => Math.max(had, at));
      }
    };
    look();
    addEventListener('scroll', look, { passive: true });
    return () => removeEventListener('scroll', look);
  }, [still, n]);
  useEffect(() => setShown(Math.max(0, printed - 1)), [printed]);

  const about = (
    <p className="printer__rule">
      {n} of the {thousands(of.losses)} losses of one run on {of.where}: the first, the one the machine was longest in going on from, and those a seventh of the way through, two sevenths, and so on. Each as the file has it.
    </p>
  );

  if (still)
    return (
      <div className="printer printer--all">
        {about}
        <ol className="printer__all">
          {of.drawn.map((one) => (
            <li key={one.loss}>
              <Paper one={one} of={of} />
            </li>
          ))}
        </ol>
      </div>
    );

  const one = printed ? of.drawn[shown]! : null;
  const done = printed >= n;
  return (
    <div className="printer" ref={track} style={{ '--n': n } as never}>
      {about}
      <div className="printer__stick">
        <div className="printer__unit">
          <div className="printer__head">
            <i className="printer__bolt" />
            <i className="printer__bolt" />
            <Wheel turns={printed} />
            <span className="printer__plate">losses.jsonl</span>
            <button
              className="key"
              aria-disabled={done}
              onClick={() => {
                if (done) setShown((shown + 1) % n);
                else setPrinted(printed + 1);
              }}
            >
              {done ? 'Show the next receipt' : 'Print the next loss'}
            </button>
            <span className="printer__slot" />
          </div>
          <div className="printer__mouth">
            <AnimatePresence initial={false}>
              {one && (
                <motion.div
                  key={one.loss}
                  className="printer__feed"
                  initial={{ y: '-101%' }}
                  animate={{ y: 0, transition: { duration: 0.85, ease: (t: number) => Math.min(1, Math.floor(t * 18) / 17) } }}
                  exit={{ y: 46, x: 70, rotate: 7, opacity: 0, transition: { duration: 0.42, ease: [0.5, 0, 1, 1] } }}
                >
                  <Paper one={one} of={of} />
                </motion.div>
              )}
            </AnimatePresence>
          </div>
        </div>
        <div className="printer__side">
          <ol className="printer__pile" aria-label="Printed receipts">
            {of.drawn.slice(0, printed).map((each, i) => (
              <li key={each.loss}>
                <button aria-current={i === shown} onClick={() => setShown(i)}>
                  <b className="num">{thousands(each.loss)}</b>
                  <span>{why(each)}</span>
                  <time className="num">{utc(each.ms).slice(11)}</time>
                </button>
              </li>
            ))}
          </ol>
        </div>
        <p className="sr-only" role="status">
          {one ? `Receipt ${shown + 1} of ${n}: loss ${one.loss}, on without it after ${Math.round(one.after * 1000)} ms.` : ''}
        </p>
      </div>
    </div>
  );
}

/** A small flywheel on the printer's shaft: a quarter turn and a bit for each receipt. */
function Wheel({ turns }: { turns: number }) {
  return (
    <svg className="printer__wheel" viewBox="-20 -20 40 40" aria-hidden style={{ rotate: `${turns * 112}deg` }}>
      <circle r="18" />
      <circle r="12.5" />
      {[0, 90, 180, 270].map((a) => (
        <circle key={a} className="hole" r="3" cx={Math.round(8 * Math.cos((a * Math.PI) / 180))} cy={Math.round(8 * Math.sin((a * Math.PI) / 180))} />
      ))}
      <path d="M0 -18v6" />
    </svg>
  );
}

function Paper({ one, of }: { one: Receipt; of: Receipts }) {
  const rows: [string, string][] = [
    ['server', one.server],
    ['how', HOW[of.how]],
    one.there ? ['processors there', cpus(one.there)] : ['processors away', `${cpus(one.away)} (all lent ones)`],
    ['home had said', cost(one)],
    ['on without it after', `${thousands(Math.round(one.after * 1000))} ms`],
    ['orders confirmed by then', thousands(one.confirmed)],
  ];
  return (
    <article className="paper" aria-label={`Loss ${one.loss}`}>
      <header>
        <b>ASTRIDE</b>
        <span>a server is lost</span>
      </header>
      <p className="paper__no num">
        <span>loss</span> {thousands(one.loss)}
      </p>
      <p className="paper__time num">
        <time dateTime={new Date(one.ms).toISOString()}>{utc(one.ms)}</time> UTC
      </p>
      <dl>
        {rows.map(([name, said]) => (
          <div key={name}>
            <dt>{name}</dt>
            <dd className="num">{said}</dd>
          </div>
        ))}
      </dl>
      <p className="paper__why">{why(one)}</p>
      <code>{one.raw}</code>
      <p className="paper__file">
        {of.file}
        <br />
        line {thousands(one.line)}
      </p>
    </article>
  );
}
