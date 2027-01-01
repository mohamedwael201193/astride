import { useEffect, useRef } from 'react';

import { cellsOf } from '../machine/dots';
import './skyline.css';

/** A dot of the picture, in pixels of the page. */
const DOT = 3;
/** Three rows of racks before the light, the farther the paler: how large a rack is, in dots, how much of the scroll it takes part in, and how much floor is before it. */
const ROWS = [
  { ink: '#dd8a24', rack: 46, shelf: 10, shelves: 7, gap: 12, drift: 0.24, floor: 62 },
  { ink: '#8f4c10', rack: 76, shelf: 16, shelves: 6, gap: 22, drift: 0.13, floor: 26 },
  { ink: '#0b0a09', rack: 126, shelf: 27, shelves: 4, gap: 40, drift: 0, floor: 3 },
];

/** The hall before a light that fills the window: racks in dots, one row behind another. */
export function Skyline() {
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const all = [...box.current!.querySelectorAll('canvas')];
    const paint = () =>
      all.forEach((canvas, n) => {
        const { ink, rack, shelf, shelves, gap, floor } = ROWS[n]!;
        const high = shelf * shelves + 14;
        canvas.width = Math.ceil(innerWidth / DOT);
        canvas.height = high + floor;
        canvas.style.height = `${(high + floor) * DOT}px`;
        const pen = canvas.getContext('2d')!;
        pen.fillStyle = ink;
        pen.fillRect(0, high, canvas.width, floor);
        const begin = Math.floor((canvas.width % (rack + gap)) / 2) - rack + n * 31;
        for (let x = begin; x < canvas.width; x += rack + gap) {
          const tall = shelves - ((x * 7 + n) & 1 && n < 2 ? 1 : 0);
          const top = high - tall * shelf - 4;
          // Two posts, a bar across, and its shelves.
          pen.fillRect(x, top, n ? 3 : 2, high - top);
          pen.fillRect(x + rack - 3, top, n ? 3 : 2, high - top);
          pen.fillRect(x, top, rack, 2);
          for (let row = 1; row <= tall; row++) {
            const y = high - (tall - row) * shelf - 5;
            pen.fillRect(x, y, rack, n === 2 ? 6 : n ? 4 : 3);
            if (n === 2) {
              for (let cpu = 0; cpu < 8; cpu++) {
                const left = x + 7 + cpu * 14;
                // Every few of them one is lit, white before the light.
                const lit = (x + row * 5 + cpu * 3) % 11 === 0;
                for (const [cx, cy, is] of cellsOf()) {
                  if (is === '.' && !lit) continue;
                  pen.fillStyle = is === '.' ? '#fff3da' : lit && is === 'f' ? '#c25c0a' : ink;
                  pen.fillRect(left + cx, y - 19 + cy, 1, 1);
                }
                pen.fillStyle = ink;
              }
            } else {
              const step = n ? 9 : 6;
              for (let at = x + 5; at < x + rack - step; at += step) pen.fillRect(at, y - (n ? 9 : 5), n ? 5 : 3, n ? 9 : 5);
            }
          }
        }
      });
    paint();
    addEventListener('resize', paint);
    const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
    const scroll = () => {
      const { bottom } = box.current!.getBoundingClientRect();
      // At rest once its foot is at the foot of the window.
      const far = Math.max(0, bottom - innerHeight);
      if (bottom > 0 && far < innerHeight * 1.4) all.forEach((canvas, n) => (canvas.style.transform = `translateY(${(far * ROWS[n]!.drift).toFixed(1)}px)`));
    };
    if (!still) {
      scroll();
      addEventListener('scroll', scroll, { passive: true });
    }
    return () => {
      removeEventListener('resize', paint);
      removeEventListener('scroll', scroll);
    };
  }, []);
  return (
    <div className="skyline" ref={box} aria-hidden>
      {ROWS.map(({ ink }) => (
        <canvas key={ink} />
      ))}
    </div>
  );
}
