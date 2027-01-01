import { Flat, flat, type State } from '../machine/Flat';
import { CPUS, type Pose, SERVERS, story } from '../machine/state';

/** What each valve does in a moment of the story, in the words of the flat drawing. */
export function flatOf(pose: Pose): { of: State[][]; dark: number[]; home: number } {
  const home = Math.round(pose.home);
  const of = pose.lit.map((row, server) =>
    row.map((lit, cpu): State => {
      if (lit > 0.5) return 'runs';
      if (lit > 0.12) return 'held';
      return server === home && pose.ember[cpu]! > 0.5 ? 'told' : 'sleeps';
    }),
  );
  return { of, dark: pose.power.flatMap((on, server) => (on < 0.5 ? [server] : [])), home };
}

const Carried = ({ x, y, name, show }: { x: number; y: number; name: string; show: number }) => {
  const wide = name.length * 8 + 20;
  return (
    <g transform={`translate(${x - wide / 2} ${y})`} opacity={show} className="carried">
      <rect width={wide} height="28" />
      <text x={wide / 2} y="20" textAnchor="middle">
        {name}
      </text>
    </g>
  );
};

/** The story drawn flat: while the scene is on its way, and where there can be none. */
export function FlatStory({ at }: { at: number }) {
  const pose = story(at);
  const { of, dark, home } = flatOf(pose);
  const y = (server: number) => flat.y(SERVERS, server) - 34;
  const between = (server: number, t: number) => y(0) + (y(server) - y(0)) * t;
  const { page, lot, point } = pose;
  // A point lies in the pool, under the servers, between two of them.
  const pool = flat.high(SERVERS) + 18;
  const from = point.at < 1 ? point.from : point.to;
  const t = point.at < 1 ? point.at : 2 - point.at;
  return (
    <Flat of={of} dark={dark} home={home} cpus={CPUS} column={pose.column} says="">
      {page.show > 0.01 && <Carried x={flat.x(4)} y={between(page.server, page.at)} name="one page" show={page.show} />}
      {lot.show > 0.01 && <Carried x={flat.x(4) + 20} y={between(lot.server, lot.at)} name="the lot" show={lot.show} />}
      {point.show > 0.01 && <Carried x={flat.x(4)} y={y(from) + (pool - y(from)) * t} name={t > 0.9 ? 'a point of all of it, in the pool' : 'a point of all of it'} show={point.show} />}
    </Flat>
  );
}
