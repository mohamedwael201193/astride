import { type PointerEvent as Press, type ReactNode, useEffect, useRef, useState } from 'react';

import opening from '../data/opening.json';
import { Kill, type Shown } from '../kill/Kill';
import type { Games } from '../kill/games';
import { type Head, Play } from '../kill/play';
import { many } from '../lib/build';
import type { Colours } from '../machine/show';
import { ENDS, ramp, SERVERS } from '../machine/state';
import { kept } from '../proof/proofs';
import { Lit } from '../ui/Lit';
import { Plate } from '../ui/Plate';
import type { Acts } from './acts';
import { headline } from './proof';
import './stage.css';

const COLOURS = ['night', 'lit', 'home', 'lender', 'ink'] as const;
/** The colours of the page, for the scene. */
export function coloursOf(element: Element): Colours {
  const style = getComputedStyle(element);
  const token = (of: string) => style.getPropertyValue(`--${of}`).trim();
  return { ...Object.fromEntries(COLOURS.map((of) => [of, token(of)])), hot: token('lit-hot'), text: token('night-text') } as Colours;
}
const cap = (word: string) => word[0]!.toUpperCase() + word.slice(1);

const CHAPTERS: { title: string[]; words: ReactNode; happened?: ReactNode }[] = [
  { title: ['One lamp is', 'one processor.'], words: 'Where it glows, the processor runs. In every other server a stand-in sleeps in its place, and is woken if it is called.' },
  { title: ['Four servers.', 'One computer.'], words: 'Each of them has all of it: one memory and eight processors. One Linux runs over the four, and its programs are told of nothing.' },
  { title: ['One memory,', 'page by page.'], words: 'One server may write a page, or any number may read it. Home puts all that ask in a line, and lets one write when each of the others has said that it let go.' },
  { title: ['Home is told first.', 'Then the world.'], words: 'Before anybody sees what a borrowed server did, it sends home a lot: where each of its processors was, and every page they wrote. The needle waits until home has all of it.' },
  {
    title: ['So that server', 'may go.'],
    words: 'Its processors go on at home, from the last lot. What they did since then is done once more, and nobody had seen it.',
    happened: headline && (
      <>
        {cap(headline.what)} {headline.came} <a href="#losses">See all of them</a>
      </>
    ),
  },
  {
    title: ['And if it is', 'the home?'],
    words: (
      <>
        <code>vx machine keep</code> puts a point of the whole machine into the pool every few seconds. When the home dies, the machine goes on from there on another server, in the middle of what it did.
      </>
    ),
    happened: kept && (
      <>
        {cap(many(kept.homes))} homes were taken away for good while the machine was counting primes. {cap(many(kept.right))} times the count came out right.
      </>
    ),
  },
];

