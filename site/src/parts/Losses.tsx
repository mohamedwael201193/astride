import { type Numbers, measured, number } from '../data/measured';
import { day, on, which } from '../lib/build';
import { thousands } from '../lib/use';
import { Reveal } from '../ui/Reveal';
import { Rise } from '../ui/Rise';

const KINDS = [
  ['compute', 'Programs that compute'],
  ['mixed', 'Programs that compute and write files'],
  ['kernel', 'Programs that are in the kernel most of the time'],
] as const;

/** What came of servers that were killed on purpose, those that ended the machine as large as the others. Nothing without its result. */
export function Losses() {
  const { lost } = measured;
  if (!lost) return null;
  const kinds = KINDS.filter(([kind]) => `${kind} losses` in lost);
  const all = kinds.reduce((sum, [kind]) => sum + number(lost, `${kind} losses`), 0);
  const bad = number(lost, 'not as they should be');
  return (
    <section className="losses" id="losses" aria-labelledby="losses-title">
      <div className="wrap">
        <div className="gains__head">
          <div id="losses-title">
            <Rise text={`A server was lost\n${thousands(all)} times.`} />
          </div>
          <Reveal>
            <p>
              Each time the vmm on one of them was killed, which one and when drawn by lot, with programs on every processor. Whether the machine goes on depends on what ran there.
            </p>
          </Reveal>
        </div>
        <ul className="losses__kinds">
          {kinds.map(([kind, title]) => (
            <Kind key={kind} title={title} of={(name) => number(lost, `${kind} ${name}`)} />
          ))}
        </ul>
        <p className="gains__note">
          {thousands(number(lost, 'files confirmed'))} files that the machine had confirmed were read back after: {thousands(number(lost, 'files lost'))} lost.{' '}
          {bad > 0 && `In ${thousands(bad)} of these losses something was not as it should be; the result says what. `}
          Measured on {day(lost.build.day)}, on {on(lost.build)}, with {which(lost.build)}.
        </p>
      </div>
    </section>
  );
}

function Kind({ title, of }: { title: string; of: (name: string) => number }) {
  const [losses, went, ended, stood] = [of('losses'), of('went on'), of('ended'), of('stood still')];
  return (
    <li>
      <h3>{title}</h3>
      <div className="losses__came" aria-hidden>
        <i style={{ flexGrow: went }} data-is="on" />
        <i style={{ flexGrow: ended }} data-is="ended" />
        <i style={{ flexGrow: stood }} data-is="stood" />
      </div>
      <dl className="num">
        <div>
          <dt>went on</dt>
          <dd>{went}</dd>
        </div>
        <div>
          <dt>ended</dt>
          <dd>{ended}</dd>
        </div>
        {stood > 0 && (
          <div>
            <dt>stood still</dt>
            <dd>{stood}</dd>
          </div>
        )}
      </dl>
      <p>
        Of {losses}. {went > 0 && `Where it went on, just the programs of the lost server ended in ${of('exactly those programs')} of ${went}, and it was silent for ${of('longest silence s')} s at the longest. `}
        {ended > 0 && `Where it ended, it did so within ${of('latest end s')} s.`}
      </p>
    </li>
  );
}

/** What else was measured, one line for each that has its result. */
export function Checked() {
  const { memory, secret, order, moves, rules } = measured;
  const gib = (mib: number) => `${(mib / 1024).toFixed(1)} GiB`;
  const said: [Numbers | null, (n: (name: string) => number) => [string, string]][] = [
    [memory, (n) => [gib(n('machine mib')), `of memory in one machine, where the largest server has ${gib(n('largest server mib'))}. ${gib(n('filled mib'))} were written and read back: ${thousands(n('wrong'))} words wrong. No server held more than ${gib(n('most held mib'))} of it.`]],
    [secret, (n) => [`${thousands(n('word seen'))} times`, `was a word from the machine’s memory seen in ${thousands(n('packets'))} packets between the servers. On a line left open for comparison it was found.`]],
    [order, (n) => [`${thousands(n('forbidden'))} times`, `did ${thousands(n('turns'))} small races between processors of different servers end in an order that x86 forbids.`]],
    [moves, (n) => [`${thousands(n('processors moved'))} moves`, `of processors while every write was checked: ${thousands(n('not as they should be'))} of ${thousands(n('machines'))} machines not as they should be.`]],
    [rules, (n) => [`${thousands(n('states'))} states`, 'of a page and its tables among servers, every one gone through by the tests.']],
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
