import { AnimatePresence, motion, useReducedMotion } from 'framer-motion';
import { useEffect, useReducer, useRef, useState } from 'react';

import { brand } from '../brand';
import { thousands, useFrames, useSeen } from '../lib/use';
import { Reveal } from '../ui/Reveal';
import { Rise } from '../ui/Rise';
import './rules.css';
import { meaning, type Mistake, openRules, place, READ, type Side, World, WRITE } from './world';

const HAS = ['has nothing', 'may read', 'may read and write'];
const MISTAKES: [Mistake, string][] = [
  ['none', 'The rules as they are'],
  ['deaf', 'worker-1 ignores “old”'],
  ['empty', 'A page is sent without its bytes'],
  ['overtakes', 'A word overtakes another'],
];

export function Rules() {
  const world = useRef<World>();
  const [, look] = useReducer((n: number) => n + 1, 0);
  const [lost, setLost] = useState(false);
  const [storm, setStorm] = useState(false);
  const [box, seen] = useSeen<HTMLDivElement>('200px');
  const still = useReducedMotion();

  useEffect(() => {
    if (!seen || world.current) return;
    openRules()
      .then((rules) => {
        world.current = new World(rules);
        look();
      })
      .catch(() => setLost(true));
  }, [seen]);

  useFrames(storm && seen, () => {
    const w = world.current!;
    w.storm(4000);
    if (w.wrong || w.uses > 2_000_000) setStorm(false);
    look();
  });

  const act = (run: (w: World) => void) => () => {
    if (!world.current) return;
    setStorm(false);
    run(world.current);
    look();
  };
  const w = world.current;
  const onItsWay = w ? w.wires[0].length + w.wires[1].length : 0;
  const says = !w
    ? 'Loading the rules…'
    : w.wrong
      ? w.wrong
      : storm
        ? 'Reads, writes and deliveries by chance, as fast as this browser can.'
        : w.waits[0] !== null || w.waits[1] !== null
          ? 'A program waits. Let a word through.'
          : onItsWay
            ? 'Words are on their way. You are the network: let them through when you like.'
            : 'Quiet. Have a program read or write.';

  return (
    <section className="rules" id="rules" data-dark aria-labelledby="rules-title">
      <div className="wrap">
        <div className="rules__head">
          <div id="rules-title">
            <Rise text={'Try to read\nan old page.'} />
          </div>
          <Reveal>
            <p>
              Both servers use the same page of the machine&rsquo;s memory, and you are the network between them. Hold a word back as long as you like. Every decision below is made by{' '}
              <a href={`${brand.source}/blob/main/worker/vmm/src/vm/halves/pages.rs`}>the file the vmm runs</a>, compiled for your browser.
            </p>
          </Reveal>
        </div>

        <div className={`bench${w?.wrong ? ' is-wrong' : ''}`} ref={box}>
          {([0, 1] as const).map((side) => (
            <Half key={side} side={side} world={w} act={act} busy={storm} />
          ))}
          <div className="wires">
            {([0, 1] as const).map((from) => (
              <Wire key={from} from={from} world={w} still={!!still || storm} through={act((one) => one.through(from))} />
            ))}
          </div>
        </div>

        <div className="rules__foot">
          <p className="rules__says" role="status" data-wrong={!!w?.wrong || undefined}>
            {lost ? 'This browser cannot run WebAssembly, so the rules cannot be tried here.' : says}
          </p>
          <dl className="rules__count num">
            <div>
              <dt>Reads and writes</dt>
              <dd>{thousands(w?.uses ?? 0)}</dd>
            </div>
            <div>
              <dt>Words heard</dt>
              <dd>{thousands(w?.heard ?? 0)}</dd>
            </div>
            <div data-wrong={!!w?.wrong || undefined}>
              <dt>Old pages read</dt>
              <dd>{w?.wrong ? 1 : 0}</dd>
            </div>
          </dl>
        </div>

        <div className="rules__do">
          <button
            className="btn btn--key"
            disabled={!w}
            onClick={() => {
              if (!w) return;
              if (w.wrong || w.uses > 2_000_000) w.begin();
              setStorm(!storm);
              look();
            }}
          >
            {storm ? 'Stop the storm' : 'Start a storm'}
          </button>
          <fieldset>
            <legend>Break a rule first</legend>
            {MISTAKES.map(([name, label]) => (
              <label key={name} className="pick">
                <input type="radio" name="mistake" checked={(w?.mistake ?? 'none') === name} onChange={act((one) => one.begin(name))} />
                <span>{label}</span>
              </label>
            ))}
          </fieldset>
        </div>
        {w?.wrong && (
          <ol className="rules__steps num">
            {w.steps.slice(-6).map((step, i) => (
              <li key={i}>{step}</li>
            ))}
            <li>{w.wrong}</li>
          </ol>
        )}
      </div>
    </section>
  );
}

