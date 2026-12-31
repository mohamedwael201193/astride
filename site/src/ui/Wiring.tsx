import { type ReactNode, useEffect, useRef } from 'react';

import { ping } from '../sound/pings';
import { grows, type Wire } from './wires';
import './wiring.css';

const DOT = 4;

/** A panel in the middle of its wiring. The copper grows out of it when it is reached; a current runs along what the
 *  hand is near, and `pulse` sends one through all of it. */
export function Wiring({ children, pulse = 0 }: { children: ReactNode; pulse?: number }) {
  const box = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const send = useRef(() => {});

  useEffect(() => {
    const c = canvas.current!;
    const pen = c.getContext('2d')!;
    const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
    let wires: Wire[] = [];
    let heat = new Float32Array(0);
    let grown = still ? 1e6 : 0;
    let raf = 0;
    let seen = false;
    let last = 0;
    let wave = 1e6;
    const hand = { x: -999, y: -999 };
    const lays = () => {
      const [w, h] = [box.current!.clientWidth, box.current!.clientHeight];
      const [wide, high] = [Math.ceil(w / DOT), Math.ceil(h / DOT)];
      if (c.width === wide && c.height === high && wires.length) return;
      c.width = wide;
      c.height = high;
      const at = panel.current!;
      const hole = { x0: Math.floor(at.offsetLeft / DOT), y0: Math.floor(at.offsetTop / DOT), x1: Math.ceil((at.offsetLeft + at.offsetWidth) / DOT), y1: Math.ceil((at.offsetTop + at.offsetHeight) / DOT) };
      wires = grows(wide, high, hole);
      heat = new Float32Array(wires.length);
      if (still) paint(0);
    };
    const paint = (dt: number) => {
      pen.clearRect(0, 0, c.width, c.height);
      grown += dt * 95;
      wave += dt * 120;
      wires.forEach((wire, n) => {
        const { cells, after, lamp } = wire;
        const many = Math.min(cells.length, Math.floor(grown - after));
        if (many <= 0) return;
        const [ex, ey] = cells[cells.length - 1]!;
        const near = Math.min(...[0, cells.length >> 1, cells.length - 1].map((i) => Math.hypot(cells[i]![0] - hand.x, cells[i]![1] - hand.y)));
        const wants = near < 15 ? 1 : 0;
        if (wants && heat[n]! < 0.05) ping(n % 16, 0.35);
        heat[n]! += (wants - heat[n]!) * (1 - Math.exp(-dt * (wants ? 14 : 1.6)));
        const hot = heat[n]!;
        for (let i = 0; i < many; i++) {
          const [x, y] = cells[i]!;
          const tip = many < cells.length && many - i < 4;
          // A current: a bright piece that runs outwards, and what it leaves warm.
          const run = wave - after - i;
          const lit = tip || (run > 0 && run < 14) || (hot > 0.1 && (i - Math.floor(last / 28)) % 13 > -3 && (Math.floor(last / 28) - i) % 13 < 3);
          pen.fillStyle = lit ? '#ffd490' : hot > 0.35 ? '#d97c1c' : hot > 0.08 ? '#8f4d12' : '#5e3410';
          pen.fillRect(x, y, 1, 1);
        }
        if (lamp && many === cells.length) {
          const run = wave - after - cells.length;
          const on = hot > 0.25 || (run > 0 && run < 60);
          pen.fillStyle = on ? '#a3500c' : '#33200e';
          pen.fillRect(ex - 2, ey - 1, 5, 3);
          pen.fillRect(ex - 1, ey - 2, 3, 5);
          pen.fillStyle = on ? '#ffe9c4' : '#7a4414';
          pen.fillRect(ex - 1, ey - 1, 3, 3);
        }
      });
    };
    const loop = (now: number) => {
      raf = seen ? requestAnimationFrame(loop) : 0;
      if (now - last < 30) return;
      const dt = Math.min(0.06, (now - last) / 1000);
      last = now;
      paint(dt);
    };
    lays();
    send.current = () => {
      wave = 0;
    };
    const size = new ResizeObserver(lays);
    size.observe(box.current!);
    const watch = new IntersectionObserver(([one]) => {
      seen = !!one?.isIntersecting;
      if (seen && !raf && !still) raf = requestAnimationFrame(loop);
    }, { rootMargin: '0px 0px -22% 0px' });
    watch.observe(box.current!);
    const move = (event: PointerEvent) => {
      const at = c.getBoundingClientRect();
      hand.x = (event.clientX - at.left) / DOT;
      hand.y = (event.clientY - at.top) / DOT;
    };
    const leave = () => Object.assign(hand, { x: -999, y: -999 });
    box.current!.addEventListener('pointermove', move, { passive: true });
    box.current!.addEventListener('pointerleave', leave);
    const of = box.current!;
    return () => {
      cancelAnimationFrame(raf);
      size.disconnect();
      watch.disconnect();
      of.removeEventListener('pointermove', move);
      of.removeEventListener('pointerleave', leave);
    };
  }, []);
  useEffect(() => {
    if (pulse) send.current();
  }, [pulse]);
  return (
    <div className="wiring" ref={box}>
      <canvas ref={canvas} aria-hidden />
      <div className="wiring__panel" ref={panel}>
        {children}
      </div>
    </div>
  );
}
