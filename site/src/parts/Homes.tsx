import { measured, number } from '../data/measured';
import { day, on, which } from '../lib/build';
import { thousands } from '../lib/use';
import { Reveal } from '../ui/Reveal';

/** The one server that must live: what comes of it when it does not, and how one leaves it before. */
export function Homes() {
  const { homes } = measured;
  if (!homes) return null;
  const { died, left, steps } = homes;
  const [d, l] = [(name: string) => number(died, name), (name: string) => number(left, name)];
  return (
    <div className="homes">
      <h3>And its own home?</h3>
      <div className="homes__two">
        <Reveal>
          <h4 className="num">
            {thousands(d('machines lost'))} of {thousands(d('cuts'))} machines gone
          </h4>
          <p>
            That is what a reset of the home itself costs: the machine and every program in it, each time. {thousands(d('ran again by themselves'))} started again by themselves once that server was back, {d('ran again after s middle')} seconds after the reset at the middle and {d('ran again after s most')} at the most. Of{' '}
            {thousands(d('files confirmed'))} files they had confirmed to be on the disk, {thousands(d('files missing'))} were missing and {thousands(d('files differ'))} differed. That was with small files and is no promise: virtax answers a flush before the write is on any disk, and a home without power <a href="https://docs.virtax.dev/internals/storage">can lose the last of them</a>.
          </p>
          <small>
            {day(died.build.day)}, on {on(died.build)}, with {which(died.build)}
          </small>
        </Reveal>
        <Reveal delay={0.08}>
          <h4 className="num">
            {thousands(l('whole'))} of {thousands(l('rounds'))} ran on without either
          </h4>
          <p>A home can be left while it lives, when another server has room. Here both servers that a machine of two processors began on were emptied with virtax’s own <code>vx node drain</code>, and each was then reset.</p>
          <ol>
            {steps.map((step) => (
              <li key={step.what}>
                <span>{step.what}</span>
                <b className="num">{step.silence.toFixed(2)} s</b>
              </li>
            ))}
          </ol>
          <small>
            The longest silence of an open connection in each step of the first round. {day(left.build.day)}, on {on(left.build)}, with {which(left.build)}
          </small>
        </Reveal>
      </div>
    </div>
  );
}
