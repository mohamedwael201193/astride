import { createContext, type ReactNode, useContext, useEffect, useState } from 'react';

import json from '../data/faults.json';
import { useSeen, useStill } from '../lib/use';
import { type State, Flat, flat, rowsOf } from '../machine/Flat';
import { HOME, name, SERVERS, Toy } from '../machine/state';
import { click, ping } from '../sound/pings';
import './figures.css';

const Figure = ({ says, children, drawn }: { says: ReactNode; children: ReactNode; drawn: ReactNode }) => (
  <figure className="figure frame">
    <div className="figure__drawn">{drawn}</div>
    <figcaption>
      <p role="status">{says}</p>
      <div className="figure__do">{children}</div>
    </figcaption>
  </figure>
);

/** Whether a figure goes through its steps by itself until it is touched: where it is looked at, and not where it is read beside. */
export const Plays = createContext(false);

/** Steps that one goes through forwards and back. */
function Steps({ steps, draw }: { steps: string[]; draw: (step: number) => ReactNode }) {
  const [at, setAt] = useState(0);
  const [touched, setTouched] = useState(false);
  const [box, seen] = useSeen<HTMLDivElement>('-25% 0px');
  const still = useStill();
  const plays = useContext(Plays) && seen && !touched && !still;
  useEffect(() => {
    if (!plays) return;
    const next = setTimeout(() => setAt((at + 1) % steps.length), at ? 3600 : 2200);
    return () => clearTimeout(next);
  }, [plays, at, steps.length]);
  const go = (to: number) => {
    setTouched(true);
    setAt(to);
    ping(to * 2, 0.7);
  };
  return (
    <div ref={box}>
    <Figure drawn={draw(at)} says={steps[at]}>
      <button className="btn btn--line btn--sm" disabled={!at} onClick={() => go(at - 1)}>
        Back
      </button>
      <button className="btn btn--sm" onClick={() => go((at + 1) % steps.length)}>
        {at === steps.length - 1 ? 'Again' : 'Next'}
      </button>
      <span className="figure__at">
        {at + 1} of {steps.length}
      </span>
    </Figure>
    </div>
  );
}

function Bench() {
  const [toy] = useState(() => new Toy());
  const [, look] = useState(0);
  const press = (server: number) => {
    if (toy.gone || !toy.on[server]) toy.back(server);
    else toy.cut(server);
    if (!toy.gone && server === HOME) [0, 1, 2, 3].forEach((one) => toy.back(one));
    click(!toy.on[server]);
    look((n) => n + 1);
  };
  const off = toy.on.flatMap((on, server) => (on ? [] : [server]));
  return (
    <Figure
      drawn={<Flat of={rowsOf((cpu) => toy.runs(cpu))} dark={off} says="A drawing: eight processors of one machine over four servers" />}
      says={toy.gone ? 'That was its home. The machine is gone.' : off.length ? `Processors ${off.flatMap((one) => [one * 2, one * 2 + 1]).join(', ')} go on at home.` : 'Every server has all eight. The one that glows is the one that runs. Switch one off.'}
    >
      {Array.from({ length: SERVERS }, (_, server) => (
        <button key={server} className="switch" aria-pressed={toy.on[server]} data-home={!server || undefined} onClick={() => press(server)}>
          <i aria-hidden />
          {name(server)}
        </button>
      ))}
    </Figure>
  );
}

const PAGE = [
  'worker-1 wrote the page last, and it alone has it.',
  'A program on worker-3 wants to read it. It asks home, and waits.',
  'Home asks worker-1. It may go on reading, but no longer write, and sends what is in the page.',
  'Home, worker-1 and worker-3 may all read now. Nobody may write.',
  'worker-2 wants to write. Home tells worker-1 and worker-3 to let go of their copies. It does not wait for an answer.',
  'worker-2 may write now. Whatever else the others hear from home comes behind the word that their copies are old, so no program can tell.',
];
/** What each server may do with the page at each step: 0 nothing, 1 read, 2 write; and who waits. */
const MAY: [number[], number][] = [
  [[0, 2, 0, 0], -1],
  [[0, 2, 0, 0], 3],
  [[1, 1, 0, 0], 3],
  [[1, 1, 0, 1], -1],
  [[0, 1, 0, 1], 2],
  [[0, 0, 2, 0], -1],
];
const Page = () => (
  <Steps
    steps={PAGE}
    draw={(step) => {
      const [may, waits] = MAY[step]!;
      return (
        <div className="pages" role="img" aria-label={PAGE[step]}>
          {may.map((what, server) => (
            <div key={server} data-may={what} data-waits={waits === server || undefined} data-home={!server || undefined}>
              <b>{name(server)}</b>
              <i aria-hidden />
              <span>{waits === server ? 'waits' : ['has nothing', 'may read', 'may write'][what]}</span>
            </div>
          ))}
        </div>
      );
    }}
  />
);

