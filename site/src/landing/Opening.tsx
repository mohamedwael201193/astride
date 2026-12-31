import { type PointerEvent as Press, useEffect, useRef, useState } from 'react';

import { Flat, rowsOf } from '../machine/Flat';
import type { Said, Show } from '../machine/show';
import { HOME, lenderOf, name, SERVERS, Toy } from '../machine/state';
import { Lit } from '../ui/Lit';
import { Race } from '../proof/Race';
import { headline } from './proof';
import './opening.css';

const CHAPTERS: [title: string, words: string][] = [
  ['Every processor is on every server. It runs on one.', 'Each of the four servers holds all of the machine: its memory, and eight processors. Where a processor does not run, a stand-in sleeps in its place. The one that glows is the one that runs.'],
  ['One memory, page by page.', 'One server may write a page, or any number may read it. Home puts all that ask in a line, and before it lets one write, it has heard from each of the others that they let go.'],
  ['Home is told first. Then the world.', 'Before anybody sees what a borrowed server did, that server holds its processors and sends home a lot: where each of them was, and every page written since the last one. Home takes it whole, or not at all.'],
  ['So that server may go.', 'Its processors go on at home, from the last lot. What they did since then is done once more, and nobody had seen it. For this, home has room for all of the memory.'],
  ['And the home can be left.', 'While the machine runs, its home moves to a server that has room. Then the old one may go dark as well.'],
];
const COLOURS = ['night', 'lit', 'home', 'lender', 'ink'] as const;
const NOTHING: Said = { off: [], gone: false, losses: 0, next: 2, storm: false, valve: -1, runs: null, row: -1 };
const list = (all: string[]) => (all.length > 1 ? `${all.slice(0, -1).join(', ')} and ${all.at(-1)}` : (all[0] ?? ''));

/** What a person would say of it at this moment. */
function tells({ off, gone, valve, runs, row, losses, storm }: Said) {
  if (gone) return 'That was its home. The machine is gone, with every program in it.';
  if (valve >= 0) {
    const [at, cpu] = [valve >> 3, valve & 7];
    return runs === at ? `Processor ${cpu} runs here, on ${name(at)}.` : `Processor ${cpu} sleeps here. It runs on ${name(runs ?? HOME)}.`;
  }
  if (storm) return `${losses} switched off so far. The machine runs.`;
  if (off.length) return `${list(off.map(name))} ${off.length > 1 ? 'are' : 'is'} dark. ${off.length === 3 ? 'All eight processors' : `Processors ${list(off.flatMap((one) => [`${one * 2}`, `${one * 2 + 1}`]))}`} go on at home.`;
  if (row === HOME) return 'This one is its home. If it dies, a machine that is kept goes on elsewhere, with its connections open.';
  if (row > 0) return `Press to switch ${name(row)} off.`;
  return losses ? 'All four are back. Another?' : 'Each glowing valve is a processor of one machine. Touch one, or turn it all with your hand.';
}

