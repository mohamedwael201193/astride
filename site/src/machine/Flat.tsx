import { memo } from 'react';

import { CPUS, HOME, name, SERVERS } from './state';
import { DOTS } from './dots';
import './flat.css';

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
            <path className="flat__body" d={`M5 ${y + 6}H${w - 13}v3h3v17h-3v3H5v-3h-3v-17h3z`} />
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
                <circle className="valve__glow" cy="-24" r="31" />
                <g transform="scale(2.5) translate(0 2.4)">
                  <path className="valve__inside" d={DOTS.inside} />
                  <path className="valve__glass" d={DOTS.glass} />
                  <path className="valve__filament" d={DOTS.filament} />
                  <path className="valve__foot" d={DOTS.foot} />
                </g>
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
