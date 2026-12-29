import { type Marathon, measured } from '../data/measured';
import { day } from '../lib/build';
import { thousands } from '../lib/use';
import { Reveal } from '../ui/Reveal';
import { Rise } from '../ui/Rise';
import { Printer } from './Printer';

/** Orders placed in the machine for hours while the servers under it were lost. */
export function Hours() {
  const { marathons, receipts } = measured;
  if (!marathons) return null;
  const first = marathons[0]!;
  const lost = first.broken + first.wrong + first.failed;
  const losses = `${thousands(first.orders)} orders,\n${thousands(first.losses)} ${first.how === 'reset' ? 'servers reset' : 'vmms killed'}`;
  return (
    <section className="hours" id="hours" aria-labelledby="hours-title">
      <div className="wrap">
        <div className="gains__head">
          <div id="hours-title">
            <Rise text={lost ? `${losses}.` : `${losses},\nno order lost.`} />
          </div>
          <Reveal>
            <p>
              Customers outside place orders in the machine. It writes each to its disk and answers with a sum of all the orders before it. Meanwhile the servers under it are lost, one after another, and others take their place.
            </p>
          </Reveal>
        </div>
        {receipts && <Printer of={receipts} />}
        {marathons.map((one) => (
          <Run key={one.how + one.where} of={one} />
        ))}
      </div>
    </section>
  );
}

const WIDE = 1200;
const HIGH = 170;

function Run({ of }: { of: Marathon }) {
  const most = Math.max(...of.line, 1);
  const x = (at: number) => (at / Math.max(of.line.length - 1, 1)) * WIDE;
  const path = of.line.map((many, at) => `${at ? 'L' : 'M'}${x(at).toFixed(1)} ${(HIGH - (many / most) * (HIGH - 14)).toFixed(1)}`).join('');
  const how = of.how === 'reset' ? 'each server reset at once, as if its power had failed' : 'the vmm of each server killed';
  const wrong = [
    [of.broken, 'connections broke'],
    [of.wrong, 'answers were wrong'],
    [of.failed, of.failed === 1 ? 'run did not end as it should' : 'runs did not end as they should'],
  ].filter(([many]) => many);
  return (
    <figure className="hours__run">
      <figcaption>
        <h3>
          {thousands(of.losses)} losses, {how}
        </h3>
        <p>
          On {of.where}. {thousands(of.orders)} orders over {thousands(of.connections)} connections in {of.hours} hours.{' '}
          {wrong.length ? wrong.map(([many, what]) => `${thousands(Number(many))} ${what}`).join(', ') + '.' : 'No connection broke, and every order is on the disk once and in its place.'}
          {of.waited && ` After a loss nobody was answered for ${of.waited.middle.toFixed(2)} seconds at the middle and ${of.waited.longest.toFixed(2)} at the most.`}
        </p>
      </figcaption>
      {of.line.length > 0 && (
        <svg viewBox={`0 0 ${WIDE} ${HIGH + 22}`} role="img" aria-label={`Orders in each second for five minutes, ${of.lost_at.length} losses in them`} preserveAspectRatio="none">
          <path className="hours__area" d={`${path}L${WIDE} ${HIGH}L0 ${HIGH}Z`} />
          <path className="hours__line" d={path} vectorEffect="non-scaling-stroke" />
          {of.lost_at.map((at) => (
            <line key={at} className="hours__loss" x1={x(at)} x2={x(at)} y1={HIGH + 4} y2={HIGH + 22} vectorEffect="non-scaling-stroke" />
          ))}
        </svg>
      )}
      <p className="hours__key">
        <i data-is="orders" /> orders in each second, {thousands(most)} at the most <i data-is="loss" /> {of.how === 'reset' ? 'a server is reset' : 'a vmm is killed'} <span>Five minutes from the middle. {day(of.day)}, vmm sources {of.tree}.</span>
      </p>
    </figure>
  );
}
