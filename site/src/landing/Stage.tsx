import { type PointerEvent as Press, type ReactNode, useEffect, useRef, useState } from 'react';

import opening from '../data/opening.json';
import { Kill, type Shown } from '../kill/Kill';
import type { Games } from '../kill/games';
import { isLive, type Live } from '../kill/live';
import { type Head, Play } from '../kill/play';
import { many } from '../lib/build';
import { late } from '../lib/late';
import { ENDS, ramp, SERVERS } from '../machine/state';
import { held, kept } from '../proof/proofs';
import { Lit } from '../ui/Lit';
import { Plate } from '../ui/Plate';
import type { Acts } from './acts';
import { coloursOf } from './colours';
import { FlatStory } from './FlatStory';
import { headline } from './proof';
import './stage.css';

const cap = (word: string) => word[0]!.toUpperCase() + word.slice(1);

const CHAPTERS: { title: string[]; words: ReactNode; happened?: ReactNode }[] = [
  { title: ['One lamp is', 'one processor.'], words: 'Where it glows, the processor runs. In every other server a stand-in sleeps in its place, and is woken if it is called.' },
  { title: ['Four servers.', 'One computer.'], words: 'Each of them has all of it: one memory and eight processors. One Linux runs over the four, and its programs are told of nothing. The lowest server is its home: its disks and its network are there.' },
  { title: ['One memory,', 'page by page.'], words: 'One server may write a page, or any number may read it. Home puts all that ask in a line, and tells the others to let go of a page before it lets one write it.' },
  { title: ['Home is told first.', 'Then the world.'], words: 'Before anybody sees what a borrowed server did, it sends one message home: where each of its processors was, and every page they wrote. We call it a lot. Until home has all of it nobody outside is answered, and the needle falls.' },
  {
    title: ['So that server', 'may go.'],
    words: 'Its processors go on at home, from the last lot. What they did since then is done once more, and nobody had seen it.',
    happened: headline && (
      <>
        {cap(headline.what)} {headline.came} <a href="#hours">See all of them</a>
      </>
    ),
  },
  {
    title: ['And if it is', 'the home?'],
    words: (
      <>
        With <code>vx machine keep --hold</code> another server writes down what the machine is at, before anybody hears what it says. When the home dies, the machine goes on there in the middle of what it did, and whoever was connected to it still is.
      </>
    ),
    happened: held?.[0] ? (
      <>
        {cap(many(held[0].rounds.length))} homes were taken away for good, with {many(held[0].open)} connections open to the machine: {held[0].went === held[0].open ? 'all' : many(held[0].went)} of them went on, and the last client was answered again after {held[0].after} s at the middle. <a href="#home-dies">See it</a>
      </>
    ) : (
      kept && (
        <>
          {cap(many(kept.homes))} homes were taken away for good while the machine was counting primes. {cap(many(kept.right))} times the count came out right.
        </>
      )
    ),
  },
];

/** How far down the window the head of a chapter is as its words have stood still for half of their time: as in stage.css. */
const READ = { wide: -0.02, narrow: 0.24 };

