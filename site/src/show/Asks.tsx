import json from '../data/asks.json';
import { day, many } from '../lib/build';
import { Flat, type State } from '../machine/Flat';
import { CPUS, lenderOf, SERVERS } from '../machine/state';
import { Raw } from '../ui/Code';
import { Show, Window } from './Window';
import { useTape } from './tape';

const cap = (word: string) => word[0]!.toUpperCase() + word.slice(1);
type Ask = { build: { day: string; servers: number; each: number }; lines: string[] };
const asks = json as unknown as { refused: Ask; made: Ask } | null;
/** Of what it printed, the lines that answer the question. */
const answers = (lines: string[]) => lines.filter((line) => /error|why|Phase|Worker|Processors|Lent/.test(line)).map((line) => (line.length > 150 ? `${line.slice(0, line.indexOf(';', 60) + 1)} …` : line));

/** When what is printed: the command letter by letter, and then a line at a time. */
const [TYPES, FIRST, SECOND] = [1.3, 1.9, 4.6];
function Printed({ of, lines, t, from, name }: { of: string; lines: string[]; t: number; from: number; name: string }) {
  const typed = Math.max(0, Math.min(1, (t - from) / TYPES));
  return (
    <div className="says mono" role="group" aria-label={name}>
      <h3>{name}</h3>
      <span data-is="asked" data-now={typed > 0 && typed < 1 ? '' : undefined}>
        $ {of.slice(2, 2 + Math.round((of.length - 2) * typed))}
      </span>
      {lines.map((line, i) => (
        <span key={i} data-is={/error/.test(line) ? 'error' : /Lent/.test(line) ? 'lent' : undefined} style={{ visibility: t >= from + TYPES + 0.4 + i * 0.3 ? 'visible' : 'hidden' }}>
          {line}
        </span>
      ))}
    </div>
  );
}

/** The same request, asked of both. */
export function Asks() {
  const [box, tape] = useTape(9.5);
  if (!asks) return null;
  const { refused, made } = asks;
  const { t } = tape;
  // So many as the command asked for.
  const asked = Number(/--cpus (\d+)/.exec(made.lines[0]!)?.[1] ?? CPUS);
  const lit = SECOND + TYPES + 1.5;
  const here = Math.max(0, Math.min(SERVERS, Math.floor((t - lit) / 0.35) + 1));
  const of = Array.from({ length: SERVERS }, (_, server) => Array.from({ length: CPUS }, (_, cpu): State => (server < here && lenderOf(cpu) === server ? 'runs' : 'sleeps')));
  return (
    <Show
      id="asks"
      title={[`${cap(many(asked))} processors,`, `where a server has ${many(made.build.each)}.`]}
      words={`virtax refuses a machine that no server has room for. This fork gives it a home, and lends it the rest from the ${many(made.build.servers - 1)} others.`}
      more={<a className="link" href="/docs/start">How to ask for one</a>}
    >
      <Window
        name="The same request, twice"
        tape={tape}
        box={box}
        foot={
          <>
            What both printed. virtax: {many(refused.build.servers)} virtual servers of {many(refused.build.each)} processors, {day(refused.build.day)}.{' '}
            <Raw file="worker/try/halves/results/refused.txt" /> This fork: {many(made.build.servers)} of {many(made.build.each)}, {day(made.build.day)}.{' '}
            <Raw file="worker/try/halves/results/made.txt" />
          </>
        }
      >
        <div className="asks">
          <div className="asks__two">
            <Printed name="virtax 0.1.30, as released" of={refused.lines[0]!} lines={answers(refused.lines)} t={t} from={0.2} />
            <Printed name="this fork" of={made.lines[0]!} lines={answers(made.lines)} t={t} from={SECOND - (FIRST - 1.9)} />
          </div>
          <Flat of={of} says={here ? `A drawing: one machine on ${many(here)} servers` : 'A drawing: servers, and no machine on them'} home={here ? 0 : -1} />
        </div>
      </Window>
    </Show>
  );
}
