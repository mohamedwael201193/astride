import { day, many } from '../lib/build';
import { thousands, useNarrow } from '../lib/use';
import { held as all, together, type Held, type Round } from '../proof/proofs';
import { click, ping } from '../sound/pings';
import { Raw } from '../ui/Code';
import { Show, Window } from './Window';
import { usePasses, useTape } from './tape';

/** How long it is looked at before the home dies and after the machine answers again, in seconds; and how much slower the silence goes by, which is over in the blink of an eye. */
const [BEFORE, AFTER, SLOWER] = [3, 4, 4];
/** Where everything stands: the clients beside the servers, or on a phone above them. */
const WIDE = { box: '0 0 720 300', client: (i: number) => ({ x: 20, y: 44 + i * 52, w: 108, h: 36 }), old: { x: 520, y: 44, w: 180, h: 70 }, next: { x: 520, y: 192, w: 180, h: 70 }, wire: (i: number, back: boolean) => `M128 ${62 + i * 52}H${300 - i * 12}V${(back ? 206 : 58) + i * 13}H520` };
const TALL = { box: '0 0 366 330', client: (i: number) => ({ x: 2 + i * 92, y: 2, w: 84, h: 36 }), old: { x: 2, y: 240, w: 172, h: 86 }, next: { x: 192, y: 240, w: 172, h: 86 }, wire: (i: number, back: boolean) => `M${44 + i * 92} 38V${110 + i * 24}H${(back ? 242 : 52) + i * 24}V240` };

/** What a moment of one round shows: who is home, who is dark, and for how long nobody was answered. */
export function momentOf(round: Round, t: number) {
  const silence = round.runs * SLOWER;
  const isDead = t >= BEFORE;
  const isBack = t >= BEFORE + silence;
  return { isDead, isBack, waited: !isDead ? 0 : isBack ? round.runs : (t - BEFORE) / SLOWER, long: BEFORE + silence + AFTER };
}

/** The home itself dies with connections open to the machine. Nothing is here until it was measured. */
export function Home({ held = all?.[0] ?? null }: { held?: Held | null }) {
  return held?.rounds.length ? <Dies of={held} /> : null;
}

function Dies({ of }: { of: Held }) {
  // The one in the middle by how long it took, as the numbers beside it say.
  const round = [...of.rounds].sort((a, b) => a.runs - b.runs)[of.rounds.length >> 1]!;
  const [box, tape] = useTape(momentOf(round, 0).long);
  const now = momentOf(round, tape.t);
  usePasses(tape.t, [
    [BEFORE, () => click(true)],
    [BEFORE + round.runs * SLOWER, () => [0, 2, 4, 6].forEach((note) => ping(note, 0.8))],
  ]);
  const good = of.went === of.open && !of.wrong && !of.missing;
  const lines = Array.from({ length: round.went }, (_, i) => i);
  const where = useNarrow() ? TALL : WIDE;
  return (
    <Show
      id="home-dies"
      title={good ? ['The home itself dies.', 'The connections go on.'] : ['The home itself dies.', `${of.went} of ${of.open} connections go on.`]}
      words={
        <>
          With <code>vx machine keep --hold</code> an answer leaves the machine only once another server has written down what the machine was at. So nobody has heard anything that would have to be taken back. It costs time: with every processor at work an answer took {of.each} ms at the middle, and {of.alone} ms without that.
          {together && together.went === together.times && !together.missing && !together.wrong && (
            <>
              {' '}
              And when {many(together.build.servers)} of {many(together.build.servers)} servers lost everything in their memory at the same moment, {many(together.times)} times, it went on once they were back: every client was answered after {together.after} s at the middle, and nothing confirmed was missing. <Raw file={together.file} />
            </>
          )}
        </>
      }
      more={<a className="link" href="/docs/lots#if-home-is-lost">What it costs, and where it ends</a>}
    >
      <Window
        name="vx machine keep --hold"
        tape={tape}
        box={box}
        foot={
          <>
            Recorded {day(of.build.day)}, on {many(of.build.servers)} {of.build.physical ? 'physical' : 'virtual'} servers; the silence goes by four times as slow. <Raw file={of.file} />
          </>
        }
      >
        <div className="held">
          <svg viewBox={where.box} role="img" aria-label={`A drawing: ${many(round.went)} connections from a client to the machine. ${now.isBack ? `The machine answers on ${round.on}, and the connections are the same.` : now.isDead ? 'Its home is dark, and the client waits.' : `The machine answers from its home, ${round.home}.`}`}>
            {lines.map((i) => {
              const d = where.wire(i, now.isBack);
              const at = where.client(i);
              return (
                <g key={i}>
                  <path className="held__wire" d={d} />
                  {(!now.isDead || now.isBack) && <path className="held__run" d={d} style={{ strokeDashoffset: -Math.round(tape.t * 60) }} />}
                  <rect className="held__box" x={at.x} y={at.y} width={at.w} height={at.h} />
                  <text x={at.x + at.w / 2} y={at.y + 24} textAnchor="middle">
                    client {i + 1}
                  </text>
                </g>
              );
            })}
            {[
              { name: round.home, at: where.old, is: now.isDead ? 'dark' : 'home' },
              { name: round.on, at: where.next, is: now.isBack ? 'home' : 'waits' },
            ].map(({ name, at, is }) => (
              <g key={name}>
                <rect className="held__box" data-is={is} x={at.x} y={at.y} width={at.w} height={at.h} />
                <text x={at.x + at.w / 2} y={at.y + 31} textAnchor="middle">
                  {name}
                </text>
                <text x={at.x + at.w / 2} y={at.y + 55} textAnchor="middle" style={is === 'home' ? { fill: 'var(--ink)' } : undefined}>
                  {is === 'home' ? 'the machine is here' : is === 'dark' ? 'gone for good' : 'another server'}
                </text>
              </g>
            ))}
          </svg>
          <div className="held__now">
            <p>{now.isBack ? `It answers on ${round.on}, under its own address. The connections are the same.` : now.isDead ? `${round.home} ${of.cut ? 'has no power' : 'is gone'}, with ${round.away} of ${round.of} processors away. The clients wait.` : 'Every answer waits until another server knows of it, and comes.'}</p>
            <b className="num">
              {now.waited.toFixed(2)}
              <small> s without an answer</small>
            </b>
          </div>
          <dl className="num">
            {(
              [
                ['homes taken away', of.rounds.length],
                ['connections went on', `${of.went} of ${of.open}`],
                ['answers in all', thousands(of.answers)],
                ['of them wrong', of.wrong],
                ['confirmed and missing', of.missing],
                ['the last client was answered after', `${of.after} s`],
              ] as const
            ).map(([what, value]) => (
              <div key={what}>
                <dt>{what}</dt>
                <dd>{value}</dd>
              </div>
            ))}
          </dl>
        </div>
      </Window>
    </Show>
  );
}