const LOT = [
  'worker-1 computes, and writes pages. Nobody has seen anything of it yet.',
  'It has something to show. Its two processors are held.',
  'A lot goes home: where each processor was, and every page it wrote since the last one.',
  'Home has all of it. Now, and not before, the world is answered.',
  'worker-1 is gone, and with it what it did since. Nobody had seen that.',
  'Home goes on from the lot. What was done since is done once more.',
];
const Lot = () => (
  <Steps
    steps={LOT}
    draw={(step) => {
      const far: State = step === 1 || step === 2 ? 'held' : 'runs';
      const home: State = step > 4 ? 'runs' : step > 2 ? 'told' : 'sleeps';
      const of: State[][] = [
        ['runs', 'runs', home, home],
        ['sleeps', 'sleeps', far, far],
      ];
      const x = flat.wide(4);
      return (
        <Flat of={of} dark={step > 3 ? [1] : []} cpus={4} says={LOT[step]!} className="flat--lot">
          <g className="crate" style={{ transform: `translate(${x - 74}px, ${step < 2 ? 22 : step === 2 ? 72 : 112}px)`, opacity: step === 2 ? 1 : 0 }}>
            <path d="M0 0h58v26h-58z" />
            <text x="29" y="19">
              the lot
            </text>
          </g>
          <g className="answer" style={{ opacity: step === 3 || step === 5 ? 1 : 0.12 }}>
            <path d={`M${x} 172h26m-9 -7l9 7l-9 7`} />
          </g>
        </Flat>
      );
    }}
  />
);

const KEEP = [
  'The machine runs on three servers. worker-0 is its home.',
  'Every few seconds a point of all of it goes into the pool: every processor, and all of its memory.',
  'The home dies, and the machine with it. The point is still in the pool.',
  'worker-1 takes the newest point, and the machine goes on from it, in the middle of what it did.',
  'Then it is lent processors again. What was done since the point is done once more.',
];
/** Which valves are lit at each step, on three servers of two processors. */
const KEPT: [number, number][][] = [
  [[0, 0], [0, 1], [1, 2], [1, 3], [2, 4], [2, 5]],
  [[0, 0], [0, 1], [1, 2], [1, 3], [2, 4], [2, 5]],
  [],
  [[1, 0], [1, 1], [1, 2], [1, 3], [1, 4], [1, 5]],
  [[1, 0], [1, 1], [1, 2], [1, 3], [2, 4], [2, 5]],
];
const Keep = () => (
  <Steps
    steps={KEEP}
    draw={(step) => {
      const of = Array.from({ length: 3 }, (_, server) => Array.from({ length: 6 }, (_, cpu): State => (KEPT[step]!.some(([on, one]) => on === server && one === cpu) ? 'runs' : 'sleeps')));
      const x = flat.wide(6);
      return (
        <Flat of={of} dark={step > 1 ? [0] : []} home={step > 2 ? 1 : 0} cpus={6} names={['worker-0', 'worker-1', 'worker-2']} says={KEEP[step]!}>
          <g className="crate crate--point" style={{ transform: `translate(${x - 84}px, ${[246, 246, 246, 152, 246][step]}px)`, opacity: step ? 1 : 0 }}>
            <path d="M0 0h72v26h-72z" />
            <text x="36" y="19">
              a point
            </text>
          </g>
          <text className="crate__pool" x={x - 48} y="292" style={{ opacity: step && step !== 3 ? 1 : 0 }}>
            in the pool
          </text>
        </Flat>
      );
    }}
  />
);

