import json from '../data/measured.json';
import said from '../data/said.json';
import type { Marathon } from '../data/measured';
import { day, many } from '../lib/build';
import { thousands } from '../lib/use';
import { Lit } from '../ui/Lit';
import { HOW } from './how';
import './losses.css';

const marathons = ((json as { marathons: unknown }).marathons ?? []) as Marathon[];
const real = marathons.filter((one) => one.real);
const words = said as Record<string, string | null>;

/** Hours of losses while customers placed orders, and the shorter tries with programs of other kinds. */
export function Losses() {
  if (!real.length) return null;
  const sum = (of: 'losses' | 'orders' | 'wrong' | 'broken') => real.reduce((all, one) => all + one[of], 0);
  return (
    <section className="lamps" id="losses" data-ground="night" aria-labelledby="losses-title">
      <div className="wrap">
        <div className="lamps__head">
          <Lit id="losses-title" lines={[`${thousands(sum('losses'))} losses,`, sum('wrong') || sum('broken') ? 'under customers.' : 'and no order lost.']} />
          <p>
            {real.map((one) => `${thousands(one.losses)} ${HOW[one.how][1]}`).join(' and ')}, one after another, while customers outside placed {thousands(sum('orders'))} orders. A vmm is the program that runs a machine on a server. {thousands(sum('wrong'))} answers were wrong, and {thousands(sum('broken'))} connections broke. <a href="/play#losses">Print the receipt of any loss</a>.
          </p>
        </div>
        <div className="lamps__two">
          {real.filter((one) => one.line.length).map((one) => <Orders key={one.where + one.how} of={one} />)}
        </div>
        <h3 className="lamps__more">Shorter tries, with programs of other kinds</h3>
        <dl className="lamps__tries">
          {(
            [
              ['One server at a time, its vmm killed', words.lost],
              ['One server at a time, reset', words.reset],
              ['Two at the same moment', words['lost-two']],
              ['The kernel busy all the time', words['lost-kernel']],
              ['Its home left for another server, and then reset', words.replaced],
              ['Its home gone for good, and kept by points', words['goes-back']],
              ['The same, with connections open', words.held],
            ] as [string, string | null | undefined][]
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
    </section>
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
        <h3>
          {thousands(of.losses)} {HOW[of.how][1]}, in {of.hours === 1 ? 'an hour' : `${many(of.hours)} hours`}
        </h3>
        <span className="num">orders in each second, up to {thousands(most)}</span>
      </figcaption>
      <svg viewBox={`0 0 ${W} ${H + 24}`} preserveAspectRatio="none" role="img" aria-label={`Orders in each second for five minutes, with ${of.lost_at.length} losses in them. It falls for a second or two at each and comes back.`}>
        <path className="orders__area" d={`${line}L${W} ${H}L0 ${H}Z`} />
        <path className="orders__line" d={line} vectorEffect="non-scaling-stroke" />
        {of.lost_at.map((at) => (
          <path key={at} className="orders__loss" d={`M${x(at)} ${H + 7}v17`} vectorEffect="non-scaling-stroke" />
        ))}
      </svg>
      <p>
        Five minutes of it. A mark below is a loss. {of.waited && `Nobody at all was answered for ${of.waited.middle.toFixed(2)} s after one at the middle, and ${of.waited.longest.toFixed(2)} s at the most. `}
        {day(of.day)}.
      </p>
    </figure>
  );
}
