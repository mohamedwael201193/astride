import { useEffect, useReducer, useRef, useState } from 'react';

import { Code } from '../ui/Code';
import { thousands, useFrames, useSeen } from '../lib/use';
import { Lit } from '../ui/Lit';
import './rules.css';
import { type Mistake, openRules, place, READ, says, type Word, World, WRITE } from './world';

const HAS = ['has nothing', 'may read', 'may read and write'];
const FAR = [1, 2, 3];
const MISTAKES: [Mistake, string][] = [
  ['none', 'No mistake'],
  ['early', 'Print before home is told'],
  ['forgets', 'Home forgets the others'],
  ['deaf', 'worker-2 ignores “old”'],
  ['empty', 'A page without its bytes'],
  ['overtakes', 'A word overtakes another'],
];
const MOST = 2_000_000;

export function Rules() {
  const world = useRef<World>();
  const [, look] = useReducer((n: number) => n + 1, 0);
  const [failed, setFailed] = useState(false);
  const [storm, setStorm] = useState(false);
  const [box, seen] = useSeen<HTMLDivElement>('200px');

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
    <section className="rules" id="rules" data-ground="night" aria-labelledby="rules-title">
      <div className="wrap">
        <div className="rules__head">
          <Lit id="rules-title" lines={['Try to have', 'a program notice.']} />
          <p>
            Four servers use one page of memory, and you are the network. Each tag on a line is a message: tap it to let it through, or hold it back, or switch a server off. Nobody may notice that there are four. Who may have the page is decided by{' '}
            <Code at="/blob/main/worker/vmm/src/vm/halves/star.rs">the same code that runs in the vmm</Code>, compiled for your browser. What follows a loss is told after it here, not compiled.
          </p>
        </div>

        <div className="bench" ref={box} data-wrong={!!w?.wrong || undefined}>
          <Card side={0} world={w} act={act} busy={storm} />
          <div className="bench__far">
            {FAR.map((far) => (
              <div className="lane" key={far} data-lost={(w && !w.sides[far]!.lives) || undefined}>
                <div className="lane__line">
                  <Words far={far} way="to" world={w} act={act} />
                  <Words far={far} way="from" world={w} act={act} />
                </div>
                <Card side={far} world={w} act={act} busy={storm} />
              </div>
            ))}
          </div>
        </div>

        <div className="rules__foot">
          <p className="rules__says" role="status" data-wrong={!!w?.wrong || undefined}>
            {failed ? 'This browser cannot run WebAssembly, so the rules cannot be tried here.' : tells(w, storm)}
          </p>
          <dl className="num">
            {(
              [
                ['reads and writes', w?.uses],
                ['servers lost', w?.losses],
                ['rules broken', w?.wrong ? 1 : 0],
              ] as const
            ).map(([what, n]) => (
              <div key={what}>
                <dd>{thousands(n ?? 0)}</dd>
                <dt>{what}</dt>
              </div>
            ))}
          </dl>
        </div>

        <div className="rules__do">
          {w?.over ? (
            <button className="btn" onClick={act((one) => one.begin())}>
              Take a new page
            </button>
          ) : (
            <button
              className="btn"
              disabled={!w}
              onClick={() => {
                if (!w) return;
                if (w.uses > MOST) w.begin();
                setStorm(!storm);
                look();
              }}
            >
              {storm ? 'Stop the storm' : 'Start a storm'}
            </button>
          )}
          <button className="btn btn--line" disabled={!w || w.over || storm || !w.onTheWay} onClick={act(quiet)}>
            Let every word through
          </button>
          <fieldset>
            <legend>Plant a mistake in the rules, and see it caught</legend>
            {MISTAKES.map(([value, label]) => (
              <label key={value}>
                <input type="radio" name="mistake" checked={(w?.mistake ?? 'none') === value} onChange={act((one) => one.begin(value))} />
                <span>{label}</span>
              </label>
            ))}
          </fieldset>
        </div>
        {w?.wrong && (
          <ol className="rules__steps" aria-label="The last steps before it">
            {w.steps.slice(-5).map((step, i) => (
              <li key={i}>{step}</li>
            ))}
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
  if (!w) return 'The rules are on their way.';
  if (w.wrong) return `${w.mistake === 'none' ? '' : 'Caught. '}${w.wrong}`;
  if (storm) return 'Reads, writes, prints and lost servers by chance, as fast as your browser can.';
  if (w.past) return w.past;
  if (w.loss) return w.loss;
  if (w.sides.some((one) => one.waits !== null)) return 'A program waits. Let a word through.';
  if (w.onTheWay) return 'Words are on their way. Let them through when you like.';
  if (w.mistake === 'early' && !w.uses) return 'Have a server write and print, let its first word through, and switch it off.';
  return 'It is quiet. Have a program read, write or print.';
}

type Act = (run: (w: World) => void, stops?: boolean) => () => void;

function Card({ side, world: w, act, busy }: { side: number; world?: World; act: Act; busy: boolean }) {
  const one = w?.sides[side];
  const has = w?.has(side) ?? 0;
  const waits = one?.waits ?? null;
  const lives = one?.lives ?? true;
  const old = !!w && !!has && one!.written !== w.latest;
  const name = place(side);
  return (
    <div className="card" data-home={!side || undefined} data-gone={!lives || undefined} role="group" aria-label={side ? name : `${name}, home`}>
      <h3>
        {name}
        <small>{!side ? 'home' : lives ? HAS[has] : 'gone'}</small>
      </h3>
      <div className="sheet" data-has={lives ? has : 'gone'} data-old={old || undefined}>
        <b className="num">{has ? thousands(one!.written) : lives ? 'away' : '–'}</b>
        <small>{!lives ? 'What ran here goes on at home.' : !has ? 'Its bytes are elsewhere.' : !old ? 'the last writing' : w!.isTold(side) ? 'old, and a word on its way says so' : 'old, and nothing says so'}</small>
      </div>
      {!side && (
        <p className="card__printed num">
          The world has seen {w?.printed == null ? 'nothing yet' : `writing ${thousands(w.printed)}`}.
        </p>
      )}
      <div className="card__do">
        {lives ? (
          <>
            {([READ, WRITE] as const).map((what) => (
              <button key={what} onClick={act((all) => all.program(side, what))} disabled={waits !== null || !w || w.over || busy} aria-label={`A program on ${name} ${what ? 'writes' : 'reads'} the page`}>
                {waits === what ? 'waits' : what ? 'Write' : 'Read'}
              </button>
            ))}
            <button onClick={act((all) => all.prints(side))} disabled={!has || waits !== null || w!.over || busy} aria-label={`A program on ${name} prints what it has`}>
              Print
            </button>
            {side > 0 && (
              <button className="card__off" onClick={act((all) => all.loses(side), false)} disabled={!w || w.over} aria-label={`Switch ${name} off`}>
                Off
              </button>
            )}
          </>
        ) : (
          <button onClick={act((all) => all.joins(side), false)} disabled={!w || w.over}>
            Another server
          </button>
        )}
      </div>
    </div>
  );
}

/** What is on its way between home and one other server. The first word can be let through. */
function Words({ far, way, world: w, act }: { far: number; way: 'to' | 'from'; world?: World; act: Act }) {
  const words: Word[] = w?.sides[far]![way] ?? [];
  return (
    <ul className="words" data-way={way} aria-label={way === 'to' ? `On their way to ${place(far)}` : `On their way from ${place(far)}`}>
      {words.slice(0, 2).map((one, i) => (
        <li key={one.id}>
          <button onClick={act((all) => all.through(far, way))} disabled={i > 0 || w?.over} title={i ? 'Words arrive in the order in which they were sent' : 'Let it through'}>
            {says(one)}
          </button>
        </li>
      ))}
      {words.length > 2 && <li className="words__more num">and {words.length - 2} more</li>}
    </ul>
  );
}
