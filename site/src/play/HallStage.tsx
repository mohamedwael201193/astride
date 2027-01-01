import { type PointerEvent as Press, useEffect, useRef, useState } from 'react';

import { coloursOf } from '../landing/colours';
import { late } from '../lib/late';
import { Flat, rowsOf } from '../machine/Flat';
import { HOME, lenderOf, name, SERVERS, Toy } from '../machine/state';
import { Lit } from '../ui/Lit';
import type { Hall, Said } from './hall';
import './hall.css';

const NOTHING: Said = { off: [], gone: false, losses: 0, next: 2, storm: false, valve: -1, runs: null, row: -1 };
const list = (all: string[]) => (all.length > 1 ? `${all.slice(0, -1).join(', ')} and ${all.at(-1)}` : (all[0] ?? ''));

/** What a person would say of it at this moment. */
export function tells({ off, gone, valve, runs, row, losses, storm }: Said) {
  if (gone) return 'That was its home. The machine is gone, with every program in it. Kept by points, it would go on from the last one.';
  if (valve >= 0) {
    const [at, cpu] = [valve >> 3, valve & 7];
    return runs === at ? `Processor ${cpu} runs here, on ${name(at)}.` : `Processor ${cpu} sleeps here. It runs on ${name(runs ?? HOME)}.`;
  }
  if (storm) return `${losses} switched off so far. The machine runs.`;
  if (off.length) return `${list(off.map(name))} ${off.length > 1 ? 'are' : 'is'} dark. ${off.length === 3 ? 'All eight processors' : `Processors ${list(off.flatMap((one) => [`${one * 2}`, `${one * 2 + 1}`]))}`} go on at home.`;
  if (row === HOME) return 'This one is its home. If it dies, a machine that is kept goes on elsewhere, and any other is gone.';
  if (row > 0) return `Press to switch ${name(row)} off.`;
  return losses ? 'All four are back. Another?' : 'Each glowing valve is a processor of one machine. Touch one, or turn it all with your hand.';
}

/** The hall, and every server in it has a switch. */
export function HallStage() {
  const stage = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const words = useRef<HTMLCanvasElement>(null);
  const under = useRef<HTMLDivElement>(null);
  const hall = useRef<Hall>();
  const [live, setLive] = useState(false);
  const [now, setNow] = useState<Said>(NOTHING);
  // As it is, or as it is printed.
  const [glass, setGlass] = useState(true);
  useEffect(() => {
    if (hall.current) hall.current.glass = glass;
  }, [glass, live]);

  useEffect(() => {
    let gone = false;
    const undo: (() => void)[] = [];
    const begin = async () => {
      try {
        const { Hall } = await late(() => import('./hall'));
        await document.fonts.load('20px "Jersey 25"', 'worker 0').catch(() => {});
        if (gone || !stage.current || !canvas.current) return;
        const quiet = matchMedia('(prefers-reduced-motion: reduce)').matches;
        const made = new Hall(stage.current, canvas.current, coloursOf(stage.current), quiet, words.current!.getContext('2d'), setNow);
        hall.current = made;
        const lays = () => {
          made.written = under.current?.offsetHeight ?? 200;
          made.resize();
        };
        const size = new ResizeObserver(lays);
        size.observe(stage.current);
        size.observe(under.current!);
        lays();
        const seen = new IntersectionObserver(([one]) => made.watch(!!one?.isIntersecting));
        seen.observe(stage.current);
        const move = (event: PointerEvent) => {
          if (event.pointerType !== 'mouse' || !made.isSeen) return;
          made.machine.lens = quiet ? 0 : 130;
          made.machine.leansTo((event.clientX / innerWidth) * 2 - 1, (event.clientY / innerHeight) * 2 - 1);
        };
        addEventListener('pointermove', move, { passive: true });
        undo.push(() => size.disconnect(), () => seen.disconnect(), () => removeEventListener('pointermove', move), () => made.close());
        setLive(true);
      } catch {
        // No WebGL: the flat drawing stays, and does the same.
      }
    };
    void begin();
    return () => {
      gone = true;
      undo.forEach((one) => one());
      hall.current = undefined;
    };
  }, []);

  // Without the scene the flat drawing plays the same.
  const toy = useRef(new Toy());
  const flat = (run: (toy: Toy) => void) => {
    const { current } = toy;
    run(current);
    setNow({ ...NOTHING, off: current.on.flatMap((on, i) => (on ? [] : [i])), gone: current.gone, losses: current.losses, next: current.next });
  };
  const cut = (server: number) => (hall.current ? hall.current.cut(server) : flat((one) => (one.on[server] ? one.cut(server) : one.back(server))));
  const place = (event: Press) => {
    const box = canvas.current!.getBoundingClientRect();
    return [event.clientX - box.left, event.clientY - box.top, event.pointerType === 'mouse'] as const;
  };
  const { off, gone, storm } = now;
  const status = tells(now);
  const runs = (cpu: number) => (gone ? null : off.includes(lenderOf(cpu)) ? HOME : lenderOf(cpu));

  return (
    <section className="hall" id="hall" data-ground="night" aria-labelledby="hall-title">
      <div className="hall__stage" ref={stage}>
        {!live && (
          <div className="hall__flat">
            <Flat of={rowsOf(runs)} dark={off} says={status} />
          </div>
        )}
        <canvas
          ref={canvas}
          className={live ? 'is-live' : ''}
          data-points={now.valve >= 0 || now.row >= 0 || undefined}
          role="img"
          aria-label={`Four servers in a frame, with eight glass valves on each. ${status}`}
          onPointerDown={(event) => {
            hall.current?.down(...(place(event).slice(0, 2) as [number, number]));
            if (event.pointerType === 'mouse') event.currentTarget.setPointerCapture(event.pointerId);
          }}
          onPointerMove={(event) => hall.current?.move(...place(event))}
          onPointerUp={(event) => {
            const [x, y] = place(event);
            const box = canvas.current!.getBoundingClientRect();
            if (hall.current?.up()) cut(hall.current.machine.under(x / box.width, y / box.height));
          }}
          onPointerLeave={() => hall.current?.leave()}
          onPointerCancel={() => hall.current?.leave()}
        />
        <canvas ref={words} className={`hall__words${live ? ' is-live' : ''}`} aria-hidden />
      </div>
      <div className="wrap hall__do" ref={under}>
        <div>
          <Lit as="h1" id="hall-title" lines={['Switch them off.']} now />
          <p role="status">{status}</p>
        </div>
        <div className="hall__keys">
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
              {(['Glass', 'Dots'] as const).map((look, i) => (
                <button key={look} aria-pressed={glass === !i} onClick={() => setGlass(!i)}>
                  {look}
                </button>
              ))}
            </div>
          )}
          {live && (
            <button className="btn btn--live" onClick={() => hall.current?.storms(!storm)}>
              {storm ? 'Calm it' : 'Let it storm'}
            </button>
          )}
        </div>
        <p className="hall__note">A drawing that waits as the real one waits: 0.4 seconds of silence, and a server is taken for lost.</p>
      </div>
    </section>
  );
}