/** The hall: a game against the computer, and, as one scrolls, what it is that one plays against. One scene for all of it. */
export function Stage() {
  const [play] = useState(() => new Play(opening as unknown as Head));
  const host = useRef<HTMLDivElement>(null);
  const stage = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const words = useRef<HTMLCanvasElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const caps = useRef<(HTMLButtonElement | null)[]>([]);
  const tags = useRef<Record<string, HTMLSpanElement | null>>({});
  const show = useRef<Acts>();
  const [shown, setShown] = useState<Shown>('still');
  const live = shown === 'live';

  // The games, and time: it goes by only while the table is seen.
  useEffect(() => {
    const quiet = matchMedia('(prefers-reduced-motion: reduce)').matches;
    play.waits = quiet;
    // A link may begin later in the game: /?at=19 is its last thought.
    const at = Number(new URLSearchParams(location.search).get('at')) || undefined;
    void import('../data/games.json').then((all) => play.has(all.default as unknown as Games, at));
    let [raf, before] = [0, 0];
    const goes = (now: number) => {
      raf = requestAnimationFrame(goes);
      // A tab that was away does not leap on.
      const dt = Math.min(0.1, (now - before) / 1000);
      before = now;
      if (scrollY < innerHeight * 0.55) play.goes(dt);
    };
    raf = requestAnimationFrame(goes);
    return () => cancelAnimationFrame(raf);
  }, [play]);

  useEffect(() => {
    let gone = false;
    const undo: (() => void)[] = [];
    const begin = async () => {
      try {
        if (new URLSearchParams(location.search).has('flat')) throw new Error('asked for');
        const { Acts } = await import('./acts');
        await document.fonts.load('20px "Jersey 25"', 'worker 0');
        if (gone || !stage.current || !canvas.current || !host.current || !box.current) return;
        const quiet = matchMedia('(prefers-reduced-motion: reduce)').matches;
        const made = new Acts(stage.current, canvas.current, coloursOf(host.current), quiet, words.current!.getContext('2d'), play);
        show.current = made;
        for (const name of ['page', 'lot', 'point'] as const) made.tag(name, tags.current[name]!);
        // The page keeps a place for the computer; the scene is laid into it, and the buttons of the page onto its buttons.
        const lays = () => {
          const [all, of] = [host.current!.getBoundingClientRect(), box.current!.getBoundingClientRect()];
          made.stand(of.left - all.left, of.top - all.top, of.width);
        };
        made.button = (row, x, y, there) => {
          const one = caps.current[row];
          if (!one) return;
          const [near, all] = [stage.current!.getBoundingClientRect(), box.current!.getBoundingClientRect()];
          const unit = all.width / 100;
          one.style.transform = `translate(-50%, -50%) translate(${(near.left + x - all.left - parseFloat(one.style.left) * unit).toFixed(1)}px, ${(near.top + y - all.top - (parseFloat(one.style.top) * all.height) / 100).toFixed(1)}px)`;
          one.style.opacity = there.toFixed(2);
          one.style.pointerEvents = there > 0.6 ? '' : 'none';
        };
        const size = new ResizeObserver(() => {
          lays();
          made.resize();
        });
        size.observe(stage.current);
        size.observe(box.current);
        lays();
        made.resize();
        const seen = new IntersectionObserver(([one]) => made.watch(!!one?.isIntersecting));
        seen.observe(stage.current);
        const leaves = [...host.current.querySelectorAll<HTMLElement>('.chapter > div')];
        const does = host.current.querySelector<HTMLElement>('.kill__do')!;
        const scroll = () => {
          // On a phone the words stand under the picture, and are gone before they would go over it.
          const narrow = innerWidth < 1000;
          for (const one of leaves) one.style.opacity = narrow ? ramp(one.getBoundingClientRect().top / innerHeight, 0.33, 0.47).toFixed(2) : '';
          does.style.opacity = narrow ? (1 - ramp(scrollY / innerHeight, 0.3, 0.52)).toFixed(2) : '';
          // Chapter n is read when its middle is in the middle of the window.
          const middle = innerHeight / 2;
          const at = [-host.current!.getBoundingClientRect().top, ...[...host.current!.querySelectorAll<HTMLElement>('.chapter')].map((one) => middle - (one.getBoundingClientRect().top + Math.min(one.offsetHeight, innerHeight * 1.16) / 2))];
          let n = 0;
          while (n + 1 < at.length && at[n + 1]! >= 0) n++;
          const next = at[n + 1];
          // The words of the last one stand still while it goes on.
          made.scroll(next === undefined ? n + Math.min(ENDS, at[n]! / innerHeight) : Math.max(0, n + at[n]! / (at[n]! - next)));
        };
        scroll();
        addEventListener('scroll', scroll, { passive: true });
        const move = (event: PointerEvent) => {
          if (event.pointerType === 'mouse' && made.isSeen) made.machine.leansTo((event.clientX / innerWidth) * 2 - 1, (event.clientY / innerHeight) * 2 - 1);
        };
        addEventListener('pointermove', move, { passive: true });
        if (quiet) undo.push(play.hears(() => made.once()));
        undo.push(() => size.disconnect(), () => seen.disconnect(), () => removeEventListener('scroll', scroll), () => removeEventListener('pointermove', move), () => made.close());
        // Once a picture of it has been made.
        requestAnimationFrame(() => requestAnimationFrame(() => gone || setShown('live')));
      } catch (why) {
        if (import.meta.env.DEV) console.info('no scene:', why);
        setShown('flat');
      }
    };
    void begin();
    return () => {
      gone = true;
      undo.forEach((one) => one());
      show.current = undefined;
    };
  }, [play]);

  const place = (event: Press) => {
    const of = canvas.current!.getBoundingClientRect();
    return [event.clientX - of.left, event.clientY - of.top, event.pointerType === 'mouse'] as const;
  };
  return (
    <div className="acts" data-ground="night" data-shown={shown} ref={host}>
      <div className="acts__stage" ref={stage} aria-hidden>
        <canvas ref={canvas} className={live ? 'is-live' : ''} />
        <canvas ref={words} className={`acts__words${live ? ' is-live' : ''}`} />
        {(['page', 'lot', 'point'] as const).map((name) => (
          <span
            key={name}
            className="acts__tag"
            ref={(tag) => {
              tags.current[name] = tag;
            }}
          >
            {{ page: 'one page', lot: 'the lot', point: 'a point of all of it' }[name]}
          </span>
        ))}
        <span className="acts__drawn">What moves here is a drawing</span>
      </div>
      <div
        className="acts__front"
        onPointerDown={(event) => {
          if ((event.target as Element).closest('a, button, p, h1')) return;
          show.current?.down(...(place(event).slice(0, 2) as [number, number]));
        }}
        onPointerMove={(event) => show.current?.move(...place(event))}
        onPointerUp={(event) => {
          const [x, y] = place(event);
          if (!show.current?.up()) return;
          const server = show.current.pressedAt(x, y);
          if (server > 0 && server < SERVERS) play.pull(server);
        }}
        onPointerLeave={() => show.current?.leave()}
        onPointerCancel={() => show.current?.leave()}
      >
        <Kill
          play={play}
          shown={shown}
          box={box}
          caps={(row, one) => {
            caps.current[row] = one;
          }}
        />
        <section className="story" id="how" aria-label="How it works">
          <ol className="wrap">
            {CHAPTERS.map(({ title, words: what, happened }) => (
              <li className="chapter" key={title[0]}>
                <div>
                  <Lit lines={title} />
                  <p>{what}</p>
                  {happened && (
                    <div className="chapter__happened">
                      <Plate>This happened</Plate>
                      <p>{happened}</p>
                    </div>
                  )}
                </div>
              </li>
            ))}
          </ol>
        </section>
      </div>
    </div>
  );
}
