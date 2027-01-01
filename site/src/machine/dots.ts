// A valve in dots, 13 wide and 19 high: g is glass, f the filament, which is an A, b the foot. Every flat drawing of
// the site, the mark and the favicon are made of this one.
const VALVE = `
......g......
.....g.g.....
....g...g....
....g...g....
....g...g....
...g.....g...
..g...f...g..
.g...fff...g.
g....f.f....g
g...ff.ff...g
g...f...f...g
g...fffff...g
g..ff...ff..g
.g.f.....f.g.
.g.f.....f.g.
..gg.....gg..
...bbbbbbb...
...bbbbbbb...
..bbbbbbbbb..`
  .trim()
  .split('\n');

export const WIDE = 13;
export const HIGH = VALVE.length;

/** One path for all dots of a kind, a run of them at a time, from the middle of the foot upwards. */
function path(is: (letter: string, x: number, row: string) => boolean) {
  let d = '';
  VALVE.forEach((row, y) => {
    for (let x = 0; x < WIDE; x++) {
      if (!is(row[x]!, x, row)) continue;
      let long = 1;
      while (x + long < WIDE && is(row[x + long]!, x + long, row)) long++;
      d += `M${x - 6.5} ${y - HIGH}h${long}v1h${-long}z`;
      x += long;
    }
  });
  return d;
}
export const DOTS = {
  glass: path((letter) => letter === 'g'),
  filament: path((letter) => letter === 'f'),
  foot: path((letter) => letter === 'b'),
  inside: path((letter, x, row) => letter === '.' && x > row.indexOf('g') && x < row.lastIndexOf('g') && row.includes('g')),
};
/** Every dot of it that is not outside: where, and g, f, b as above or . for what is inside the glass. */
export const cellsOf = (): [x: number, y: number, is: string][] =>
  VALVE.flatMap((row, y) => [...row].flatMap((is, x): [number, number, string][] => (is !== '.' || (row.includes('g') && x > row.indexOf('g') && x < row.lastIndexOf('g')) ? [[x, y, is]] : [])));
/** The order of an 8 by 8 screen: which dots of a grey come first. */
export const BAYER = [0, 32, 8, 40, 2, 34, 10, 42, 48, 16, 56, 24, 50, 18, 58, 26, 12, 44, 4, 36, 14, 46, 6, 38, 60, 28, 52, 20, 62, 30, 54, 22, 3, 35, 11, 43, 1, 33, 9, 41, 51, 19, 59, 27, 49, 17, 57, 25, 15, 47, 7, 39, 13, 45, 5, 37, 63, 31, 55, 23, 61, 29, 53, 21];