const KINDS = [
  ['It computes in its own memory', 'It goes away and stays there. Its memory goes ahead of it.', true],
  ['It keeps the kernel busy', 'It stays at home. All that it touches is shared by every processor.', false],
  ['It writes what the others write', 'It is tried, and had home: the page goes to and fro, and home sees that nothing is gained.', false],
] as const;
function Threads() {
  const [at, setAt] = useState(0);
  const away = KINDS[at]![2];
  const of: State[][] = [
    ['runs', away ? 'sleeps' : 'runs'],
    ['sleeps', away ? 'runs' : 'sleeps'],
  ];
  return (
    <Figure drawn={<Flat of={of} cpus={2} says={KINDS[at]![1]} className="flat--small" />} says={KINDS[at]![1]}>
      {KINDS.map(([kind], i) => (
        <button key={kind} className="btn btn--line btn--sm" aria-pressed={i === at} onClick={() => (setAt(i), ping(i * 3, 0.7))}>
          {kind}
        </button>
      ))}
    </Figure>
  );
}

function Tables() {
  const [guarded, setGuarded] = useState(true);
  const [inside, setInside] = useState(true);
  const second = guarded && inside;
  return (
    <Figure
      says={!guarded ? 'One top table. The processor walks it in the program and in the kernel.' : inside ? 'In the program the processor walks the second top. Nearly nothing of the kernel is in it.' : 'In the kernel it walks the first top, in which everything is.'}
      drawn={
        <svg className="tables" viewBox="0 0 420 190" role="img" aria-label={guarded ? 'Two top tables, of which the processor walks one at a time' : 'One top table'}>
          <path className="tables__way" data-on={!second || undefined} d="M84 122V96H150" />
          {guarded && <path className="tables__way" data-on={second || undefined} d="M84 122V52H262V60" />}
          <g transform="translate(48 124)">
            <path className="tables__box" d="M0 0h72v44h-72z" />
            <text x="36" y="28">
              cpu
            </text>
          </g>
          {([['first top', 150, !second, 8], ...(guarded ? [['second top', 262, second, 2] as const] : [])] as [string, number, boolean, number][]).map(([title, x, on, kernel]) => (
            <g key={title} transform={`translate(${x} 60)`} data-on={on || undefined} className="tables__top">
              <path className="tables__box" d="M0 0h92v72h-92z" />
              {Array.from({ length: 16 }, (_, i) => (
                <path key={i} className={i < 8 ? 'tables__mine' : i - 8 < kernel ? 'tables__kernel' : 'tables__none'} d={`M${8 + (i % 4) * 20} ${8 + (i >> 2) * 15}h14v9h-14z`} />
              ))}
              <text x="46" y="94">
                {title}
              </text>
            </g>
          ))}
        </svg>
      }
    >
      <button className="btn btn--line btn--sm" aria-pressed={guarded} onClick={() => setGuarded(!guarded)}>
        {guarded ? 'Without the guard' : 'With the guard'}
      </button>
      {guarded && (
        <button className="btn btn--sm" onClick={() => (setInside(!inside), ping(inside ? 2 : 6, 0.7))}>
          {inside ? 'Enter the kernel' : 'Back to the program'}
        </button>
      )}
    </Figure>
  );
}

type Part = { title: string; rows: string[][]; head: string[]; list: string[]; words: string };
/** The words of FAULTS.md are Markdown of the plainest kind: code and nothing else. */
const words = (text: string) => text.split(/(`[^`]+`)/).map((part, i) => (part.startsWith('`') ? <code key={i}>{part.slice(1, -1)}</code> : part));
function Faults() {
  const parts = json as Part[] | null;
  if (!parts) return null;
  return (
    <>
      {parts
        // What is a limit and no fault has its place in the repository.
        .filter((part) => part.rows.length || part.list.length)
        .map((part) => (
          <section key={part.title} className="faults">
            <h2 id={part.title.toLowerCase().replace(/[^a-z0-9]+/g, '-')}>{part.title}</h2>
            {part.rows.map((row, i) => (
              <details key={i} open={!i && row.length > 2}>
                <summary>{words(row[0]!)}</summary>
                {row.length > 2 && <p>{words(row[1]!)}</p>}
                <p className="faults__by">
                  <span>Repaired in</span> {words(row.at(-1)!)}
                </p>
              </details>
            ))}
            {part.list.length > 0 && (
              <ul>
                {part.list.map((one) => (
                  <li key={one}>{words(one.replace(/\n\s*/g, ' '))}</li>
                ))}
              </ul>
            )}
          </section>
        ))}
    </>
  );
}

export const FIGURES: Record<string, () => ReactNode> = { bench: Bench, page: Page, lot: Lot, keep: Keep, threads: Threads, tables: Tables, faults: Faults };
