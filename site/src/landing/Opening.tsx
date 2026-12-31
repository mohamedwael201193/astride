import { useEffect, useRef, useState } from 'react';

import { Flat, rowsOf } from '../machine/Flat';
import type { Said, Show } from '../machine/show';
import { HOME, lenderOf, name } from '../machine/state';
import { useStill } from '../lib/use';
import { headline } from './proof';
import './opening.css';

const CHAPTERS: [title: string, words: string][] = [
  ['Every processor is on every server. It runs on one.', 'Each of the four servers holds all of the machine: its memory, and eight processors. Where a processor does not run, a stand-in sleeps in its place. The one that glows is the one that runs.'],
  ['One memory, page by page.', 'One server may write a page, or any number may read it. Home puts all that ask in a line, and before it lets one write, it has heard from each of the others that they let go.'],
  ['Home is told first. Then the world.', 'Before anybody sees what a borrowed server did, that server holds its processors and sends home a lot: where each of them was, and every page written since the last one. Home takes it whole, or not at all.'],
  ['So that server may go.', 'Its processors go on at home, from the last lot. What they did since then is done once more, and nobody had seen it. For this, home needs room for all of the memory.'],
  ['And the home can be left.', 'While the machine runs, its home moves to a server that has room. Then the old one may go dark as well. If home dies first, the machine dies with it.'],
];
const COLOURS = ['night', 'lit', 'home', 'lender', 'ink'] as const;

export function Opening() {
  const host = useRef<HTMLDivElement>(null);
  const stage = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const page = useRef<HTMLSpanElement>(null);
  const lot = useRef<HTMLSpanElement>(null);
  const show = useRef<Show>();
  const [live, setLive] = useState(false);
  const [now, setNow] = useState<Said>({ lost: null, gone: false, coming: false, losses: 0, next: 2 });
  const [hover, setHover] = useState(-1);
  const still = useStill();

  useEffect(() => {
    let gone = false;
    const undo: (() => void)[] = [];
    const begin = async () => {
      try {
        const { Show } = await import('../machine/show');
        await document.fonts.load('700 40px "Familjen Grotesk Variable"');
        if (gone || !stage.current || !canvas.current || !host.current) return;
        const style = getComputedStyle(host.current);
        const token = (of: string) => style.getPropertyValue(`--${of}`).trim();
        const colours = { ...Object.fromEntries(COLOURS.map((of) => [of, token(of)])), hot: token('lit-hot'), text: token('night-text'), face: '"Familjen Grotesk Variable"' } as never;
        const made = new Show(stage.current, canvas.current, colours, matchMedia('(prefers-reduced-motion: reduce)').matches, setNow);
        show.current = made;
        made.tag('page', page.current);
        made.tag('lot', lot.current);
        made.resize();
        const size = new ResizeObserver(() => made.resize());
        size.observe(stage.current);
        const seen = new IntersectionObserver(([one]) => made.watch(!!one?.isIntersecting));
        seen.observe(stage.current);
        const scroll = () => {
          // Chapter n is read when its middle is in the middle of the window.
          const chapters = host.current!.querySelectorAll<HTMLElement>('.chapter');
          const middle = innerHeight / 2;
          const at = [middle - host.current!.getBoundingClientRect().top - middle, ...[...chapters].map((one) => middle - (one.getBoundingClientRect().top + one.offsetHeight / 2))];
          let n = 0;
          while (n + 1 < at.length && at[n + 1]! >= 0) n++;
          const next = at[n + 1];
          made.scroll(next === undefined ? n + Math.min(0.6, at[n]! / innerHeight) : n + at[n]! / (at[n]! - next));
        };
        scroll();
        addEventListener('scroll', scroll, { passive: true });
        const move = (event: PointerEvent) => {
          if (event.pointerType !== 'mouse' || !made.isSeen) return;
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

  // Without the scene the drawing plays the same event.
  const flat = useRef<{ cut: (server: number) => void; mends: () => void }>();
  flat.current = {
    cut: (server) => setNow({ lost: server, gone: server === HOME, coming: false, losses: now.losses + 1, next: 2 }),
    mends: () => setNow({ ...now, lost: null, gone: false }),
  };
  const act = () => show.current ?? flat.current!;
  const under = (event: React.PointerEvent | React.MouseEvent) => {
    const box = canvas.current!.getBoundingClientRect();
    return show.current?.machine.under((event.clientX - box.left) / box.width, (event.clientY - box.top) / box.height) ?? -1;
  };
  const { lost, gone } = now;
  const status = gone
    ? 'That was its home. The machine is gone, with every program in it.'
    : lost === null
      ? hover === HOME
        ? 'This one is its home, the one that has to live.'
        : 'Processors 0 to 7, two on each server.'
      : `${name(lost)} is dark. Processors ${lost * 2} and ${lost * 2 + 1} go on at home.`;
  const runs = (cpu: number) => (gone ? null : lost === lenderOf(cpu) ? HOME : lenderOf(cpu));

  return (
    <div className="opening" data-ground="night" ref={host}>
      <div className="opening__stage" ref={stage}>
        <div className={`opening__flat${live ? ' is-gone' : ''}`} aria-hidden={live}>
          <Flat of={rowsOf(runs)} dark={lost === null ? [] : [lost]} says={status} />
        </div>
        <canvas
          ref={canvas}
          className={live ? 'is-live' : ''}
          data-points={hover >= 0 || undefined}
          role="img"
          aria-label={`Four servers in a frame, with eight glass valves on each. ${status}`}
          onPointerMove={(event) => {
            const row = event.pointerType === 'mouse' && scrollY < innerHeight * 0.4 ? under(event) : -1;
            if (row === hover) return;
            setHover(row);
            if (show.current) show.current.machine.hover = row;
          }}
          onPointerLeave={() => {
            setHover(-1);
            if (show.current) show.current.machine.hover = -1;
          }}
          onClick={(event) => (lost === null ? act().cut(under(event)) : act().mends())}
        />
        <span className="opening__tag" ref={page} aria-hidden>
          one page
        </span>
        <span className="opening__tag" ref={lot} aria-hidden>
          the lot
        </span>
      </div>

      <section className="hero wrap" id="top" aria-labelledby="hero-title">
        <div className="hero__words">
          <h1 id="hero-title">
            Four servers.
            <br />
            One way to die.
          </h1>
          <p>One running Linux machine, spread over all four. Any server that it borrows can vanish, and every program in it goes on. Only its home has to live.</p>
          <div className="hero__do">
            <button className="btn" onClick={() => (lost === null ? act().cut(now.next) : act().mends())}>
              {lost === null ? `Switch off ${name(now.next)}` : gone ? 'Give its home power again' : `Switch ${name(lost)} on again`}
            </button>
            <a className="btn btn--line" href="#run">
              See a real run
            </a>
          </div>
          <p className="hero__says" role="status">
            {status}
          </p>
        </div>
        {headline && (
          <p className="hero__proof">
            <a className="link" href="#losses">
              {headline.what}
            </a>{' '}
            {headline.came}
          </p>
        )}
      </section>

      <section className="story" id="how" aria-label="How it works">
        <ol className="wrap">
          {CHAPTERS.map(([title, words]) => (
            <li className="chapter" key={title}>
              <div>
                <h2>{title}</h2>
                <p>{words}</p>
              </div>
            </li>
          ))}
        </ol>
        <p className="wrap story__more">
          <a className="btn btn--line" href="/docs/idea">
            Read how it is done
          </a>
        </p>
      </section>
      {still && <span hidden data-still />}
    </div>
  );
}

