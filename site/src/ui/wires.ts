// Wiring that grows round a panel: runs of copper that leave its edge, turn at right angles, part, and end in a lamp.
// It is made on a grid of dots by a small seeded generator, so that it is the same at every visit and can be tested.
export type Wire = { /** Cells from its root to its end. */ cells: [number, number][]; /** How many dots it has gone before it begins. */ after: number; lamp: boolean };
export type Hole = { x0: number; y0: number; x1: number; y1: number };

const seeded = (seed: number) => () => {
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};

export function grows(wide: number, high: number, hole: Hole, seed = 7): Wire[] {
  const random = seeded(seed);
  const taken = new Uint8Array(wide * high);
  const free = (x: number, y: number) => x > 1 && y > 1 && x < wide - 2 && y < high - 2 && !(x >= hole.x0 - 2 && x <= hole.x1 + 2 && y >= hole.y0 - 2 && y <= hole.y1 + 2);
  /** No two run so close that they would look like one. */
  const clear = (x: number, y: number, dx: number, dy: number) => {
    if (!free(x, y)) return false;
    for (let side = -2; side <= 2; side++) for (let on = 0; on < 3; on++) {
      const [cx, cy] = [x + dx * on + dy * side, y + dy * on + dx * side];
      if (cx >= 0 && cy >= 0 && cx < wide && cy < high && taken[cy * wide + cx]) return false;
    }
    return true;
  };
  const wires: Wire[] = [];
  const queue: { x: number; y: number; dx: number; dy: number; after: number; deep: number }[] = [];
  for (let x = hole.x0 + 4; x < hole.x1 - 2; x += 7) queue.push({ x, y: hole.y0 - 1, dx: 0, dy: -1, after: random() * 10, deep: 0 }, { x, y: hole.y1 + 1, dx: 0, dy: 1, after: random() * 10, deep: 0 });
  for (let y = hole.y0 + 4; y < hole.y1 - 2; y += 7) queue.push({ x: hole.x0 - 1, y, dx: -1, dy: 0, after: random() * 10, deep: 0 }, { x: hole.x1 + 1, y, dx: 1, dy: 0, after: random() * 10, deep: 0 });
  while (queue.length && wires.length < 900) {
    // Those that began first go first, so that it grows evenly on all sides.
    queue.sort((a, b) => a.after - b.after);
    const { deep, after, ...from } = queue.shift()!;
    let { x, y, dx, dy } = from;
    const cells: [number, number][] = deep ? [] : [[x, y]];
    if (deep) [x, y] = [x + dx, y + dy];
    let straight = 0;
    const most = 14 + random() * 60;
    while (cells.length < most) {
      const [nx, ny] = [x + dx, y + dy];
      const turn = straight > 5 && random() < 0.12;
      if (turn || (cells.length > 1 && !clear(nx, ny, dx, dy))) {
        const way = random() < 0.5 ? 1 : -1;
        const side = [way, -way].find((w) => clear(x + dy * w, y + dx * w, dy * w, dx * w));
        if (side === undefined) break;
        [dx, dy] = [dy * side, dx * side];
        straight = 0;
        continue;
      }
      if (cells.length < 2 && !free(nx, ny) && !deep) {
        // The first steps lead out of the edge.
        if (nx <= 0 || ny <= 0 || nx >= wide || ny >= high) break;
      }
      if (cells.some(([cx, cy]) => cx === nx && cy === ny)) break;
      [x, y] = [nx, ny];
      cells.push([x, y]);
      straight++;
      if (straight > 4 && deep < 4 && random() < 0.07) queue.push({ x, y, dx: dy, dy: dx, after: after + cells.length, deep: deep + 1 });
    }
    if (cells.length < 5 || cells.some(([cx, cy]) => taken[cy * wide + cx])) continue;
    for (const [cx, cy] of cells) taken[cy * wide + cx] = 1;
    wires.push({ cells, after, lamp: cells.length > 8 });
  }
  return wires;
}
