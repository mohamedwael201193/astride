import { AnimatePresence, m, useReducedMotion } from 'framer-motion';
import { useEffect, useReducer, useRef, useState } from 'react';
import { Code } from '../ui/Code';

import { thousands, useFrames, useSeen } from '../lib/use';
import { Reveal } from '../ui/Reveal';
import { Rise } from '../ui/Rise';
import './rules.css';
import { type Mistake, openRules, place, READ, says, World, WRITE } from './world';

const HAS = ['Has nothing', 'May read', 'May read and write'];
const FAR = [1, 2, 3];
const MISTAKES: [Mistake, string][] = [
  ['none', 'None'],
  ['early', 'It is printed before home is told'],
  ['forgets', 'Home forgets the other servers'],
  ['deaf', 'worker-2 ignores “old”'],
  ['empty', 'A page is sent without its bytes'],
  ['overtakes', 'A word overtakes another'],
];
const MOST = 2_000_000;

export function Rules() {
  const world = useRef<World>();
  const [, look] = useReducer((n: number) => n + 1, 0);
  const [failed, setFailed] = useState(false);
  const [storm, setStorm] = useState(false);
  const [box, seen] = useSeen<HTMLDivElement>('200px');
  const still = useReducedMotion();

  useEffect(() => {
    if (!seen || world.current) return;
    openRules()
      .then((rules) => {
        world.current = new World(rules, FAR.length);
        look();
      })
      .catch(() => setFailed(true));
  }, [seen]);

  useFrames(storm && seen, () => {
    const w = world.current!;
    w.storm(4000);
    if (w.over || w.uses > MOST) setStorm(false);
    look();
  });

  /** By hand: a storm stops for it, unless it is what one does to a storm. */
  const act = (run: (w: World) => void, stops = true) => () => {
    if (!world.current) return;
    if (stops) setStorm(false);
    run(world.current);
    look();
  };
  const w = world.current;

  return (
    <section className="rules" id="rules" data-dark aria-labelledby="rules-title">
      <div className="wrap">
        <div className="rules__head">
          <div id="rules-title">
            <Rise text={'Try to read\nan old page.'} />
          </div>
          <Reveal>
            <p>
              Four servers use one page of the machine&rsquo;s memory, and you are the network between them. Hold a word back, or pull a plug. Who may have the page is decided by{' '}
              <Code at="/blob/main/worker/vmm/src/vm/halves/star.rs">the files the vmm runs</Code>, compiled for your browser. What is done after a loss follows{' '}
              <Code at="/blob/main/worker/vmm/src/vm/halves/kept.rs">its other rule</Code>: nobody sees what could still be undone.
            </p>
          </Reveal>
        </div>

        <div className={`bench${w?.wrong ? ' is-wrong' : ''}`} ref={box}>
          <Card side={0} world={w} act={act} busy={storm} />
          {FAR.map((far) => (
            <div className="lane" key={far} data-lost={(w && !w.sides[far]!.lives) || undefined}>
              <div className="wires">
                <Wire far={far} way="to" world={w} still={!!still || storm} through={act((one) => one.through(far, 'to'))} />
                <Wire far={far} way="from" world={w} still={!!still || storm} through={act((one) => one.through(far, 'from'))} />
              </div>
              <Card side={far} world={w} act={act} busy={storm} />
            </div>
          ))}
        </div>

        <div className="rules__foot">
          <p className="rules__says" role="status" data-wrong={!!w?.wrong || undefined}>
            {failed ? 'This browser cannot run WebAssembly, so the rules cannot be tried here.' : tells(w, storm)}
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
            <div>
              <dt>Servers lost</dt>
              <dd>{thousands(w?.losses ?? 0)}</dd>
            </div>
            <div data-wrong={!!w?.wrong || undefined}>
              <dt>Rules broken</dt>
              <dd>{w?.wrong ? 1 : 0}</dd>
            </div>
          </dl>
        </div>

        <div className="rules__do">
          <div className="rules__go">
            <button
              className="btn btn--key"
              disabled={!w}
              onClick={() => {
                if (!w) return;
                if (w.over || w.uses > MOST) w.begin();
                setStorm(!storm);
                look();
              }}
            >
              {storm ? 'Stop the storm' : 'Start a storm'}
            </button>
            {w?.over ? (
              <button className="btn btn--night" onClick={act((one) => one.begin())}>
                A new page
              </button>
            ) : (
              <button className="btn btn--night" disabled={!w || storm || !w.onTheWay} onClick={act(quiet)}>
                Let every word through
              </button>
            )}
          </div>
          <Choice name="mistake" legend="Plant a mistake" of={MISTAKES} is={w?.mistake ?? 'none'} pick={(to) => act((one) => one.begin(to))()} />
        </div>
        {w?.wrong && (
          <ol className="rules__steps num" aria-label="The last steps before it">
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

function quiet(w: World) {
  for (let i = 0; i < 200 && w.onTheWay && !w.over; i++)
    for (const far of FAR) {
      w.through(far, 'from');
      w.through(far, 'to');
    }
}

function tells(w: World | undefined, storm: boolean) {
  if (!w) return 'Loading the rules…';
  if (w.wrong) return `${w.mistake === 'none' ? '' : 'Caught. '}${w.wrong}`;
  if (storm) return 'Reads, writes, prints and lost servers by chance, as fast as this browser can.';
  if (w.loss) return w.loss;
  if (w.sides.some((one) => one.waits !== null)) return 'A program waits. Let a word through.';
  if (w.onTheWay) return 'Words are on their way. Let them through when you like.';
  if (w.mistake === 'early' && !w.uses) return 'Have a server write and print, let the first word through, and pull its plug.';
  return 'Quiet. Have a program read, write or print.';
}

type Act = (run: (w: World) => void, stops?: boolean) => () => void;

function Card({ side, world: w, act, busy }: { side: number; world?: World; act: Act; busy: boolean }) {
  const one = w?.sides[side];
  const has = w?.has(side) ?? 0;
  const waits = one?.waits ?? null;
  const lives = one?.lives ?? true;
  const old = !!w && !!has && one!.written !== w.latest;
  const under = !lives ? 'What ran here goes on at home.' : !has ? 'Its bytes are not here.' : !old ? 'The last writing.' : w!.isTold(side) ? 'Old. The word that says so is on its way.' : 'Old, and nothing says so.';
  const name = place(side);
  return (
    <div className="half" data-home={!side || undefined} role="group" aria-label={side ? name : `${name}, home`}>
      <h3>
        {name}
        {!side && <small>the machine&rsquo;s home</small>}
      </h3>
      <div className="page" data-has={lives ? has : 'lost'} data-old={old || undefined} data-wrong={(old && !w!.isTold(side)) || undefined}>
        <span className="page__tab">{lives ? HAS[has] : 'Gone'}</span>
        {busy ? (
          // Many writings a second: nothing fades, or one word would lie over the next.
          <b className={has ? 'num' : 'page__none'}>{has ? thousands(one!.written) : lives ? 'away' : 'lost'}</b>
        ) : (
          <AnimatePresence mode="popLayout" initial={false}>
            {has ? (
              <m.b key={one!.written} className="num" initial={{ y: 26, opacity: 0 }} animate={{ y: 0, opacity: 1 }} exit={{ opacity: 0, transition: { duration: 0.1 } }} transition={{ type: 'spring', stiffness: 420, damping: 30 }}>
                {thousands(one!.written)}
              </m.b>
            ) : (
              <m.b key="none" className="page__none" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }}>
                {lives ? 'away' : 'lost'}
              </m.b>
            )}
          </AnimatePresence>
        )}
        <small>{under}</small>
      </div>
      {!side && (
        <p className="half__printed num">
          Printed on its console: <b>{w?.printed === null || !w ? 'nothing' : `writing ${thousands(w.printed)}`}</b>
        </p>
      )}
      <div className="half__do">
        {lives ? (
          <>
            {([READ, WRITE] as const).map((what) => (
              <button key={what} onClick={act((all) => all.program(side, what))} disabled={waits !== null || !w || w.over || busy} aria-label={`A program on ${name} ${what ? 'writes' : 'reads'} the page`}>
                {waits === what ? 'Waits' : what ? 'Write' : 'Read'}
              </button>
            ))}
            <button onClick={act((all) => all.prints(side))} disabled={!has || waits !== null || w!.over || busy} aria-label={`A program on ${name} prints what it has`}>
              Print
            </button>
            {side > 0 && (
              <button className="half__pull" onClick={act((all) => all.loses(side), false)} disabled={!w || w.over} aria-label={`Pull the plug on ${name}`}>
                Pull the plug
              </button>
            )}
          </>
        ) : (
          <button className="half__join" onClick={act((all) => all.joins(side), false)} disabled={!w || w.over}>
            A new server
          </button>
        )}
      </div>
    </div>
  );
}

function Wire({ far, way, world: w, still, through }: { far: number; way: 'to' | 'from'; world?: World; still: boolean; through: () => void }) {
  const words = w?.sides[far]![way] ?? [];
  const lives = w?.sides[far]!.lives ?? true;
  const sign = way === 'to' ? -1 : 1;
  return (
    <div className="wire" data-way={way}>
      <span className="wire__line" aria-hidden />
      <ul aria-label={way === 'to' ? `On their way to ${place(far)}` : `On their way from ${place(far)}`}>
        <AnimatePresence initial={false}>
          {words.slice(0, 3).map((one, i) => (
            <m.li key={one.id} initial={still ? false : { x: sign * 90, opacity: 0 }} animate={{ x: 0, opacity: 1 }} exit={still ? { opacity: 0, transition: { duration: 0 } } : { x: -sign * 90, opacity: 0, transition: { duration: 0.2 } }} transition={{ type: 'spring', stiffness: 260, damping: 28 }}>
              <button onClick={through} disabled={i > 0 || w?.over} title={i ? 'Words arrive in the order they were sent' : 'Let it through'}>
                {says(one)}
              </button>
            </m.li>
          ))}
        </AnimatePresence>
        {words.length > 3 && <li className="wire__more num">and {words.length - 3} more</li>}
        {!words.length && way === 'to' && !w?.sides[far]!.from.length && <li className="wire__none">{lives ? 'nothing on its way' : 'no line'}</li>}
      </ul>
    </div>
  );
}

function Choice<T extends string>({ name, legend, of, is, pick }: { name: string; legend: string; of: [T, string][]; is: T; pick: (to: T) => void }) {
  return (
    <fieldset>
      <legend>{legend}</legend>
      {of.map(([value, label]) => (
        <label key={value} className="pick">
          <input type="radio" name={name} checked={is === value} onChange={() => pick(value)} />
          <span>{label}</span>
        </label>
      ))}
    </fieldset>
  );
}
