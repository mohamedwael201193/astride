import { useEffect, useRef, useState } from 'react';

import { useNarrow, useNear } from '../lib/use';
import { place, openRules, says, World } from '../rules/world';
import { click, ping } from '../sound/pings';
import { Show, Window } from './Window';
import { after, STEPS } from './script';
import { usePasses, useTape } from './tape';

/** How long each step is looked at, in seconds. */
const EACH = 2.6;
const HAS = ['away', 'may read', 'may write'];
/** Where everything stands: beside one another, or on a phone below one another. */
const WIDE = { box: '0 0 720 430', home: { x: 10, y: 130, w: 200, h: 170 }, far: [20, 160, 300].map((y) => ({ x: 500, y, w: 210, h: 110 })), wire: (i: number) => `M210 215H${236 + i * 10}V${75 + i * 140}H500`, word: (i: number) => ({ x: 372, y: 75 + i * 140 }), world: { x: 110, y: 330 } };
const TALL = { box: '0 0 366 556', home: { x: 2, y: 2, w: 362, h: 104 }, far: [156, 296, 436].map((y) => ({ x: 40, y, w: 324, h: 96 })), wire: (i: number) => `M16 106V${204 + i * 140}H40`, word: (i: number) => ({ x: 206, y: 131 + i * 140 }), world: { x: 120, y: 94 } };

/** How a lot goes home, by the vmm's own rules. */
export function Page() {
  const [near, isNear] = useNear<HTMLDivElement>();
  const world = useRef<World>();
  const [, look] = useState(0);
  const [failed, setFailed] = useState(false);
  const [box, tape] = useTape(STEPS.length * EACH - 0.1, 3);
  const at = Math.min(STEPS.length - 1, Math.floor(tape.t / EACH));
  useEffect(() => {
    if (!isNear) return;
    openRules()
      .then((rules) => {
        world.current = new World(rules, 3);
        look(1);
      })
      .catch(() => setFailed(true));
  }, [isNear]);
  usePasses(tape.t, STEPS.map((_, i) => [i * EACH, () => (i === STEPS.length - 1 ? click(true) : ping(i * 2, 0.6))]));
  const where = useNarrow() ? TALL : WIDE;
  const w = world.current;
  const told = w ? after(w, at) : 'The rules are on their way.';
  const seen = w?.printed == null ? 'the world has seen nothing' : `the world has seen ${w.printed}`;
  return (
    <div ref={near}>
      <Show
        id="lot"
        title={['Nobody sees', 'what could be undone.']}
        words="A borrowed server may vanish between any two instructions. So it shows nothing before its home can go on without it. Who has a page is decided here by the same code that runs in the vmm, compiled for your browser."
        more={
          <a className="link" href="/play#rules">
            Be the network, and try to break it
          </a>
        }
      >
        <Window name="One page of memory" tape={tape} box={box} now foot="No recording: the vmm’s rules work it out here, now">
          <div className="page">
            {failed ? (
              <p className="page__says">This browser cannot run WebAssembly, so the rules cannot be shown at work here. The docs tell what they do.</p>
            ) : (
              <>
                <svg viewBox={where.box} role="img" aria-label={`A page of memory and four servers. ${told}`}>
                  {where.far.map((_, i) => {
                    const side = w?.sides[i + 1];
                    return <path key={i} className="page__wire" data-off={side && !side.lives ? '' : undefined} d={where.wire(i)} />;
                  })}
                  <Server {...where.home} name="worker-0" world={w} side={0} />
                  {where.far.map((one, i) => (
                    <Server key={i} {...one} name={place(i + 1)} world={w} side={i + 1} />
                  ))}
                  {w?.sides.flatMap((side, far) =>
                    (['to', 'from'] as const).flatMap((way) =>
                      side[way].slice(0, 1).map((word) => {
                        const words = says(word) ?? '';
                        // What is long is said in two lines.
                        const cut = words.length > 27 ? words.lastIndexOf(' ', 24) : -1;
                        const lines = cut > 0 ? [words.slice(0, cut), words.slice(cut + 1)] : [words];
                        const long = Math.max(...lines.map((line) => line.length)) * 7.9 + 26;
                        const { x, y } = where.word(far - 1);
                        return (
                          <g key={word.id} className="page__word" data-lot={/need/.test(words) || undefined} data-way={way} transform={`translate(${x - long / 2} ${y - 15 * lines.length})`}>
                            <rect width={long} height={11 + 19 * lines.length} />
                            {lines.map((line, i) => (
                              <text key={line} x={long / 2} y={21 + i * 19} textAnchor="middle">
                                {line}
                              </text>
                            ))}
                          </g>
                        );
                      }),
                    ),
                  )}
                  {where === WIDE && (
                    <text x={where.world.x} y={where.world.y} textAnchor="middle" fill={w?.printed == null ? 'var(--fg-3)' : 'var(--lit-hot)'}>
                      {seen}
                    </text>
                  )}
                </svg>
                {where === TALL && <p className="page__world">{seen[0]!.toUpperCase() + seen.slice(1)}.</p>}
                <p className="page__says">{told}</p>
              </>
            )}
          </div>
        </Window>
      </Show>
    </div>
  );
}

function Server({ x, y, w, h, name, world, side }: { x: number; y: number; w: number; h: number; name: string; world?: World; side: number }) {
  const one = world?.sides[side];
  const has = world?.has(side) ?? 0;
  const gone = !!one && !one.lives;
  // What home was told in a lot lies there, and nobody can read it yet.
  const kept = !side && !has && !!one?.written;
  const ink = !side && !gone ? 'var(--ink)' : 'var(--fg)';
  return (
    <g>
      <rect className="page__card" data-is={gone ? 'gone' : !side ? 'home' : undefined} x={x} y={y} width={w} height={h} />
      <text x={x + 14} y={y + 27} fill={ink}>
        {name}
      </text>
      <text x={x + w - 14} y={y + 27} textAnchor="end" fill={side ? 'var(--fg-3)' : ink}>
        {gone ? 'gone' : !side ? 'home' : HAS[has]}
      </text>
      {!gone && (
        <>
          <rect className="page__sheet" data-has={has} x={x + 14} y={y + 40} width={w - 28} height={h - 54} fillOpacity={has ? 1 : 0.7} />
          <text x={x + 28} y={y + h / 2 + 27} fill={has ? 'var(--ink)' : 'var(--fg-3)'} style={{ fontSize: has ? 40 : 19 }}>
            {has ? one!.written : kept ? `${one!.written} is kept here` : one?.waits != null ? 'waits' : 'it is elsewhere'}
          </text>
        </>
      )}
    </g>
  );
}
