import { useEffect, useRef } from 'react';

import { ping } from '../sound/pings';
import { useSeen } from '../lib/use';
import { field, type Loss, nearest, seconds, top } from './lamps';

/** A wire for each loss, as high as the machine took to go on; at its end a lamp. Those near the hand get hot. */
export function Field({ losses, at, pick, print }: { losses: Loss[]; at: number; pick: (i: number) => void; print: (i: number) => void }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const [box, seen] = useSeen<HTMLDivElement>('100px');
  const hand = useRef({ x: -999, y: -999, heat: 0, wants: 0 });
  const chosen = useRef(at);
  chosen.current = at;
  const draw = useRef(() => {});

  useEffect(() => {
    const c = canvas.current!;
    const pen = c.getContext('2d')!;
    const most = top(losses);
    const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
    // One glow, drawn once and laid down many times.
    const glow = document.createElement('canvas');
    glow.width = glow.height = 96;
    const g = glow.getContext('2d')!;
    const light = g.createRadialGradient(48, 48, 0, 48, 48, 48);
    light.addColorStop(0, 'rgba(255,214,150,.95)');
    light.addColorStop(0.12, 'rgba(255,160,50,.6)');
    light.addColorStop(0.45, 'rgba(255,120,20,.14)');
    light.addColorStop(1, 'rgba(255,110,10,0)');
    g.fillStyle = light;
    g.fillRect(0, 0, 96, 96);

    let size = 0;
    let of = field(losses.length, 100, false);
    const heat = new Float32Array(losses.length);
    const lays = () => {
      const wide = c.parentElement!.clientWidth;
      of = field(losses.length, wide, matchMedia('(pointer: coarse)').matches);
      size = Math.min(2, devicePixelRatio);
      c.width = wide * size;
      c.height = of.rows * of.high * size;
      c.style.height = `${of.rows * of.high}px`;
    };
    const paint = (dt: number) => {
      const { across, pitch, high, rows } = of;
      const h = hand.current;
      h.heat += (h.wants - h.heat) * (1 - Math.exp(-dt * 7));
      pen.setTransform(size, 0, 0, size, 0, 0);
      pen.clearRect(0, 0, c.width, c.height);
      pen.fillStyle = 'rgba(150,138,120,.35)';
      for (let row = 0; row < rows; row++) pen.fillRect(0, (row + 1) * high - 1, across * pitch, 1);
      const reach = 74;
      const tall = high - 20;
      let moving = Math.abs(h.wants - h.heat) > 0.01;
      losses.forEach((one, i) => {
        const x = ((i % across) + 0.5) * pitch;
        const foot = (Math.floor(i / across) + 1) * high - 1;
        const y = foot - 5 - (tall - 5) * (one[4] / most);
        const near = Math.max(0, 1 - Math.hypot(x - h.x, (y + foot) / 2 - h.y) / reach) * h.heat;
        const wants = i === chosen.current ? 1 : near * 0.85;
        heat[i]! += (wants - heat[i]!) * (still ? 1 : 1 - Math.exp(-dt * (wants > heat[i]! ? 22 : 5)));
        const hot = heat[i]!;
        if (Math.abs(wants - hot) > 0.01) moving = true;
        pen.strokeStyle = `rgba(${130 + 125 * hot},${120 + 70 * hot},${104 - 14 * hot},${0.6 + 0.4 * hot})`;
        pen.lineWidth = 1 + hot;
        pen.beginPath();
        pen.moveTo(x, foot);
        pen.lineTo(x, y);
        pen.stroke();
        const r = 8 + 20 * hot;
        pen.globalCompositeOperation = 'lighter';
        pen.globalAlpha = 0.5 + 0.5 * hot;
        pen.drawImage(glow, x - r, y - r, 2 * r, 2 * r);
        pen.globalCompositeOperation = 'source-over';
        pen.globalAlpha = 1;
        pen.fillStyle = hot > 0.5 ? '#fff3dc' : '#ffa733';
        const dot = hot > 0.5 ? 6 : 3;
        pen.fillRect(Math.round(x - dot / 2), Math.round(y - dot / 2), dot, dot);
      });
      return moving;
    };
    let raf = 0;
    let before = 0;
    const loop = (now: number) => {
      const dt = Math.min(0.05, (now - before) / 1000);
      before = now;
      raf = paint(dt) ? requestAnimationFrame(loop) : 0;
    };
    // It is drawn only while something in it changes.
    draw.current = () => {
      if (raf) return;
      before = performance.now();
      raf = requestAnimationFrame(loop);
    };
    lays();
    draw.current();
    const watch = new ResizeObserver(() => {
      lays();
      draw.current();
    });
    watch.observe(c.parentElement!);
    const find = (event: PointerEvent | MouseEvent) => {
      const box = c.getBoundingClientRect();
      return [event.clientX - box.left, event.clientY - box.top] as const;
    };
    const move = (event: PointerEvent) => {
      const [x, y] = find(event);
      Object.assign(hand.current, { x, y, wants: 1 });
      const i = nearest(of, losses.length, x, y);
      if (i !== chosen.current) {
        // The longer it took, the lower the note.
        ping(15 - Math.round((losses[i]![4] / most) * 15), 0.6);
        pick(i);
      }
      draw.current();
    };
    const leave = () => {
      hand.current.wants = 0;
      draw.current();
    };
    const click = (event: MouseEvent) => print(nearest(of, losses.length, ...find(event)));
    c.addEventListener('pointermove', move);
    c.addEventListener('pointerleave', leave);
    c.addEventListener('click', click);
    return () => {
      cancelAnimationFrame(raf);
      watch.disconnect();
      c.removeEventListener('pointermove', move);
      c.removeEventListener('pointerleave', leave);
      c.removeEventListener('click', click);
    };
  }, [losses]); // eslint-disable-line
  useEffect(() => draw.current(), [at, seen]);

  return (
    <div className="lamps__field" ref={box}>
      <canvas ref={canvas} role="img" aria-label={`${losses.length} losses in the order in which they came. The machine went on after ${seconds(Math.min(...losses.map((one) => one[4])))} at the least and ${seconds(Math.max(...losses.map((one) => one[4])))} at the most.`} />
    </div>
  );
}
