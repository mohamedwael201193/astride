import { type ReactNode, type RefObject, useEffect, useMemo, useState } from 'react';

import { day, many } from '../lib/build';
import { HOME, name as nameOf } from '../machine/state';
import { BUTTON, inBox, rowY } from '../machine/size';
import { click } from '../sound/pings';
import { Lit } from '../ui/Lit';
import { Plate } from '../ui/Plate';
import { boardAt, lampsOf, place } from './board';
import { type Look, rateAt, slower, thoughtLine } from './games';
import type { Live, Said } from './live';
import { FASTER, type Head, type Play, type Recorded } from './play';
import type { Source, Told } from './source';
import './kill.css';

const millions = (count: number) => (count / 1e6).toFixed(1);
/** How the computer is shown: a picture of it until the scene is here, the scene, or flat where there can be none. */
export type Shown = 'still' | 'live' | 'flat';
const CAPS = [1, 2, 3].map((row) => ({ row, ...inBox(BUTTON.x, rowY(row) + BUTTON.y, BUTTON.z + 0.25) }));

export type Picks = { from: string | null; to: string[]; press: (square: string) => void };

/** The first thing on the page: a computer plays chess on four servers, and the visitor kills one of them. First as it was recorded; where the servers are there, also as it is now. */
export function Kill({ play, live, isNow, turns, picks, shown, box, caps }: { play: Play; live: Live | null; isNow: boolean; turns: (now: boolean) => void; picks: Picks; shown: Shown; box: RefObject<HTMLDivElement>; caps: (row: number, cap: HTMLButtonElement | null) => void }) {
  const { head } = play;
  const source: Source = isNow && live ? live : play;
  const [told, setTold] = useState<Told>(() => source.told());
  useEffect(() => source.hears(setTold), [source]);
  const { look, pulled, mate } = told;
  const may = told.live ? live!.said().may : pulled === null && !mate;
  const pull = (server: number) => may && source.pull(server);
  const isDark = (server: number) => look.servers[server] === 'o' || (told.silent && pulled === server);

  return (
    <section className="kill" id="top" aria-labelledby="kill-title" data-now={told.live || undefined}>
      <div className="wrap kill__in">
        <div className="kill__words">
          <Lit as="h1" id="kill-title" lines={['Kill this', 'computer.']} warm now />
          {told.live ? (
            <p>
              You play white<span>. Tap a piece, and then where it goes</span>. The red buttons are real: each resets that server at once<span>, and it takes about a minute to come back</span>.
            </p>
          ) : (
            <p>
              <span>It plays chess, on {many(head.names.length)} real servers at once. </span>Press a red button, and one of its servers goes dark. It slows down, and makes its move.
            </p>
          )}
        </div>

        <div className="computer" ref={box} data-shown={shown}>
          {shown === 'flat' ? (
            <Flatly told={told} names={head.names} pull={pull} may={may} picks={told.live ? picks : undefined} />
          ) : (
            <>
              <picture>
                <source media="(max-width: 700px)" srcSet="/computer-small.webp" />
                <img className="computer__still" src="/computer.webp" alt="" {...{ fetchpriority: 'high' }} />
              </picture>
              <span className="sr-only" role="img" aria-label={`A chess table, and across it a computer: four servers one over another, with eight glass valves on each. ${look.servers.includes('o') ? 'One server is dark. ' : ''}After ${look.moves} moves.`} />
              <ul aria-label="The servers that can be killed">
                {CAPS.map(({ row, left, top }) => (
                  <li key={row}>
                    <button ref={(cap) => caps(row, cap)} className="cap" style={{ left: `${left * 100}%`, top: `${top * 100}%` }} disabled={!may} data-out={isDark(row) || undefined} onClick={() => pull(row)} aria-label={`Kill ${nameOf(row)}`}>
                      <span aria-hidden>{isDark(row) ? 'Dead' : 'Kill'}</span>
                    </button>
                  </li>
                ))}
              </ul>
            </>
          )}
          {mate && (
            <p className="computer__mate" aria-hidden>
              Checkmate.
              {pulled !== null ? <small>{isDark(pulled) ? `with ${nameOf(pulled)} dark` : `and ${nameOf(pulled)} is back`}</small> : mate === 'machine' && <small>You won.</small>}
            </p>
          )}
        </div>

        <div className="kill__do">{told.live ? <Now live={live!} told={told} picks={picks} back={() => turns(false)} /> : <Recording play={play} may={may} pull={pull} live={live && (() => turns(true))} />}</div>
      </div>
    </section>
  );
}

