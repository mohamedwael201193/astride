// How large everything in the hall is, and where: for the scene, and for the page that lays its buttons over it.
import { seenAt, SERVERS, TABLE, type View } from './state';

export const PITCH = 2.06;
export const WIDE = 10.7;
export const DEEP = 2.3;
export const HIGH = 0.66;
export const valveX = (cpu: number) => -4.62 + cpu * 1.06;
/** The frame stands on feet, so high that no chess piece hides what is written on the lowest server. */
export const FOOT = 0.9;
export const rowY = (row: number) => FOOT + 0.42 + row * PITCH;
/** Where the meter stands on the home, and a red button on each of the others. */
export const INSTRUMENT = 4.42;
export const BUTTON = { x: INSTRUMENT, y: HIGH / 2 + 0.66, z: 0.72, r: 0.62 };

/** The chess table: its squares, and where it begins before the machine. */
export const SQUARE = 1.16;
export const TABLE_Z = 2.7;
/** The middle of a square such as e4: the visitor sits at the near side, with the white pieces. */
export const squareAt = (square: string): [x: number, z: number] => [(square.charCodeAt(0) - 97 - 3.5) * SQUARE, TABLE_Z + (8 - Number(square[1]) + 0.5) * SQUARE];

/** All that has to be seen of it at the beginning. */
function corners() {
  const [half, deep] = [WIDE / 2 + 0.3, DEEP / 2];
  const all: [number, number, number][] = [];
  for (const x of [-half, half]) for (const y of [-0.1, FOOT + PITCH * SERVERS + 0.3]) for (const z of [-deep, deep]) all.push([x, y, z]);
  const side = SQUARE * 4 + 0.2;
  for (const x of [-side, side]) for (const y of [0, 1.4]) for (const z of [TABLE_Z, TABLE_Z + SQUARE * 8 + 0.2]) all.push([x, y, z]);
  return all;
}
export type Box = { x0: number; y0: number; x1: number; y1: number };
/** What the computer and its table take of the picture, in units of the hall from the middle of it. */
export function boxOf(view: View = TABLE): Box {
  const seen = corners().map((one) => seenAt(view, ...one));
  return { x0: Math.min(...seen.map(([x]) => x)), y0: Math.min(...seen.map(([, y]) => y)), x1: Math.max(...seen.map(([x]) => x)), y1: Math.max(...seen.map(([, y]) => y)) };
}
/** How wide that box is against its height: kill.css keeps a place of this shape. */
export const SHAPE = 0.8471;
/** Where a point of the hall is in that box, in parts of it. */
export function inBox(x: number, y: number, z: number, view: View = TABLE) {
  const { x0, y0, x1, y1 } = boxOf(view);
  const [sx, sy] = seenAt(view, x, y, z);
  return { left: (sx - x0) / (x1 - x0), top: (sy - y0) / (y1 - y0) };
}