type Act = (run: (w: World) => void) => () => void;

function Half({ side, world: w, act, busy }: { side: Side; world?: World; act: Act; busy: boolean }) {
  const has = w?.has(side) ?? 0;
  const waits = w?.waits[side] ?? null;
  const old = !!w && !!has && w.written[side] !== w.latest;
  return (
    <div className="half" data-side={side}>
      <h3>{place[side]}</h3>
      <div className="page" data-has={has} data-old={old || undefined}>
        <span className="page__tab">{HAS[has]}</span>
        <AnimatePresence mode="popLayout" initial={false}>
          {has ? (
            <motion.b key={busy ? 'busy' : w!.written[side]} className="num" initial={busy ? false : { y: 26, opacity: 0 }} animate={{ y: 0, opacity: 1 }} exit={{ opacity: 0, transition: { duration: 0.1 } }} transition={{ type: 'spring', stiffness: 420, damping: 30 }}>
              {thousands(w!.written[side])}
            </motion.b>
          ) : (
            <motion.b key="none" className="page__none" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }}>
              away
            </motion.b>
          )}
        </AnimatePresence>
        <small>{!has ? 'Its bytes are not here.' : !old ? 'The last writing.' : w.wrong ? 'Old, and nothing says so any more.' : 'Old, and the word that says so is on its way.'}</small>
      </div>
      <div className="half__do">
        <button onClick={act((one) => one.program(side, READ))} disabled={waits !== null || !w || !!w.wrong}>
          {waits === READ ? 'Waits to read' : 'Read'}
        </button>
        <button onClick={act((one) => one.program(side, WRITE))} disabled={waits !== null || !w || !!w.wrong}>
          {waits === WRITE ? 'Waits to write' : 'Write'}
        </button>
      </div>
    </div>
  );
}

function Wire({ from, world: w, still, through }: { from: Side; world?: World; still: boolean; through: () => void }) {
  const words = w?.wires[from] ?? [];
  return (
    <div className="wire" data-from={from}>
      <span className="wire__line" aria-hidden />
      <ul aria-label={`On their way from ${place[from]}`}>
        <AnimatePresence initial={false}>
          {words.slice(0, 4).map((one, i) => (
            <motion.li key={one.id} layout={!still} initial={still ? false : { x: from ? 160 : -160, opacity: 0 }} animate={{ x: 0, opacity: 1 }} exit={still ? { opacity: 0, transition: { duration: 0 } } : { x: from ? -140 : 140, opacity: 0, transition: { duration: 0.22 } }} transition={{ type: 'spring', stiffness: 260, damping: 28 }}>
              <button onClick={through} disabled={i > 0 || !!w?.wrong} title={i ? 'Words arrive in the order they were sent' : 'Let it through'}>
                {meaning[one.word]}
              </button>
            </motion.li>
          ))}
        </AnimatePresence>
        {words.length > 4 && <li className="wire__more num">and {words.length - 4} more</li>}
        {!words.length && <li className="wire__none">nothing on its way</li>}
      </ul>
    </div>
  );
}