function Recording({ play, may, pull, live }: { play: Play; may: boolean; pull: (server: number) => void; live: (() => void) | null }) {
  const { head } = play;
  const [told, setTold] = useState<Recorded>(() => play.told());
  useEffect(() => play.hears(setTold), [play]);
  const { pulled, mate } = told;
  return (
    <>
      <Plate>
        A real game, recorded {day(head.day)}
        {told.faster && !told.over && <b> · now {FASTER} times as fast</b>}
      </Plate>
      {/* It is read out once the visitor has done something: until then it would talk without end. */}
      <p className="kill__says" role={told.deaths ? 'status' : undefined}>
        {says(told, head)}
      </p>
      <Speed told={told} head={head} />
      <div className="kill__press">
        {mate ? (
          <button
            className="btn kill__main"
            onClick={() => {
              play.again();
              click(false);
            }}
          >
            {pulled === null ? 'Again, and kill one' : 'Kill another one'}
          </button>
        ) : (
          <button className="btn btn--red kill__main" onClick={() => pull(2)} aria-disabled={!may}>
            {may ? 'Kill a server' : `${nameOf(pulled ?? 2)} is dead`}
          </button>
        )}
        {live && (
          <button className="btn btn--line" onClick={live}>
            Play it live
          </button>
        )}
      </div>
      {live && <p className="kill__same">Live are the same servers, as they are now: your moves, and red buttons that really reset them.</p>}
      <p className="kill__note">
        {many(head.many)[0]!.toUpperCase() + many(head.many).slice(1)} games were recorded, and a server was really reset in {many(head.resets)} of them. Your press picks the game in which that one was. <a href="/results#losses">All the others that we killed</a>
      </p>
    </>
  );
}

/** The machine as it is now. */
function Now({ live, told, picks, back }: { live: Live; told: Told; picks: Picks; back: () => void }) {
  const said = live.said();
  const begins = () => {
    void live.begins();
    click(false);
  };
  if (said.gone)
    return (
      <>
        <Plate now>Live: nothing is heard</Plate>
        <p className="kill__says" role="status">
          The live machine has not answered for {Math.floor(said.unheard)} s. We do not know why. The recorded game is still here.
        </p>
        <button className="btn kill__main" onClick={back}>
          To the recorded game
        </button>
      </>
    );
  return (
    <>
      <Plate now>Live: the real servers, now</Plate>
      <p className="kill__says" role="status">
        {saysNow(said, told)}
      </p>
      <div className="speed">
        <p className="num">
          <b>{told.look.thinks ? millions(told.seen) : '–'}</b> million positions {said.thinks && !said.before ? 'looked at for this move' : 'looked at meanwhile'}
        </p>
        <p className="speed__rate num">{told.rate ? `${millions(told.rate)} million in a second` : told.silent ? 'Nobody is answered' : ' '}</p>
      </div>
      {said.can.length > 0 && <ByName said={said} picks={picks} live={live} />}
      <div className="kill__live">
        <button className="btn btn--line" onClick={begins} disabled={said.waits}>
          New game
        </button>
        <button className="btn btn--line" onClick={back}>
          The recorded game
        </button>
      </div>
      <p className="kill__note">
        {said.out
          ? `${said.out.mine ? 'You' : 'Somebody else'} killed ${said.out.name} ${Math.round(said.out.for)} s ago. The next can be killed once it lends again${said.back ? `: the last one took ${Math.round(said.back)} s` : ''}.${said.out.late ? ' This one takes longer than it should.' : ''}`
          : `${said.pulled.toLocaleString('en-US')} ${said.pulled === 1 ? 'server has' : 'servers have'} been killed under this machine so far. ${said.running ? `It has been running for ${clock(said.running)}.` : ''}`}
        {said.longest > 0 && ` The longest it was silent was ${said.longest} s.`}
      </p>
    </>
  );
}

