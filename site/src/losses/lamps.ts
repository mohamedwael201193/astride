/** One loss as data.py wrote it down: line in the file, number, milliseconds since the first, which server, after how many
 *  milliseconds the machine was seen to go on, orders confirmed by then, a bit for each processor that was away, and
 *  whether home had said that nothing would be lost. */
export type Loss = [line: number, n: number, at: number, server: number, after: number, confirmed: number, away: number, nothing: number];
export type Lamps = {
  file: string;
  run: string;
  where: string;
  how: 'reset' | 'killed' | 'power';
  tree: string;
  began: number;
  servers: string[];
  orders: number;
  wrong: number;
  broken: number;
  connections: number;
  losses: Loss[];
};

export type Field = { across: number; rows: number; pitch: number; high: number };
/** How the lamps stand: in rows, as many beside one another as can still be told apart by a finger or an eye. */
export function field(many: number, wide: number, finger: boolean): Field {
  const least = finger ? 8 : 9;
  const across = Math.max(1, Math.min(many, Math.floor(wide / least)));
  const rows = Math.ceil(many / across);
  // The last row is not left with a few: all get the same.
  const even = Math.ceil(many / rows);
  return { across: even, rows, pitch: wide / even, high: Math.max(40, Math.min(150, Math.round(560 / rows))) };
}
/** The lamp nearest to a point. */
export const nearest = ({ across, rows, pitch, high }: Field, many: number, x: number, y: number) =>
  Math.min(many - 1, Math.max(0, Math.min(rows - 1, Math.floor(y / high)) * across + Math.min(across - 1, Math.max(0, Math.floor(x / pitch)))));

/** A round number of milliseconds that all of them are under. */
export const top = (losses: Loss[]) => {
  const most = Math.max(1, ...losses.map((one) => one[4]));
  const step = [250, 500, 1000, 2000, 5000, 10_000, 30_000].find((one) => most <= one * 4) ?? 60_000;
  return Math.ceil(most / step) * step;
};
export const longest = (losses: Loss[]) => losses.reduce((best, one, i) => (one[4] > losses[best]![4] ? i : best), 0);
export const cpus = (bits: number) => Array.from({ length: 32 }, (_, cpu) => cpu).filter((cpu) => (bits >> cpu) & 1);
export const utc = (ms: number) => new Date(ms).toISOString().replace('T', ' ').replace('Z', ' UTC');
export const seconds = (ms: number) => `${(ms / 1000).toFixed(ms < 9995 ? 2 : 1)} s`;
