import { useSeen } from '../lib/use';
import { Block, Bore, face, Flywheel, path, Piston } from './iso';
import './iso.css';

/** The engine with one borrowed block beside it. When that one is lost, its
 *  pistons go on at home and the shaft turns on. */
export function Engine({ lost }: { lost: boolean }) {
  const [ref, seen] = useSeen<HTMLDivElement>();
  return (
    <div ref={ref} className={`engine${lost ? ' is-lost' : ''}${seen ? ' is-seen' : ' is-unseen'}`}>
      <svg className="iso" viewBox="-190 -95 620 355" role="img" aria-label={lost ? 'The borrowed block is gone, and all four pistons stroke in the first block' : 'Two blocks on one shaft, with two pistons in each'}>
        <path className="iso__thin engine__shaft" d={path([-78, 60, 34], [430, 60, 34])} />
        <Flywheel x={-78} y={60} z={34} r={46} />
        {/* The bearing at the far end: the shaft ends there whether a block is on it or not. */}
        <Block x={420} y={48} w={14} d={26} h={46} />
        <Block x={0} y={0} w={220} d={120} h={76} />
        <Piston x={46} y={34} z={76} n={0} beat={0} />
        <Piston x={94} y={34} z={76} n={1} beat={1} />
        <Bore x={140} y={34} z={76} />
        <Bore x={188} y={34} z={76} />
        <g className="engine__home">
          <Piston x={140} y={34} z={76} n={2} beat={2} />
          <Piston x={188} y={34} z={76} n={3} beat={3} />
        </g>
        <g className="engine__far">
          <path className="iso__thin" d={path([388, 20, 16], [430, 20, 0], [452, 20, 0])} />
          <path d={face([452, 10, 0], [470, 10, 0], [470, 30, 0], [452, 30, 0])} />
          <Block x={280} y={0} w={108} d={120} h={76} />
          <Piston x={312} y={34} z={76} n={2} beat={2} />
          <Piston x={356} y={34} z={76} n={3} beat={3} />
        </g>
      </svg>
    </div>
  );
}