/** The same move, from a list: for a keyboard, and for whoever cannot see the board. */
function ByName({ said, live, picks }: { said: Said; live: Live; picks: Picks }) {
  const [move, setMove] = useState('');
  return (
    <form
      className="byname"
      onSubmit={(event) => {
        event.preventDefault();
        if (move) void live.moves(move.slice(0, 2), move.slice(2, 4));
        setMove('');
        if (picks.from) picks.press(picks.from);
      }}
    >
      <label>
        Or by name{' '}
        <select value={said.can.includes(move) ? move : ''} onChange={(event) => setMove(event.target.value)}>
          <option value="">your move</option>
          {said.can.map((one) => (
            <option key={one} value={one}>
              {one.slice(0, 2)} to {one.slice(2, 4)}
            </option>
          ))}
        </select>
      </label>
      <button disabled={!said.can.includes(move) || said.waits}>Move</button>
    </form>
  );
}

function saysNow(said: Said, told: Told): string {
  if (said.no) return `That was not done: ${said.no}.`;
  if (said.out && told.silent) return `${said.out.name} has no power. Nobody is answered.`;
  if (said.unheard > 2) return `Nothing heard for ${Math.floor(said.unheard)} s.`;
  if (said.over) return said.over.how === 'checkmate' ? (said.over.won === 'you' ? 'Checkmate. You beat it.' : 'Checkmate. It beat you.') : `Nobody won: ${said.over.how}.`;
  if (said.before) return `It plays others as well. ${said.before} ${said.before === 1 ? 'game is' : 'games are'} before yours.`;
  if (said.thinks) return said.out ? `It thinks, without ${said.out.name}.` : 'It thinks, on all four. Kill one.';
  if (!told.there) return said.waits ? 'It lays the board.' : 'It is not your game yet. Begin a new one.';
  return said.check ? 'Check. Your move.' : said.out ? `Your move. ${said.out.name} is dark, and it plays on.` : 'Your move.';
}

const WAYS: Record<number, string> = { 9: 'You take a pawn that you should have left.', 11: 'You move your rook.', 13: 'Your bishop steps in.' };

function says(told: Recorded, head: Head): ReactNode {
  const { game, pulled, since, mate, look, over, there } = told;
  if (!there) return 'It is your opponent. Kill one of its servers, and see what it does.';
  if (pulled === null) {
    if (mate) return 'Checkmate, and nobody touched a button.';
    return look.thinks ? `It thinks, with ${many(look.engines.length)} engines on ${many(head.names.length)} servers. Kill one.` : (WAYS[look.moves + 1] ?? 'Your move.');
  }
  const name = head.names[pulled]!;
  if (over && game?.up) return `${name} is back, up for ${clock(game.up[1])} now and ${clock(game.up[0])} before. The computer never restarted.`;
  if (mate) return `It won, with ${name} dark.`;
  if (told.silent) return `${name} has no power. Nobody is answered.`;
  const rates = game && look.moves === head.begun + game.thought * 2 - 1 ? slower(game) : null;
  if (look.thinks && rates && since > rates.at) return `It thinks on, slower: ${millions(rates.after)} million positions in a second, and ${millions(rates.before)} before.`;
  if (look.thinks && since < 9) return `${name} is dark. What it was doing goes on at home.`;
  return look.thinks ? 'It thinks on, slower, with what is left.' : `It made its move without ${name}.`;
}
const clock = (seconds: number) => (seconds < 120 ? `${Math.round(seconds)} s` : seconds < 7200 ? `${Math.round(seconds / 60)} min` : `${(seconds / 3600).toFixed(1)} h`);

