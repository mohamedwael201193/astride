import { useEffect, useMemo, useRef, useState } from 'react';

import json from '../data/games.json';
import { day } from '../lib/build';
import { Lit } from '../ui/Lit';
import { boardAt, lampsOf, place } from './board';
import { type Game, type Games, gameOf, type Look, lookAt, nobodys, seenAt, seenIn, thoughtAt } from './games';
import './kill.css';

const games = json as unknown as Games | null;
const quiet = () => matchMedia('(prefers-reduced-motion: reduce)').matches;
const millions = (many: number) => `${(many / 1e6).toFixed(1)} million`;
/** After the mate nothing is left to see but the server coming back: that goes by faster, and the page says so. */
const FASTER = 8;

/** The first thing on the page: a computer on four servers plays, and the visitor pulls a plug under it. */
export const Kill = () => (games ? <Table games={games} /> : null);
export const isThere = !!games;

function Table({ games }: { games: Games }) {
  const [game, setGame] = useState<Game>(() => nobodys(games));
  // A link may begin later in the game: /?at=19 is its last thought.
  const [t, setT] = useState(() => Number(new URLSearchParams(typeof location === 'undefined' ? '' : location.search).get('at')) || 0);
  const [begun, setBegun] = useState(false);
  const host = useRef<HTMLElement>(null);
  const seen = useRef(false);
  const last = game.looks.at(-1)!;
  const mated = useMemo(() => game.looks.find((look) => look.moves === games.moves.length)?.t ?? last.t, [game, games, last]);
  const over = t >= last.t;

  useEffect(() => {
    const watch = new IntersectionObserver(([one]) => (seen.current = !!one?.isIntersecting));
    watch.observe(host.current!);
    return () => watch.disconnect();
  }, []);
  useEffect(() => {
    if (!begun && quiet()) return;
    let [frame, before] = [0, performance.now()];
    const goes = (now: number) => {
      // A tab that was away does not leap on.
      const by = Math.min(0.1, (now - before) / 1000);
      before = now;
      if (seen.current) setT((at) => Math.min(last.t, at + by * (at > mated + 2 ? FASTER : 1)));
      frame = requestAnimationFrame(goes);
    };
    frame = requestAnimationFrame(goes);
    return () => cancelAnimationFrame(frame);
  }, [begun, last.t, mated]);

  const look = lookAt(game, t);
  const pulled = game.pulled !== null && t >= game.pulled;
  const isMate = look.moves === games.moves.length;
  const pull = (server: number) => {
    const next = gameOf(games, server, Math.min(3, thoughtAt(games, look)));
    if (!next || pulled || isMate) return;
    setBegun(true);
    setGame(next);
    setT(next.pulled!);
  };
  const again = () => {
    setBegun(true);
    setGame(nobodys(games));
    setT(0);
  };
  const says = tells(games, game, look, pulled, isMate, t);

  return (
    <section className="kill" id="top" data-ground="night" aria-labelledby="kill-title" ref={host}>
      <div className="wrap kill__in">
        <div className="kill__words">
          <Lit as="h1" id="kill-title" lines={['Kill this', 'computer.']} warm now />
          <p>It is one Linux machine, running on four real servers at once, and it is about to beat you at chess. Pull a plug while it thinks. It slows down, and makes its move.</p>
        </div>
        <figure className="kill__board">
          <Squares moves={games.moves} many={look.moves} />
          <figcaption>A real game, recorded {day(games.day)}</figcaption>
        </figure>
        <div className="kill__do">
          <ol className="kill__servers" aria-label="The four servers under it">
            {games.names.map((name, server) => (
              <Server key={name} name={name} server={server} look={look} pull={pull} may={!pulled && !isMate} />
            ))}
          </ol>
          <p className="kill__says" role="status">
            {says}
          </p>
          <p className="kill__speed num">
            <b>{millions(seenAt(game, t))}</b> positions looked at for this move{pulled && !look.thinks && whole(games, game, look)}
          </p>
          {/* Its place is kept, so that nothing moves as the game ends. */}
          <button className="btn btn--live" onClick={again} data-hidden={!isMate || undefined} disabled={!isMate}>
            {game.server === null ? 'Again, and pull one' : 'Pull another'}
          </button>
          <p className="kill__note">
            Ten real games on {games.where}, and a server really reset in nine of them. Your press picks the game in which that plug was pulled.{' '}
            {isMate && !over && t > mated + 2 && <b>Shown {FASTER} times as fast now.</b>} <a className="link" href="#losses">All other losses</a>
          </p>
        </div>
      </div>
    </section>
  );
}