/** How far the story is: chapter n is read when its head is at a certain height. `by`: how far each is past that, in pixels; the first is the table. */
export function chapterAt(by: number[], high: number) {
  let n = 0;
  while (n + 1 < by.length && by[n + 1]! >= 0) n++;
  const next = by[n + 1];
  // The words of the last one stand still while it goes on.
  return next === undefined ? n + Math.min(ENDS, by[n]! / high) : Math.max(0, n + by[n]! / (by[n]! - next));
}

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
  const isShown = shown === 'live';
  // The machine itself, if it is there; and whether it is played now, and not the recording.
  const [live, setLive] = useState<Live | null>(null);
  const [isNow, setIsNow] = useState(false);
  const [from, setFrom] = useState<string | null>(null);
  const source = isNow && live ? live : play;
  const sources = useRef({ source, flat: true });
  sources.current = { source, flat: !isShown };

  // The games, and time: it goes by only while the table is seen.
  useEffect(() => {
    const quiet = matchMedia('(prefers-reduced-motion: reduce)').matches;
    play.waits = quiet;
    // A link may begin later in the game: /?at=19 is its last thought.
    const at = Number(new URLSearchParams(location.search).get('at')) || undefined;
    void late(() => import('../data/games.json')).then((all) => play.has(all.default as unknown as Games, at), () => {});
    let [raf, before] = [0, 0];
    const goes = (now: number) => {
      raf = requestAnimationFrame(goes);
      // A tab that was away does not leap on; a slow screen leaves pictures out, and no time.
      const dt = Math.min(0.5, (now - before) / 1000);
      before = now;
      if (scrollY < innerHeight * 0.55 && !document.hidden) sources.current.source.goes(dt);
    };
    raf = requestAnimationFrame(goes);
    // One question to the real servers, where the page was published with a way to them. Nothing is said of them if it is not answered well.
    let gone = false;
    if (import.meta.env.DEV || import.meta.env.VITE_LIVE) void isLive().then((one) => gone || setLive(one));
    return () => {
      gone = true;
      cancelAnimationFrame(raf);
    };
  }, [play]);
  useEffect(() => {
    if (show.current) show.current.source = source;
    return show.current?.quietly(source);
  }, [source, shown]);

  // Where one is in the story. It is known before there is a scene, and the flat drawing goes by it as well.
  const where = useRef(0);
  const [at, setAt] = useState(0);
  useEffect(() => {
    const all = host.current!;
    const chapters = [...all.querySelectorAll<HTMLElement>('.chapter')];
    const leaves = [...all.querySelectorAll<HTMLElement>('.chapter > div')];
    const does = all.querySelector<HTMLElement>('.kill__do')!;
    // Where the words stand still: as low as they may and still be whole, whatever their length is.
    let stands: number[] = [];
    const sets = () => {
      stands = leaves.map((one) => {
        const at = Math.min(0.61, 1 - (one.firstElementChild!.clientHeight + 16) / innerHeight);
        one.style.setProperty('--stands', `${(at * 100).toFixed(1)}vh`);
        return at;
      });
      look();
    };
    const look = () => {
      // On a phone the words stand under the picture, and are gone before they would go over it.
      const narrow = innerWidth < 1000;
      leaves.forEach((one, i) => (one.style.opacity = narrow ? ramp(one.getBoundingClientRect().top / innerHeight, stands[i]! - 0.16, stands[i]! - 0.03).toFixed(2) : ''));
      does.style.opacity = narrow ? (1 - ramp(scrollY / innerHeight, 0.3, 0.52)).toFixed(2) : '';
      where.current = chapterAt(
        [-all.getBoundingClientRect().top, ...chapters.map((one) => innerHeight * (narrow ? READ.narrow : READ.wide) - one.getBoundingClientRect().top)],
        innerHeight,
      );
      if (show.current) show.current.words = stands[Math.min(stands.length, Math.max(1, Math.round(where.current))) - 1] ?? 0.61;
      if (sources.current.flat) setAt(Math.round(where.current * 50) / 50);
    };
    sets();
    void document.fonts.ready.then(sets);
    addEventListener('scroll', look, { passive: true });
    addEventListener('resize', sets);
    return () => {
      removeEventListener('scroll', look);
      removeEventListener('resize', sets);
    };
  }, []);

  const to = from && live ? live.said().can.filter((move) => move.startsWith(from)).map((move) => move.slice(2, 4)) : [];
  const press = (square: string | null) => {
    if (!live) return;
    if (from && square && to.includes(square)) {
      void live.moves(from, square);
      return setFrom(null);
    }
    setFrom(square && square !== from && live.said().can.some((move) => move.startsWith(square)) ? square : null);
  };
  const targets = to.join(' ');
  useEffect(() => show.current?.picks(from, targets ? targets.split(' ') : []), [from, targets]);

  useEffect(() => {
    let gone = false;
    const undo: (() => void)[] = [];
    const begin = async () => {
      try {
        if (new URLSearchParams(location.search).has('flat')) throw new Error('asked for');
        // Until it is here the flat drawing plays the same, and the scene takes over when it comes.
        const { Acts } = await late(
          () => import('./acts'),
          () => gone || setShown('flat'),
        );
        await document.fonts.load('20px "Jersey 25"', 'worker 0').catch(() => {});
        if (gone || !stage.current || !canvas.current || !host.current || !box.current) return;
        const quiet = matchMedia('(prefers-reduced-motion: reduce)').matches;
        const made = new Acts(stage.current, canvas.current, coloursOf(host.current), quiet, words.current!.getContext('2d'), sources.current.source);
        show.current = made;
        // For the walks of try/, which press where a piece is.
        if (import.meta.env.DEV) Object.assign(window, { __at: (square: string) => made.machine.placeOf(square), __show: made });
        for (const name of ['page', 'lot', 'point'] as const) made.tag(name, tags.current[name]!);
        // The page keeps a place for the computer; the scene is laid into it, and the buttons of the page onto its buttons.
        let laid = 0;
        const lays = () => {
          laid++;
          const [all, of] = [host.current!.getBoundingClientRect(), box.current!.getBoundingClientRect()];
          made.stand(of.left - all.left, of.top - all.top, of.width);
        };
        // Measured only when something has moved, and written only when it is another than before.
        let [measured, dx, dy, wide, high] = ['', 0, 0, 0, 0];
        const wrote: string[] = [];
        made.button = (row, x, y, there) => {
          const one = caps.current[row];
          if (!one) return;
          const now = `${scrollY} ${laid}`;
          if (now !== measured) {
            const [near, all] = [stage.current!.getBoundingClientRect(), box.current!.getBoundingClientRect()];
            [measured, dx, dy, wide, high] = [now, near.left - all.left, near.top - all.top, all.width, all.height];
          }
          const place = `translate(-50%, -50%) translate(${(dx + x - (parseFloat(one.style.left) * wide) / 100).toFixed(1)}px, ${(dy + y - (parseFloat(one.style.top) * high) / 100).toFixed(1)}px)`;
          const all = `${place} ${there.toFixed(2)}`;
          if (wrote[row] === all) return;
          wrote[row] = all;
          one.style.transform = place;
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
        const scroll = () => made.scroll(where.current);
        scroll();
        addEventListener('scroll', scroll, { passive: true });
        const move = (event: PointerEvent) => {
          if (event.pointerType === 'mouse' && made.isSeen) made.machine.leansTo((event.clientX / innerWidth) * 2 - 1, (event.clientY / innerHeight) * 2 - 1);
        };
        addEventListener('pointermove', move, { passive: true });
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
        <canvas ref={canvas} className={isShown ? 'is-live' : ''} />
        <canvas ref={words} className={`acts__words${isShown ? ' is-live' : ''}`} />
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
        {!isShown && (
          <div className="acts__flat" style={{ opacity: ramp(at, 0.3, 0.7) }}>
            <FlatStory at={at} />
          </div>
        )}
        <span className="acts__drawn" style={isShown ? undefined : { opacity: ramp(at, 0.3, 0.7) }}>What moves here is a drawing</span>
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
          if (isNow && live) {
            const can = live.said().can.map((move) => move.slice(0, 2));
            const square = show.current.machine.squareNear(x, y, from ? [...to, ...can] : can);
            if (square || from) return press(square);
          }
          const server = show.current.pressedAt(x, y);
          if (server > 0 && server < SERVERS) source.pull(server);
        }}
        onPointerLeave={() => show.current?.leave()}
        onPointerCancel={() => show.current?.leave()}
      >
        <Kill
          play={play}
          live={live}
          isNow={isNow}
          turns={(now) => {
            setFrom(null);
            setIsNow(now);
            scrollTo({ top: 0, behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'instant' : 'smooth' });
            if (now && !live?.told().there) void live?.begins();
          }}
          picks={{ from, to, press }}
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
                </div>
              </li>
            ))}
          </ol>
        </section>
      </div>
    </div>
  );
}