const [W, H, LONG, TOP] = [320, 54, 8.2, 20e6];
/** How many positions it looks at in a second, through one thought, and the same thought in the game that nobody disturbed. */
function Speed({ told, head }: { told: Recorded; head: Head }) {
  const { game, look, pulled } = told;
  // Between two thoughts the last one stays there to be seen.
  const thought = Math.max(1, look.thinks ? told.thought : Math.ceil((look.moves - head.begun) / 2));
  const line = useMemo(() => (game ? thoughtLine(game, head.begun, thought, 0.25) : []), [game, head, thought]);
  const began = useMemo(() => game?.looks.find((one) => one.moves === head.begun + thought * 2 - 1 && one.thinks)?.t ?? 0, [game, head, thought]);
  const now = look.thinks ? told.t - began : look.moves >= head.begun + thought * 2 ? LONG : 0;
  const x = (at: number) => (at / LONG) * W;
  const y = (rate: number) => H - (Math.min(rate, TOP) / TOP) * H;
  const some = line.filter(({ at }) => at <= now);
  const path = some.map(({ at, rate }, i) => `${i ? 'L' : 'M'}${x(at).toFixed(1)} ${y(rate).toFixed(1)}`).join('');
  const cut = game?.pulled != null && game.thought === thought && pulled !== null ? game.pulled - began : null;
  const before = game && cut !== null ? rateAt(game, game.pulled! - 0.1, 2) : 0;
  const after = game && cut !== null && told.since > 2 && look.thinks ? told.rate : 0;
  return (
    <div className="speed" data-cut={cut !== null || undefined}>
      <p className="num">
        <b>{told.seen ? millions(told.seen) : '–'}</b> million positions looked at for this move
      </p>
      <svg viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" aria-hidden>
        <path className="speed__floor" d={`M0 ${H}H${W}`} vectorEffect="non-scaling-stroke" />
        <path className="speed__area" d={path && `${path}L${x(some.at(-1)!.at).toFixed(1)} ${H}L${x(some[0]!.at).toFixed(1)} ${H}Z`} />
        <path className="speed__line" d={path} vectorEffect="non-scaling-stroke" />
        {cut !== null && <path className="speed__cut" d={`M${x(cut)} 0V${H}`} vectorEffect="non-scaling-stroke" />}
      </svg>
      <p className="speed__rate num">{after ? `${millions(after)} million in a second, and ${millions(before)} before` : told.rate ? `${millions(told.rate)} million in a second` : ' '}</p>
    </div>
  );
}

const S = 9;
/** Where there is no scene: the board in lamps, and the servers under it. The same game, and the same buttons. */
function Flatly({ told, names, pull, may, picks }: { told: Told; names: string[]; pull: (server: number) => void; may: boolean; picks?: Picks }) {
  const { look, moves } = told;
  return (
    <div className="flatly">
      <Squares moves={moves} many={look.moves} picks={picks} />
      <ol aria-label="The servers under it">
        {names.map((name, server) => {
          const isOut = look.servers[server] === 'o';
          const here = look.engines.filter(([on]) => on === server);
          return (
            <li key={name} className="srv" data-is={look.servers[server]}>
              <span className="srv__name">
                {name}
                <small>{server === HOME ? 'home' : isOut ? 'dark' : 'borrowed'}</small>
              </span>
              <Engines here={here} thinks={look.thinks} />
              {server === HOME ? (
                <span className="srv__home">no button: it holds the rest</span>
              ) : (
                <button className="srv__plug" onClick={() => pull(server)} disabled={!may} aria-label={`Kill ${name}`}>
                  {isOut ? 'Dead' : 'Kill'}
                </button>
              )}
            </li>
          );
        })}
      </ol>
    </div>
  );
}
const Engines = ({ here, thinks }: { here: Look['engines']; thinks: boolean }) => (
  <span className="srv__thinks" role="img" aria-label={here.length ? `${here.length} of its engines think here` : 'none of its engines is here'}>
    {here.map(([, , of], i) => (
      <i key={i} data-thinks={thinks || undefined}>
        {(thinks && of?.slice(0, 4)) || '····'}
      </i>
    ))}
  </span>
);

/** Eight by eight, in lamps: the last move glows. */
function Squares({ moves, many: made, picks }: { moves: string[]; many: number; picks?: Picks }) {
  const board = useMemo(() => boardAt(moves, made), [moves, made]);
  const move = moves[made - 1];
  return (
    <svg className="squares" viewBox={`0 0 ${8 * S} ${8 * S}`} role="img" aria-label={`A chess board after ${made} moves.${move ? ` The last was ${move}.` : ''}`}>
      {Array.from({ length: 64 }, (_, i) => {
        const [x, y] = [i % 8, i >> 3];
        const name = `${'abcdefgh'[x]}${8 - y}`;
        return <rect key={i} x={x * S} y={y * S} width={S} height={S} className="sq" onClick={picks && (() => picks.press(name))} data-to={picks?.to.includes(name) || undefined} data-dark={(x + y) % 2 || undefined} data-last={move && (move.slice(0, 2) === name || move.slice(2, 4) === name || picks?.from === name) ? true : undefined} />;
      })}
      {Object.entries(board).map(([square, piece]) => {
        const [x, y] = place(square);
        return <path key={square + piece} className="piece" data-side={piece === piece.toUpperCase() ? 'you' : 'it'} data-moved={move?.slice(2, 4) === square || undefined} d={lampsOf(piece).map(([px, py]) => `M${x * S + px + 0.08} ${y * S + py + 0.08}h.84v.84h-.84z`).join('')} />;
      })}
    </svg>
  );
}