function Server({ name, server, look, pull, may }: { name: string; server: number; look: Look; pull: (server: number) => void; may: boolean }) {
  const is = look.servers[server];
  const here = look.engines.filter(([on]) => on === server);
  const isOut = is === 'o' || is === 'c';
  return (
    <li className="srv" data-is={is}>
      <span className="srv__name">
        {name}
        <small>{!server ? 'home' : isOut ? 'dark' : 'borrowed'}</small>
      </span>
      <span className="srv__thinks" aria-label={here.length ? `${here.length} of its eight engines think here` : 'none of its engines is here'}>
        {here.map(([, , of], i) => (
          <i key={i} data-thinks={look.thinks || undefined}>
            {(look.thinks && of?.slice(0, 4)) || '····'}
          </i>
        ))}
      </span>
      {server ? (
        <button className="srv__plug" onClick={() => pull(server)} disabled={!may} aria-label={`Pull the plug of ${name}`}>
          {isOut ? 'Out' : 'Kill'}
        </button>
      ) : (
        <span className="srv__home">no plug: it holds the rest</span>
      )}
    </li>
  );
}

function tells(games: Games, game: Game, look: Look, pulled: boolean, isMate: boolean, t: number) {
  if (game.server === null) return isMate ? 'Checkmate, and nobody touched a plug. Go again and stop it.' : look.thinks ? 'It thinks, on all four. Three of them have a plug.' : 'You take a pawn that you should have left.';
  const name = games.names[game.server]!;
  if (!pulled) return '';
  const since = t - game.pulled!;
  if (game.back !== null && since >= game.back) return `Checkmate. ${name} has started again and lends once more, ${Math.round(game.back)} s after you killed it.${game.up ? ` Its own uptime: ${clock(game.up[0])} before, ${clock(game.up[1])} now. The computer never restarted.` : ''}`;
  if (isMate) return `Checkmate, with ${name} dark. ${name} is starting again.`;
  if (since < 1) return `${name} has no power.`;
  const had = lookAt(game, game.pulled! - 0.2).engines.filter(([on]) => on === game.server).length;
  const go = ['No engine was there: all of them go on.', 'Its engine is at home now, and goes on from where it was.', 'Its two engines are at home now, and go on from where they were.'][had] ?? 'Its engines are at home now, and go on from where they were.';
  return look.thinks ? `${name} is dark. ${go}` : `${name} is dark. It made its move.`;
}
/** The same thought in the game that nobody disturbed, to hold it against. */
function whole(games: Games, game: Game, look: Look) {
  const thought = Math.floor((look.moves - games.begun) / 2);
  const usual = seenIn(nobodys(games), games.begun, thought);
  return thought >= game.thought && usual ? `, and ${millions(usual)} where nobody pulled a plug` : '';
}
const clock = (seconds: number) => (seconds < 120 ? `${Math.round(seconds)} s` : seconds < 7200 ? `${Math.round(seconds / 60)} min` : `${(seconds / 3600).toFixed(1)} h`);

const S = 9;
/** Eight by eight, in lamps: the last move glows. */
function Squares({ moves, many }: { moves: string[]; many: number }) {
  const board = useMemo(() => boardAt(moves, many), [moves, many]);
  const move = moves[many - 1];
  return (
    <svg className="squares" viewBox={`0 0 ${8 * S} ${8 * S}`} role="img" aria-label={`A chess board after ${many} moves. The last was ${move}.`}>
      {Array.from({ length: 64 }, (_, i) => {
        const [x, y] = [i % 8, i >> 3];
        const name = `${'abcdefgh'[x]}${8 - y}`;
        return <rect key={i} x={x * S} y={y * S} width={S} height={S} className="sq" data-dark={(x + y) % 2 || undefined} data-last={move && (move.slice(0, 2) === name || move.slice(2, 4) === name) ? true : undefined} />;
      })}
      {Object.entries(board).map(([square, piece]) => {
        const [x, y] = place(square);
        return <path key={square + piece} className="piece" data-side={piece === piece.toUpperCase() ? 'you' : 'it'} data-moved={move?.slice(2, 4) === square || undefined} d={lampsOf(piece).map(([px, py]) => `M${x * S + px + 0.08} ${y * S + py + 0.08}h.84v.84h-.84z`).join('')} />;
      })}
    </svg>
  );
}
