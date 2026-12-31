import { useEffect, useState } from 'react';

import json from '../data/measured.json';
import said from '../data/said.json';
import type { Marathon } from '../data/measured';
import { day } from '../lib/build';
import { thousands, useNear } from '../lib/use';
import { Field } from './Field';
import { type Lamps, longest, seconds } from './lamps';
import { Lit } from '../ui/Lit';
import { Printer } from './Printer';
import './losses.css';

const marathons = ((json as { marathons: unknown }).marathons ?? []) as Marathon[];
export const HOW = { reset: ['reset', 'servers reset'], killed: ['its vmm killed', 'vmms killed'], power: ['its power taken', 'losses of power'] } as const;

/** Every loss of one long run, to touch, and to print. */
export function Losses() {
  const [near, isNear] = useNear<HTMLElement>();
  const [lamps, setLamps] = useState<Lamps | null>();
  useEffect(() => {
    if (isNear) void import('../data/lamps.json').then((all) => setLamps(all.default as unknown as Lamps | null));
  }, [isNear]);
  if (!marathons.length || lamps === null) return null;
  return (
    <section className="lamps" id="losses" data-ground="night" aria-labelledby="losses-title" ref={near}>
      <div className="wrap">{lamps ? <Of lamps={lamps} /> : <div className="lamps__wait" />}</div>
    </section>
  );
}

function Of({ lamps }: { lamps: Lamps }) {
  const { losses, how } = lamps;
  const [at, setAt] = useState(() => longest(losses));
  const [printed, setPrinted] = useState<number>();
  const one = losses[at]!;
  const print = (i: number) => {
    setAt(i);
    if (i !== printed) setPrinted(i);
  };
  const clean = !lamps.wrong && !lamps.broken;
  const drawn = marathons.find((run) => run.where === lamps.where && run.how === how && run.line.length);
  return (
    <>
      <div className="lamps__head">
        <Lit id="losses-title" lines={[`${thousands(losses.length)} ${HOW[how][1]}.`, clean ? 'No order lost.' : `${thousands(lamps.wrong)} answers wrong, ${thousands(lamps.broken)} connections broken.`]} />
        <p>
          Customers outside placed {thousands(lamps.orders)} orders over {thousands(lamps.connections)} connections while the servers under the machine were lost, one after another. Each lamp is one loss. The higher it hangs, the longer the machine took to go on. Made with build {lamps.tree.slice(0, 8)}, on {lamps.where}.
        </p>
      </div>
      <Field losses={losses} at={at} pick={setAt} print={(i) => {
        print(i);
        document.getElementById('printer')?.scrollIntoView({ behavior: 'smooth', block: 'start' });
      }} />
      <div className="lamps__pick">
        <input type="range" min={0} max={losses.length - 1} value={at} aria-label="Which loss" aria-valuetext={`Loss ${one[1]}, on again after ${seconds(one[4])}`} onChange={(event) => setAt(+event.target.value)} />
        <p className="num" aria-hidden>
          <b>Loss {thousands(one[1])}</b> on again after {seconds(one[4])}
        </p>
        <button className="btn btn--line btn--sm" onClick={() => setAt(longest(losses))}>
          The longest
        </button>
        <button className="btn btn--sm" onClick={() => {
            print(at);
            document.getElementById('printer')?.scrollIntoView({ behavior: 'smooth', block: 'start' });
          }}>
          Print this one
        </button>
      </div>

      <div className="lamps__two">
        {drawn && <Orders of={drawn} />}
        <div>
          <h3>Shorter tries, with programs of other kinds</h3>
          <dl className="lamps__tries">
            {(
              [
                ['One server at a time, its vmm killed', said.lost],
                ['One server at a time, reset', said.reset],
                ['Two at the same moment', said['lost-two']],
                ['The kernel busy all the time', said['lost-kernel']],
              ] as [string, string | null][]
            )
              .filter(([, came]) => came)
              .map(([what, came]) => (
                <div key={what}>
                  <dt>{what}</dt>
                  <dd>{came}.</dd>
                </div>
              ))}
          </dl>
        </div>
      </div>
      <Printer of={lamps} printed={printed} print={print} />
    </>
  );
}

const [W, H] = [900, 170];
function Orders({ of }: { of: Marathon }) {
  const most = Math.max(...of.line, 1);
  const x = (at: number) => (at / Math.max(of.line.length - 1, 1)) * W;
  const line = of.line.map((many, at) => `${at ? 'L' : 'M'}${x(at).toFixed(1)} ${(H - (many / most) * (H - 8)).toFixed(1)}`).join('');
  return (
    <figure className="orders">
      <figcaption>
        <h3>Orders in each second, for five minutes of it</h3>
        <span className="num">up to {thousands(most)}</span>
      </figcaption>
      <svg viewBox={`0 0 ${W} ${H + 24}`} preserveAspectRatio="none" role="img" aria-label={`Orders in each second for five minutes, with ${of.lost_at.length} losses in them. It falls for a second or two at each and comes back.`}>
        <path className="orders__area" d={`${line}L${W} ${H}L0 ${H}Z`} />
        <path className="orders__line" d={line} vectorEffect="non-scaling-stroke" />
        {of.lost_at.map((at) => (
          <path key={at} className="orders__loss" d={`M${x(at)} ${H + 7}v17`} vectorEffect="non-scaling-stroke" />
        ))}
      </svg>
      <p>
        A mark below is a loss. {of.waited && `Nobody at all was answered for ${of.waited.middle.toFixed(2)} s after one at the middle, and ${of.waited.longest.toFixed(2)} s at the most. `}
        {day(of.day)}.
      </p>
    </figure>
  );
}
