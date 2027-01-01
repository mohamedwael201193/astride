import { useEffect, useMemo, useState } from 'react';

import { type Games, gameOf } from '../kill/games';
import { day, many } from '../lib/build';
import { late } from '../lib/late';
import { useNarrow, useNear } from '../lib/use';
import { Raw } from '../ui/Code';
import { Show, Window } from '../show/Window';
import { useTape } from '../show/tape';
import { closely } from './closely';
import './moment.css';

const cap = (word: string) => word[0]!.toUpperCase() + word.slice(1);
const [BEFORE, AFTER] = [2, 3.6];
const [W, ROW, LEFT] = [720, 46, 96];
const x = (at: number) => LEFT + ((at + BEFORE) / (BEFORE + AFTER)) * (W - LEFT);

/** Half a second of a recorded game, as its eight engines went through it. */
export function Moment() {
  const [near, isNear] = useNear<HTMLDivElement>();
  const [games, setGames] = useState<Games>();
  const [server, setServer] = useState(2);
  const narrow = useNarrow();
  useEffect(() => {
    if (isNear) void late(() => import('../data/games.json')).then((all) => setGames(all.default as unknown as Games), () => {});
  }, [isNear]);
  const game = games && gameOf(games, server, 2);
  const drawn = useMemo(() => game && closely(game, BEFORE, AFTER), [game]);
  const [box, tape] = useTape(BEFORE + AFTER, 5);
  const now = tape.t - BEFORE;
  const moved = drawn?.rows.filter((row) => row.was === server).length ?? 0;
  const name = games?.names[server] ?? '';
  return (
    <div ref={near}>
      <Show
        id="closely"
        title={['The moment of a loss,', 'looked at closely.']}
        words={
          <>
            {drawn ? cap(many(drawn.rows.length)) : 'Its'} engines think about one move, and the red line is the button. {drawn && `For ${drawn.silence.toFixed(1)} s nobody is answered. `}Then all of them go on from where they were. {drawn ? cap(many(moved)) : 'Those'} of them {moved === 1 ? 'is' : 'are'} at home now, and {moved === 1 ? 'shares' : 'share'} what home has with those that were there: that is all that it costs.
          </>
        }
        more={
          <a className="link" href="/docs/lots#when-a-server-is-gone">
            What home does in that time
          </a>
        }
      >
        <Window
          name="The engines, and one loss"
          tape={tape}
          box={box}
          tabs={
            <div className="window__tabs" role="group" aria-label="Which server is lost">
              {[1, 2, 3].map((one) => (
                <button key={one} aria-pressed={one === server} onClick={() => (setServer(one), tape.again())}>
                  worker-{one}
                </button>
              ))}
            </div>
          }
          foot={
            <>
              {games ? `Recorded ${day(games.day)}, on ${games.where}, five looks a second. ` : ''}
              <Raw file="worker/try/halves/results/games.jsonl.gz" />
            </>
          }
        >
          <svg className="closely" viewBox={`0 0 ${W} ${ROW * 8 + 66}`} role="img" aria-label={`What each of its engines got done in each fifth of a second. ${name} is lost, for ${drawn?.silence.toFixed(1) ?? ''} seconds nobody is answered, and then all of them go on.`}>
            {drawn?.rows.map((row, i) => (
              <g key={i} transform={`translate(0 ${i * ROW + 6})`} data-lost={row.was === server || undefined}>
                {i % 2 === 0 && (
                  <text x="0" y="48">
                    {row.was ? (narrow ? `w-${row.was}` : `worker-${row.was}`) : 'home'}
                  </text>
                )}
                {row.pieces
                  .filter((piece) => piece.from <= now)
                  .map((piece) => {
                    const [from, to] = [x(piece.from), x(Math.min(piece.to, now))];
                    const high = piece.silent ? 0 : 3 + piece.rate * (ROW - 12);
                    return piece.silent ? (
                      <path key={piece.from} className="closely__silent" d={`M${from} ${ROW - 8}H${to}`} />
                    ) : (
                      <rect key={piece.from} className="closely__did" data-home={row.was === server && piece.on === 0 ? '' : undefined} x={from + 0.5} width={Math.max(0, to - from - 1)} y={ROW - 7 - high} height={high} />
                    );
                  })}
              </g>
            ))}
            {now >= 0 && <path className="closely__cut" d={`M${x(0)} 0V${ROW * 8 + 26}`} />}
            {now >= 0 && (
              <text x={x(0) - 8} y={ROW * 8 + 24} textAnchor="end" className="closely__word">
                the button
              </text>
            )}
            {drawn && now >= drawn.silence && (
              <text x={x(0) + 8} y={ROW * 8 + 24} className="closely__word">
                {drawn.silence.toFixed(2)} s without an answer
              </text>
            )}
            <path className="closely__line" d={`M${LEFT} ${ROW * 8 + 34}H${W}`} />
            {[-2, -1, 0, 1, 2, 3].map((at) => (
              <text key={at} x={x(at)} y={ROW * 8 + 56} textAnchor={at === -2 ? 'start' : 'middle'} className="closely__at">
                {at > 0 ? `+${at}` : at} s
              </text>
            ))}
          </svg>
        </Window>
      </Show>
    </div>
  );
}
