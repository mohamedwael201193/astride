import { useReducedMotion } from 'framer-motion';
import { useEffect, useRef, useState } from 'react';

import type { Now, Show } from '../hero/show';
import { measured } from '../data/measured';
import { token } from '../lib/token';
import { thousands } from '../lib/use';
import { Rise } from '../ui/Rise';

const COUNT = ['', 'one server', 'two servers', 'three servers', 'four servers'];

export function Hero() {
  const host = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const show = useRef<Show>();
  const [now, setNow] = useState<Now | null>(null);
  const still = useReducedMotion();

  useEffect(() => {
    if (!host.current || !canvas.current) return;
    let gone = false;
    let close = () => {};
    const begin = async () => {
      try {
        const [{ openEngine }, { SERVERS, Show }] = await Promise.all([import('../hero/engine'), import('../hero/show')]);
        const made = await openEngine(host.current!, canvas.current!, {
          ground: token('--key'),
          glow: '#dceff9',
          shadow: '#0b3a5c',
          still: !!still,
          gone: () => gone,
          home: token('--key-deep'),
          other: token('--other'),
          face: '"Big Shoulders Variable"',
          servers: SERVERS,
          camera: { from: [0.2, 9.6, 17.6], to: [-0.45, 1.45, 0], angle: 27, phoneDistance: 17.4 },
          turn: 0.62,
        });
        if (!made) return;
        close = () => made.destroy();
        const runs = new Show(made, setNow);
        show.current = runs;
        if (still) {
          runs.all();
          made.still();
        } else {
          made.stage.onFrame(() => runs.goes());
          made.stage.onTap((at) => runs.pulls(made.under(at) || runs.victim));
        }
        made.stage.play();
        setNow({ on: still ? SERVERS.length : 1, lost: null, coming: false });
      } catch {
        // No WebGL: the drawn picture stays, and the page loses nothing.
      }
    };
    void begin();
    return () => {
      gone = true;
      show.current = undefined;
      close();
    };
  }, [still]);

  const live = !!now;
  // Of the runs on real servers the one with the most losses, if all of it was as it is to be.
  const proof = [...(measured.marathons ?? [])].filter((one) => one.real && !one.failed && !one.wrong && !one.broken).sort((a, b) => b.losses - a.losses)[0];
  const whole = !!show.current?.isWhole;
  const lost = now?.lost ?? null;
  return (
    <section className="hero" id="top" aria-labelledby="hero-title">
      <div className="hero__scene" ref={host}>
        <picture className={live ? 'is-gone' : ''}>
          <source media="(max-width: 1000px)" srcSet="/hero-phone.webp" />
          <img src="/hero-wide.webp" alt="" width="1448" height="1350" />
        </picture>
        <canvas ref={canvas} className={live ? 'is-live' : ''} role="img" aria-label="An engine with eight pistons on one shaft. Three more blocks are bolted on while it runs, and two pistons cross to each. When a block is lost, its pistons go on in the first block, and the shaft turns on" />
      </div>
      <div className="wrap hero__copy">
        <div id="hero-title">
          <Rise as="h1" now text={'Lose a borrowed\nserver.\nKeep the run.'} />
        </div>
        <p>A running Linux machine takes processors from several servers at once. If one it borrowed loses its power, every program goes on. Only its home has to live.</p>
        {proof && (
          <p className="hero__proof">
            <a href="#hours">
              {thousands(proof.losses)} lenders {proof.how === 'reset' ? 'reset' : 'killed'} in {proof.hours === 1 ? 'one hour' : `${proof.hours} hours`} on {proof.where.replace(/ with .*/, '').replace('real ', '')}
            </a>
            : {thousands(proof.orders)} orders, none lost, and {proof.broken} of {thousands(proof.connections)} connections broken.
          </p>
        )}
        <div className="hero__doors">
          <a className="btn" href="#run">
            Watch a real run
          </a>
          <a className="btn btn--line" href="#rules">
            Try to break it
          </a>
        </div>
      </div>
      {now && (
        <div className="hero__plug">
          <p role="status">
            {lost !== null
              ? now.coming
                ? 'Another server takes its place.'
                : `worker-${lost} is gone. What ran there goes on at home.`
              : `Now on ${COUNT[now.on]}.`}
          </p>
          {still && lost !== null ? (
            <button onClick={() => show.current?.mends()}>Bolt on a new one</button>
          ) : (
            // Not `disabled`: whoever is on it by keyboard would lose their place each time.
            <button aria-disabled={!whole} onClick={() => show.current?.pulls(show.current.victim)}>
              Pull the plug on worker-{lost ?? show.current?.victim}
            </button>
          )}
        </div>
      )}
    </section>
  );
}