/** The hall of four servers: the head of the page, or what stands below it. */
export function Opening({ isFirst }: { isFirst: boolean }) {
  const host = useRef<HTMLDivElement>(null);
  const stage = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const words = useRef<HTMLCanvasElement>(null);
  const page = useRef<HTMLSpanElement>(null);
  const lot = useRef<HTMLSpanElement>(null);
  const show = useRef<Show>();
  const [live, setLive] = useState(false);
  const [now, setNow] = useState<Said>(NOTHING);
  const [glass, setGlass] = useState(false);
  useEffect(() => {
    if (show.current) show.current.glass = glass;
  }, [glass]);

  useEffect(() => {
    let gone = false;
    const undo: (() => void)[] = [];
    const begin = async () => {
      try {
        const { Show } = await import('../machine/show');
        await document.fonts.load('20px "Jersey 25"', 'worker 0');
        if (gone || !stage.current || !canvas.current || !host.current) return;
        const style = getComputedStyle(host.current);
        const token = (of: string) => style.getPropertyValue(`--${of}`).trim();
        const colours = { ...Object.fromEntries(COLOURS.map((of) => [of, token(of)])), hot: token('lit-hot'), text: token('night-text') } as never;
        const quiet = matchMedia('(prefers-reduced-motion: reduce)').matches;
        const made = new Show(stage.current, canvas.current, colours, quiet, setNow, words.current!.getContext('2d'));
        show.current = made;
        made.tag('page', page.current);
        made.tag('lot', lot.current);
        made.resize();
        const size = new ResizeObserver(() => made.resize());
        size.observe(stage.current);
        let there = false;
        let under = false;
        const seen = new IntersectionObserver(([one]) => {
          there = !!one?.isIntersecting;
          made.watch(there && !under);
        });
        seen.observe(stage.current);
        const scroll = () => {
          // Chapter n is read when its middle is in the middle of the window.
          const chapters = host.current!.querySelectorAll<HTMLElement>('.chapter');
          const middle = innerHeight / 2;
          // The count lies over the hall: while it covers all of it the hall rests, and the story begins where it ends.
          const over = host.current!.querySelector('.race')?.getBoundingClientRect();
          const covered = !!over && over.top <= 0 && over.bottom >= innerHeight;
          if (covered !== under) {
            under = covered;
            made.watch(there && !under);
          }
          const at = [over ? innerHeight - over.bottom : -host.current!.getBoundingClientRect().top, ...[...chapters].map((one) => middle - (one.getBoundingClientRect().top + one.offsetHeight / 2))];
          let n = 0;
          while (n + 1 < at.length && at[n + 1]! >= 0) n++;
          const next = at[n + 1];
          made.scroll(next === undefined ? n : Math.max(0, n + at[n]! / (at[n]! - next)));
        };
        scroll();
        addEventListener('scroll', scroll, { passive: true });
        const move = (event: PointerEvent) => {
          if (event.pointerType !== 'mouse' || !made.isSeen) return;
          made.machine.lens = quiet ? 0 : 130;
          made.machine.leansTo((event.clientX / innerWidth) * 2 - 1, (event.clientY / innerHeight) * 2 - 1);
        };
        addEventListener('pointermove', move, { passive: true });
        undo.push(() => size.disconnect(), () => seen.disconnect(), () => removeEventListener('scroll', scroll), () => removeEventListener('pointermove', move), () => made.close());
        setLive(true);
      } catch {
        // No WebGL: the flat drawing stays, and does the same.
      }
    };
    void begin();
    return () => {
      gone = true;
      undo.forEach((one) => one());
      show.current = undefined;
    };
  }, []);

  // Without the scene the flat drawing plays the same event.
  const toy = useRef(new Toy());
  const flat = (run: (toy: Toy) => void) => {
    const { current } = toy;
    run(current);
    setNow({ ...NOTHING, off: current.on.flatMap((on, i) => (on ? [] : [i])), gone: current.gone, losses: current.losses, next: current.next });
  };
  const cut = (server: number) => (show.current ? show.current.cut(server) : flat((one) => (one.on[server] ? one.cut(server) : one.back(server))));
  const mend = () => (show.current ? show.current.mends() : flat((one) => [0, 1, 2, 3].forEach((server) => one.back(server))));
  const place = (event: Press) => {
    const box = canvas.current!.getBoundingClientRect();
    return [event.clientX - box.left, event.clientY - box.top, event.pointerType === 'mouse'] as const;
  };
  const { off, gone, storm } = now;
  const status = tells(now);
  const runs = (cpu: number) => (gone ? null : off.includes(lenderOf(cpu)) ? HOME : lenderOf(cpu));

  return (
    <div className="opening" data-ground="night" ref={host}>
      <div className="opening__stage" ref={stage}>
        <div className={`opening__flat${live ? ' is-gone' : ''}`} aria-hidden={live}>
          <Flat of={rowsOf(runs)} dark={off} says={status} />
        </div>
        <canvas
          ref={canvas}
          className={live ? 'is-live' : ''}
          data-points={now.valve >= 0 || now.row >= 0 || undefined}
          role="img"
          aria-label={`Four servers in a frame, with eight glass valves on each. ${status}`}
          onPointerDown={(event) => {
            show.current?.down(...(place(event).slice(0, 2) as [number, number]));
            if (event.pointerType === 'mouse') event.currentTarget.setPointerCapture(event.pointerId);
          }}
          onPointerMove={(event) => show.current?.move(...place(event))}
          onPointerUp={(event) => {
            const [x, y] = place(event);
            const box = canvas.current!.getBoundingClientRect();
            if (show.current?.up()) cut(show.current.machine.under(x / box.width, y / box.height));
          }}
          onPointerLeave={() => show.current?.leave()}
          onPointerCancel={() => show.current?.leave()}
        />
        <canvas ref={words} className={`opening__words${live ? ' is-live' : ''}`} aria-hidden />
        <span className="opening__tag" ref={page} aria-hidden>
          one page
        </span>
        <span className="opening__tag" ref={lot} aria-hidden>
          the lot
        </span>
      </div>

      <section className="hero wrap" id={isFirst ? 'top' : 'hall'} aria-labelledby="hero-title">
        <Lit as={isFirst ? 'h1' : 'h2'} id="hero-title" lines={['Four servers.', 'One way to die.']} warm now={isFirst} />
        <div className="hero__foot">
          <div>
            <p className="hero__about">One running Linux machine, spread over all four. Any server that it borrows can vanish, and every program in it goes on. Kept with one command, it goes on if its home dies as well, with its connections open.</p>
            {headline && (
              <p className="hero__proof">
                <a className="link" href="#losses">
                  {headline.what}
                </a>{' '}
                {headline.came}
              </p>
            )}
          </div>
          <div className="hero__do">
            <div>
              <button className="btn btn--live" onClick={() => (off.length ? mend() : cut(now.next))}>
                {gone ? 'Give its home power' : off.length ? 'Power for all of them' : `Switch off ${name(now.next)}`}
              </button>
              <a className="btn btn--line" href="#play">
                Play with it
              </a>
            </div>
            <p className="hero__says" role="status">
              {status}
            </p>
          </div>
        </div>
      </section>

      <Race />

      <section className="story" id="how" aria-label="How it works">
        <ol className="wrap">
          {CHAPTERS.map(([title, words]) => (
            <li className="chapter" key={title}>
              <div>
                <Lit lines={title.split(/(?<=\.) /)} />
                <p>{words}</p>
              </div>
            </li>
          ))}
        </ol>
      </section>

      <section className="chapter chapter--play" id="play" aria-labelledby="play-title">
        <div className="wrap play">
          <Lit id="play-title" lines={['Now you.']} />
          <div className="play__do">
            <div role="group" aria-label="Power of each server">
              {Array.from({ length: SERVERS }, (_, server) => (
                <button key={server} className="switch" aria-pressed={!off.includes(server)} data-home={!server || undefined} onClick={() => cut(server)}>
                  <i aria-hidden />
                  {name(server)}
                  {!server && <small>home</small>}
                </button>
              ))}
            </div>
            {live && (
              <div role="group" aria-label="How it is shown" className="look">
                {(['Dots', 'Glass'] as const).map((look, i) => (
                  <button key={look} aria-pressed={glass === !!i} onClick={() => setGlass(!!i)}>
                    {look}
                  </button>
                ))}
              </div>
            )}
            {live && (
              <button className="btn btn--live" onClick={() => show.current?.storms(!storm)}>
                {storm ? 'Calm it' : 'Let it storm'}
              </button>
            )}
          </div>
          <p className="play__says">{status}</p>
        </div>
      </section>
    </div>
  );
}
