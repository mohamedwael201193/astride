import { measured, number, type Numbers, type Told } from '../data/measured';
import { day, on, which } from '../lib/build';
import { thousands } from '../lib/use';
import { Reveal } from '../ui/Reveal';

/** The one server that must live: what comes of it when it does not, and how one leaves it before. */
export function Homes() {
  return (
    <>
      <Of from={measured} title="And its own home?" />
      {measured.metal && <Of from={measured.metal} title="And its home, on physical servers?" />}
    </>
  );
}

function Of({ from, title }: { from: Told; title: string }) {
  const { homes, goes_back: back } = from;
  if (!homes && !back) return null;
  return (
    <div className="homes">
      <h3>{title}</h3>
      <div className="homes__two">
        {homes && <Died died={homes.died} />}
        {homes && <Left left={homes.left} steps={homes.steps} />}
        {back && <WentBack back={back} />}
      </div>
    </div>
  );
}

const Measured = ({ of }: { of: Numbers }) => (
  <>
    {day(of.build.day)}, on {on(of.build)}, with {which(of.build)}
  </>
);

function Died({ died }: { died: Numbers }) {
  const d = (name: string) => number(died, name);
  return (
    <Reveal>
      <h4 className="num">
        {thousands(d('machines lost'))} of {thousands(d('cuts'))} machines gone
      </h4>
      <p>
        That is what a reset of the home itself costs: the machine and every program in it, each time. {thousands(d('ran again by themselves'))} started again by themselves once that server was back, {d('ran again after s middle')} seconds after the reset at the middle and {d('ran again after s most')} at the most. Of{' '}
        {thousands(d('files confirmed'))} files they had confirmed to be on the disk, {thousands(d('files missing'))} were missing and {thousands(d('files differ'))} differed. That was with small files and is no promise: virtax answers a flush before the write is on any disk, and a home without power <a href="https://docs.virtax.dev/internals/storage">can lose the last of them</a>.
      </p>
      <small>
        <Measured of={died} />
      </small>
    </Reveal>
  );
}

function Left({ left, steps }: { left: Numbers; steps: { what: string; silence: number }[] }) {
  const l = (name: string) => number(left, name);
  return (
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
        The longest silence of an open connection in each step of the first round. <Measured of={left} />
      </small>
    </Reveal>
  );
}

/** What only computes can go on from a point: some of the work is done again, and connections end. */
function WentBack({ back }: { back: Numbers }) {
  const b = (name: string) => number(back, name);
  const lost = b('homes lost');
  return (
    <Reveal delay={0.16}>
      <h4 className="num">
        {thousands(b('went on from a point'))} of {thousands(lost)} went on from a point
      </h4>
      <p>
        For work that only computes, the loss of the home need not be the end. A point of the whole machine was taken every {b('a point every s')} seconds, and then the home was gone for good. The machine went on from its last point on another server, in the middle of its programs. They did {b('went back s middle')} seconds of work again at the middle and{' '}
        {b('went back s most')} at the most. It answered {b('ran again after s middle')} seconds after the loss at the middle and {b('ran again after s most')} at the most. Of {thousands(b('lines'))} lines that the programs wrote, {thousands(b('lines wrong'))} were wrong. Connections end, and what was sent out since the point is not taken back.
      </p>
      <small>
        <Measured of={back} />
      </small>
    </Reveal>
  );
}
