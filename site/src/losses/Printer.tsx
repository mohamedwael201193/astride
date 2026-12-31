import { type PointerEvent as Press, useEffect, useRef, useState } from 'react';

import { useSeen } from '../lib/use';
import { DOTS } from '../machine/dots';
import { click, ping } from '../sound/pings';
import { codeIsPublic, fileAt } from '../ui/Code';
import { Lit } from '../ui/Lit';
import { Wiring } from '../ui/Wiring';
import { cpus, type Lamps, longest, type Loss, utc } from './lamps';
import { HOW } from './Losses';
import './printer.css';

type Slip = { i: number; key: number; x: number; turn: number };
/** How far a paper is pulled before it tears, in pixels. */
const TEARS = 90;

/** A machine that prints what the run wrote down about one loss. The paper is torn off by hand, and the next one comes. */
export function Printer({ of, printed, print }: { of: Lamps; printed: number | undefined; print: (i: number) => void }) {
  const { losses } = of;
  const [box, seen] = useSeen<HTMLElement>('0px 0px -35% 0px');
  const [torn, setTorn] = useState<Slip[]>([]);
  const [pulse, setPulse] = useState(0);
  const paper = useRef<HTMLDivElement>(null);
  const pull = useRef<{ x: number; y: number } | null>(null);
  const one = printed === undefined ? undefined : losses[printed];

  // The first comes by itself when somebody stands before it: the one it took longest to go on from.
  useEffect(() => {
    if (seen && printed === undefined) print(longest(losses));
  }, [seen]); // eslint-disable-line
  useEffect(() => {
    if (printed === undefined) return;
    setPulse((n) => n + 1);
    click(false);
    // The head goes to and fro.
    const notes = Array.from({ length: 6 }, (_, i) => setTimeout(() => ping(i % 2 ? 9 : 8, 0.16), 130 * i));
    return () => notes.forEach(clearTimeout);
  }, [printed]);

  const tear = () => {
    if (printed === undefined) return;
    click(true);
    setTorn((had) => [...had.slice(-6), { i: printed, key: Date.now(), x: Math.random() * 76 + 6, turn: Math.random() * 34 - 17 }]);
    print((printed + 1) % losses.length);
  };
  const place = (dx: number, dy: number) => {
    const { style } = paper.current!;
    style.setProperty('--dx', `${dx}px`);
    style.setProperty('--dy', `${dy}px`);
  };
  const move = (event: Press) => {
    if (!pull.current) return;
    const dy = Math.max(-10, event.clientY - pull.current.y);
    // It holds, then gives.
    place((event.clientX - pull.current.x) * 0.25, dy < 0 ? dy : TEARS * (1 - Math.exp(-dy / 110)) * 1.3);
    if (dy < TEARS * 1.7) return;
    pull.current = null;
    place(0, 0);
    tear();
  };
  const drop = () => {
    pull.current = null;
    if (paper.current) place(0, 0);
  };
  const lost = one ? cpus(one[6]) : [];
  return (
    <section className="receipts" id="printer" aria-labelledby="printer-title" ref={box}>
      <Lit id="printer-title" lines={['Every loss', 'left a receipt.']} />
      <Wiring pulse={pulse}>
        <div className="printer">
          <div className="printer__valves" aria-hidden>
            {Array.from({ length: 8 }, (_, cpu) => (
              <svg key={cpu} viewBox="-6.5 -19 13 19" shapeRendering="crispEdges" data-lit={lost.includes(cpu) || undefined}>
                <path className="frieze__in" d={DOTS.inside} />
                <path className="frieze__glass" d={DOTS.glass} />
                <path className="frieze__wire" d={DOTS.filament} />
                <path className="frieze__foot" d={DOTS.foot} />
              </svg>
            ))}
          </div>
          <div className="printer__box">
            <b>losses.jsonl</b>
            <span className="printer__slot" />
          </div>
          <div className="printer__mouth">
            {one && (
              <div
                key={printed}
                className="printer__paper"
                ref={paper}
                title="Pull it down to tear it off"
                onPointerDown={(event) => {
                  if ((event.target as Element).closest('a')) return;
                  pull.current = { x: event.clientX, y: event.clientY };
                  event.currentTarget.setPointerCapture(event.pointerId);
                }}
                onPointerMove={move}
                onPointerUp={drop}
                onPointerCancel={drop}
              >
                <Paper one={one} of={of} />
              </div>
            )}
          </div>
          <div className="printer__do">
            <button className="btn btn--live" onClick={tear}>
              Tear it off
            </button>
            <button className="btn btn--line" onClick={() => print(longest(losses))}>
              The longest wait
            </button>
          </div>
        </div>
      </Wiring>
      <div className="slips" aria-hidden>
        {torn.map((slip) => (
          <div key={slip.key} className="slip" style={{ left: `${slip.x}%`, '--turn': `${slip.turn}deg` } as never}>
            <small>loss</small>
            {losses[slip.i]![1]}
          </div>
        ))}
      </div>
      <p className="sr-only" role="status">
        {one ? `Printed loss ${one[1]}: the machine went on after ${one[4]} milliseconds.` : ''}
      </p>
    </section>
  );
}

function Paper({ one, of }: { one: Loss; of: Lamps }) {
  const [line, n, at, server, after, confirmed, away, nothing] = one;
  const rows: [string, string][] = [
    ['server', of.servers[server]!],
    ['how', HOW[of.how][0]],
    [of.servers.length === 1 ? 'processors there' : 'processors away', cpus(away).join(', ')],
    ['home had said', nothing ? 'nothing would be lost' : 'something would be lost'],
    ['on without it after', `${after.toLocaleString('en-US')} ms`],
    ['orders before it', confirmed.toLocaleString('en-US')],
  ];
  const place = `${of.run}/losses.jsonl, line ${line}`;
  return (
    <article className="paper" aria-label={`Loss ${n}`}>
      <header>
        <b>Astride</b>
        <span>a server was lost</span>
      </header>
      <p className="paper__n">
        {n}
        <small>of {of.losses.length}</small>
      </p>
      <p>{utc(of.began + at)}</p>
      <dl>
        {rows.map(([name, value]) => (
          <div key={name}>
            <dt>{name}</dt>
            <dd>{value}</dd>
          </div>
        ))}
      </dl>
      <p className="paper__file">{codeIsPublic ? <a href={fileAt(of.file, line)}>{place}</a> : place}</p>
      <p className="paper__file">
        {of.where}, vmm {of.tree}
      </p>
    </article>
  );
}
