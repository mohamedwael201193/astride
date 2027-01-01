import { useEffect, useState } from 'react';

import { late } from '../lib/late';
import { thousands, useNear } from '../lib/use';
import { Lit } from '../ui/Lit';
import { Field } from './Field';
import { HOW } from './how';
import { type Lamps, longest, seconds } from './lamps';
import { Printer } from './Printer';
import './losses.css';

/** Every loss of one long run, to touch, and to print. */
export function Receipts() {
  const [near, isNear] = useNear<HTMLElement>();
  const [lamps, setLamps] = useState<Lamps | null>();
  useEffect(() => {
    if (isNear) void late(() => import('../data/lamps.json')).then((all) => setLamps(all.default as unknown as Lamps | null), () => {});
  }, [isNear]);
  if (lamps === null) return null;
  return (
    <section className="lamps" id="losses" data-ground="night" aria-labelledby="losses-title" ref={near}>
      <div className="wrap">{lamps ? <Of lamps={lamps} /> : <div className="lamps__wait" id="printer" />}</div>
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
  const toPrinter = () => document.getElementById('printer')?.scrollIntoView({ behavior: 'smooth', block: 'start' });
  const clean = !lamps.wrong && !lamps.broken;
  // A link may lead to the printer, which was not there when it was followed.
  useEffect(() => {
    if (location.hash === '#printer') document.getElementById('printer')?.scrollIntoView();
  }, []);
  return (
    <>
      <div className="lamps__head">
        <Lit id="losses-title" lines={[`${thousands(losses.length)} ${HOW[how][1]}.`, clean ? 'No order lost.' : `${thousands(lamps.wrong)} answers wrong, ${thousands(lamps.broken)} connections broken.`]} />
        <p>
          Customers outside placed {thousands(lamps.orders)} orders over {thousands(lamps.connections)} connections while the servers under the machine were lost, one after another. Each lamp is one loss. The higher it hangs, the longer the machine took to go on. Made with build {lamps.tree.slice(0, 8)}, on {lamps.where}.
        </p>
      </div>
      <Field
        losses={losses}
        at={at}
        pick={setAt}
        print={(i) => {
          print(i);
          toPrinter();
        }}
      />
      <div className="lamps__pick">
        <input type="range" min={0} max={losses.length - 1} value={at} aria-label="Which loss" aria-valuetext={`Loss ${one[1]}, on again after ${seconds(one[4])}`} onChange={(event) => setAt(+event.target.value)} />
        <p className="num" aria-hidden>
          <b>Loss {thousands(one[1])}</b> on again after {seconds(one[4])}
        </p>
        <button className="btn btn--line btn--sm" onClick={() => setAt(longest(losses))}>
          The longest
        </button>
        <button
          className="btn btn--sm"
          onClick={() => {
            print(at);
            toPrinter();
          }}
        >
          Print this one
        </button>
      </div>
      <Printer of={lamps} printed={printed} print={print} />
    </>
  );
}
