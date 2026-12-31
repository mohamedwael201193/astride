import { memo } from 'react';

import { CPUS, HOME, name, SERVERS } from './state';
import './flat.css';

/** One valve from the front, its foot at 0 0: 30 wide and 46 high. The filament in it is an A. */
export const VALVE = {
  glass: 'M-9 0C-14 -6 -15 -15 -13 -21C-11 -27 -9 -29 -9 -35C-9 -41 -5 -44 -1.5 -44.5L0 -48L1.5 -44.5C5 -44 9 -41 9 -35C9 -29 11 -27 13 -21C15 -15 14 -6 9 0Z',
  filament: 'M-5.5 -5L0 -25L5.5 -5M-3.6 -12H3.6',
  foot: 'M-10 0H10V6H-10Z',
};

export type State = 'runs' | 'sleeps' | 'told' | 'dark' | 'held';
type Props = {
  /** For each server, home first, what each of its valves does. */
  of: State[][];
  /** Servers without power. */
  dark?: number[];
  home?: number;
  /** Which of the valves are there: a machine of four processors has four. */
  cpus?: number;
  names?: string[];
  says: string;
  className?: string;
  /** Pointed at. */
  column?: number;
  children?: React.ReactNode;
};

const STEP = 42;
const ROW = 92;
const LEFT = 104;

export const flat = { x: (cpu: number) => LEFT + 24 + cpu * STEP, y: (servers: number, server: number) => (servers - 1 - server) * ROW + 66, wide: (cpus: number) => LEFT + cpus * STEP + 34, high: (servers: number) => servers * ROW + 10 };

/** The frame of chassis drawn flat: a row for each server, home below, a column for each processor. */
export const Flat = memo(function Flat({ of, dark = [], home = HOME, cpus = CPUS, names, says, className = '', column = -1, children }: Props) {
  const [w, h] = [flat.wide(cpus), flat.high(of.length)];
  return (
    <svg className={`flat ${className}`} viewBox={`0 0 ${w} ${h}`} role="img" aria-label={says}>
      {column >= 0 && <rect className="flat__column" x={flat.x(column) - STEP / 2} y="4" width={STEP} height={h - 8} rx="6" />}
      {of.map((row, server) => {
        const y = flat.y(of.length, server);
        const off = dark.includes(server);
        return (
          <g key={server} className="flat__server" data-off={off || undefined} data-home={server === home || undefined}>
            <path className="flat__body" d={`M6 ${y + 6}H${w - 14}a4 4 0 0 1 4 4V${y + 25}a4 4 0 0 1 -4 4H6a4 4 0 0 1 -4 -4V${y + 10}a4 4 0 0 1 4 -4Z`} />
            <text className="flat__name" x="12" y={y + 22}>
              {names?.[server] ?? name(server)}
            </text>
            {server === home && (
              <text className="flat__home" x="12" y={y - 6}>
                home
              </text>
            )}
            {row.slice(0, cpus).map((state, cpu) => (
              <g key={cpu} transform={`translate(${flat.x(cpu)} ${y})`} data-is={off ? 'dark' : state} className="valve">
                <circle className="valve__glow" cy="-20" r="30" />
                <path className="valve__glass" d={VALVE.glass} />
                <path className="valve__filament" d={VALVE.filament} />
                <path className="valve__foot" d={VALVE.foot} />
                <text y="22" className="valve__number">
                  {cpu}
                </text>
              </g>
            ))}
          </g>
        );
      })}
      {children}
    </svg>
  );
});

/** What each valve does, from where each processor runs. */
export const rowsOf = (runs: (cpu: number) => number | null, servers = SERVERS, cpus = CPUS): State[][] =>
  Array.from({ length: servers }, (_, server) => Array.from({ length: cpus }, (_, cpu): State => (runs(cpu) === server ? 'runs' : 'sleeps')));
