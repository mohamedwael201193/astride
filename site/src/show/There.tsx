import { day, many } from '../lib/build';
import { thousands } from '../lib/use';
import { Flat, rowsOf } from '../machine/Flat';
import { database, row } from '../proof/proofs';
import { click, ping } from '../sound/pings';
import { Valve } from '../ui/Dots';
import { Raw } from '../ui/Code';
import { Show, Window } from './Window';
import { usePasses, useTape } from './tape';

/** How long each of the forty seconds is looked at. */
const EACH = 1.15;

/** What clients of a database saw confirmed, and what is there, after each loss. */
export function There() {
  const of = database?.[0];
  const many_ = of?.steps.length ?? 1;
  const [box, tape] = useTape(many_ * EACH - 0.1, 4);
  const at = Math.min(many_ - 1, Math.floor(tape.t / EACH));
  usePasses(tape.t, Array.from({ length: many_ - 1 }, (_, i) => [(i + 1) * EACH, () => (click(true), ping(i % 8, 0.5))]));
  if (!of) return null;
  const { steps, build } = of;
  const step = steps[at]!;
  const each = build.each ?? 2;
  // In the first half of a step the server is dark, and then it is back.
  const isDark = !!step.lost && (tape.t - at * EACH < EACH * 0.6 || !tape.goes);
  const lost = step.lost && isDark ? row(step.lost.server) : -1;
  const power = steps.some((one) => one.lost?.how === 'power');
  return (
    <Show
      id="database"
      title={of.right === of.losses ? ['What was confirmed', 'is there.'] : [`After ${of.right} of ${of.losses} losses`, 'all of it was there.']}
      words={`PostgreSQL ${of.version} moves money for ${of.clients} clients outside. ${many(of.losses)[0]!.toUpperCase() + many(of.losses).slice(1)} times a server under it ${power ? 'loses its power' : 'is reset'}. The database is not told, and not started again.`}
      more={<a className="link" href="/results#database">How it was counted</a>}
    >
      <Window
        name={`PostgreSQL ${of.version}`}
        tape={tape}
        box={box}
        foot={
          <>
            Recorded {day(build.day)}, on {many(build.servers)} {build.physical ? 'physical' : 'virtual'} servers. <Raw file={of.file} />
          </>
        }
      >
        <div className="there">
          <div className="there__top">
            <Flat
              cpus={Math.min(8, build.servers * each)}
              of={rowsOf((cpu) => (cpu >> 2 === lost ? 0 : cpu >> 2), build.servers, 8)}
              dark={lost < 0 ? [] : [lost]}
              says={`A drawing: the machine of the database on ${many(build.servers)} servers${lost < 0 ? '' : `, with ${step.lost!.server} dark`}`}
            />
            <dl className="there__numbers num">
              <div>
                <dd>{thousands(step.of)}</dd>
                <dt>transactions that a client saw confirmed</dt>
              </div>
              <div data-bad={!step.good || undefined}>
                <dd>{thousands(step.rows)}</dd>
                <dt>rows in the database, one for each</dt>
              </div>
            </dl>
          </div>
          <p className="there__says">
            {step.lost ? `Loss ${step.name}: ${step.lost.server} ${step.lost.how === 'power' ? 'lost its power' : 'was reset'} ${step.lost.at} s into these forty. ` : 'Forty seconds without a loss. '}
            {step.good ? (at === many_ - 1 ? `Every sum is right, and ${of.broken ? thousands(of.broken) : 'no'} connections broke.` : 'All of it is there.') : 'NOT ALL WAS AS IT SHOULD BE: the raw file says what.'}
          </p>
          <div className="there__steps" role="group" aria-label="Which forty seconds">
            {steps.map((one, i) => (
              <button key={one.name} aria-pressed={i === at} data-past={i <= at || undefined} onClick={() => tape.seek(i * EACH + 0.05)} aria-label={one.lost ? `Loss ${one.name}, of ${one.lost.server}` : 'Before any loss'}>
                <Valve lit={i <= at} />
                {one.lost ? one.name : '0'}
              </button>
            ))}
          </div>
        </div>
      </Window>
    </Show>
  );
}
