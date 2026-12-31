import { type Loss, type Numbers, measured, number } from '../data/measured';
import { day, many, on, which } from '../lib/build';
import { thousands } from '../lib/use';
import { Reveal } from '../ui/Reveal';
import { Rise } from '../ui/Rise';
import { Homes } from './Homes';

const KINDS: { [kind: string]: string } = {
  compute: 'Programs that compute',
  counts: 'Programs that compute, and write a line after each round',
  mixed: 'Programs that compute, write lines and files',
  kernel: 'Programs that keep the kernel busy all the time',
  holds: 'Programs that hold much memory and sleep',
  flood: 'Programs that write more than the line carries',
};
const CAME = [
  ['nothing', 'cost nothing'],
  ['connections', 'broke a connection'],
  ['programs', 'cost programs'],
  ['machine', 'cost the machine'],
  ['unknown', 'left it not known'],
] as const;

/** What came of servers that were lost on purpose. All of it, and nothing without its result. */
export function Losses() {
  const { losses, metal } = measured;
  if (!losses) return null;
  const sum = (of: (one: Loss) => number) => losses.reduce((all, one) => all + of(one), 0);
  const [all, nothing] = [sum((one) => one.losses), sum((one) => one.nothing)];
  const results = losses.filter((one, i) => losses.findIndex((other) => other.result === one.result) === i);
  const whole = (of: (one: Loss) => number) => results.reduce((some, one) => some + of(one), 0);
  const [other, bad] = [whole((one) => one.other), whole((one) => one.bad)];
  const { build } = losses[0]!;
  return (
    <section className="losses" id="losses" aria-labelledby="losses-title">
      <div className="wrap">
        <div className="gains__head">
          <div id="losses-title">
            <Rise text={`${thousands(nothing)} of ${thousands(all)} losses\ncost nothing.`} />
          </div>
          <Reveal>
            <p>Servers that the machine had borrowed were lost on purpose, which one and when drawn by lot, with programs on every processor. After each, every line that every program wrote was held against a run without a loss.</p>
          </Reveal>
        </div>
        <ul className="losses__kinds">
          {losses.map((one, i) => (
            <Kind key={i} of={one} />
          ))}
        </ul>
        <p className="gains__note">
          {other ? `${thousands(other)} programs that went on said other than without a loss. ` : 'No program that went on said a line other than without a loss. '}
          Of {thousands(whole((one) => one.files))} files that the machine had confirmed, {thousands(whole((one) => one.files_lost))} were lost. {bad > 0 && `In ${thousands(bad)} of the losses something was not as it should be; the results say what. `}
          Measured on {day(build.day)}, on {on(build)}, with {which(build)}.
        </p>
        {metal?.losses && (
          <div className="homes">
            <h3>The same on physical servers</h3>
            <ul className="losses__kinds">
              {metal.losses.map((one, i) => (
                <Kind key={i} of={one} />
              ))}
            </ul>
            <p className="gains__note">
              In no sum above. Measured on {day(metal.losses[0]!.build.day)}, on {on(metal.losses[0]!.build)}, with {which(metal.losses[0]!.build)}.
            </p>
          </div>
        )}
        <Homes />
      </div>
    </section>
  );
}

function Kind({ of }: { of: Loss }) {
  const came = CAME.filter(([name]) => of[name] > 0);
  const how = `${of.at_once > 1 ? `${many(of.at_once)} servers at the same moment` : 'one server at a time'}, ${of.reset ? 'reset as if the power had failed' : of.at_once > 1 ? 'their vmms killed' : 'its vmm killed'}`;
  return (
    <li>
      <h3>{KINDS[of.kind] ?? of.kind}</h3>
      <p className="losses__how">{how}</p>
      <div className="losses__came" aria-hidden>
        {came.map(([name]) => (
          <i key={name} style={{ flexGrow: of[name] }} data-is={name} />
        ))}
      </div>
      <dl className="num">
        {came.map(([name, said]) => (
          <div key={name}>
            <dt>{said}</dt>
            <dd>{of[name]}</dd>
          </div>
        ))}
      </dl>
      <p>
        Of {of.losses}. The longest silence of a connection from outside was {of.silence} s.
      </p>
    </li>
  );
}

/** What else was measured, one line for each that has its result. */
export function Checked() {
  const { memory, secret, order, moves, asked, rules } = measured;
  const gib = (mib: number) => `${(mib / 1024).toFixed(1)} GiB`;
  const said: [Numbers | null, (n: (name: string) => number) => [string, string]][] = [
    [memory, (n) => [gib(n('machine mib')), `of memory in one machine, where the largest server has ${gib(n('largest server mib'))}. ${gib(n('filled mib'))} were written and read back: ${thousands(n('wrong'))} words wrong. No server held more than ${gib(n('most held mib'))} of it.`]],
    [secret, (n) => [`${thousands(n('word seen'))} times`, `was a word from the machine’s memory seen in ${thousands(n('packets'))} packets between the servers. On a line left open for comparison it was found.`]],
    [order, (n) => [`${thousands(n('forbidden'))} times`, `did ${thousands(n('turns'))} small races between processors of different servers end in an order that x86 forbids.`]],
    [moves, (n) => [`${thousands(n('processors moved'))} moves`, `of processors while every write was checked: ${thousands(n('not as they should be'))} of ${thousands(n('machines'))} machines not as they should be.`]],
    [asked, (n) => [`${thousands(n('done'))} of ${thousands(n('asked'))}`, `things that any machine can be asked for were done: captured, hibernated, resized, moved and more. ${thousands(n('refused'))} were refused, ${thousands(n('not as they should be'))} were not as they should be.`]],
    [rules, (n) => [`${thousands(n('states'))} states`, 'of a page and its tables among servers, added up over many small programs, each gone through by the tests.']],
  ];
  const there = said.filter((one): one is [Numbers, (typeof one)[1]] => !!one[0]);
  if (!there.length) return null;
  return (
    <ul className="checked">
      {there.map(([from, tell]) => {
        const [title, words] = tell((name) => number(from, name));
        return (
          <li key={words}>
            <h3 className="num">{title}</h3>
            <p>{words}</p>
            <small>
              {day(from.build.day)}, with {which(from.build)}
            </small>
          </li>
        );
      })}
    </ul>
  );
}
