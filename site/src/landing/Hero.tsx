import { useReducedMotion } from 'framer-motion';
import { useEffect, useRef, useState } from 'react';

import type { Engine } from '../hero/engine';
import { token } from '../lib/token';
import { Rise } from '../ui/Rise';

const AWAY = [4, 5, 6, 7];

export function Hero() {
  const host = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const [live, setLive] = useState(false);
  const still = useReducedMotion();

  useEffect(() => {
    if (!host.current || !canvas.current) return;
    let engine: Engine | undefined;
    let gone = false;
    const begin = async () => {
      try {
        const { openEngine } = await import('../hero/engine');
        const made = await openEngine(host.current!, canvas.current!, {
          ground: token('--key'),
          glow: '#dceff9',
          shadow: '#0b3a5c',
          still: !!still,
          home: token('--key-deep'),
          other: token('--other'),
          face: '"Big Shoulders Variable"',
          camera: { from: [0.2, 9.6, 17.6], to: [-0.25, 0.9, 0], angle: 27, phoneDistance: 19 },
          turn: 0.62,
        });
        if (gone) return made.destroy();
        engine = made;
        // Eight processors share the four of one server, until four go over: then all run at full speed.
        let next = 1.6;
        const turn = () => {
          const go = made.count() === 0;
          made.away(go ? AWAY : []);
          made.runs(go ? 2 : 1);
          next = made.stage.clock + (go ? 6.5 : 2.6);
        };
        if (still) {
          made.away(AWAY, 'at once');
          made.still();
        }
        made.stage.onTap(turn);
        made.stage.onFrame(() => made.stage.clock > next && turn());
        made.stage.play();
        setLive(true);
      } catch {
        // No WebGL: the drawn picture stays, and the page loses nothing.
      }
    };
    void begin();
    return () => {
      gone = true;
      engine?.destroy();
    };
  }, [still]);

  return (
    <section className="hero" id="top" aria-labelledby="hero-title">
      <div className="hero__scene" ref={host}>
        <picture className={live ? 'is-gone' : ''}>
          <source media="(max-width: 1000px)" srcSet="/hero-phone.webp" />
          <img src="/hero-wide.webp" alt="" width="1167" height="1350" />
        </picture>
        <canvas ref={canvas} className={live ? 'is-live' : ''} role="img" aria-label="An engine with eight pistons. Four of them cross to a second block, and the shaft turns twice as fast without stopping" />
      </div>
      <div className="wrap hero__copy">
        <div id="hero-title">
          <Rise as="h1" now text={"One machine.\nTwo servers.\nAt once."} />
        </div>
        <p>Four of its eight processors cross to another server while it runs, and it does not stop.</p>
        <div className="hero__doors">
          <a className="btn" href="#run">
            Watch a real run
          </a>
          <a className="btn btn--line" href="#rules">
            Try to break it
          </a>
        </div>
      </div>
    </section>
  );
}
