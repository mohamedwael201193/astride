import { useEffect, useRef } from 'react';

import { DOTS } from '../machine/dots';
import { ping } from '../sound/pings';
import './frieze.css';

const MANY = 40;

/** A shelf of cold valves, as wide as the window. The hand warms each that it passes, and each has a note. */
export function Frieze() {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const all = [...ref.current!.children] as HTMLElement[];
    const timers = new Map<HTMLElement, number>();
    const warms = (one: HTMLElement, i: number) => {
      if (one.dataset.hot === undefined) ping(i % 16, 0.5);
      one.dataset.hot = '';
      clearTimeout(timers.get(one));
      timers.set(one, window.setTimeout(() => delete one.dataset.hot, 700));
    };
    const over = (event: PointerEvent) => {
      const one = (event.target as Element).closest<HTMLElement>('.frieze > *');
      if (one) warms(one, all.indexOf(one));
    };
    const box = ref.current!;
    box.addEventListener('pointerover', over);
    // When it comes into sight a warmth goes along it once.
    const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
    const watch = new IntersectionObserver(
      ([seen]) => {
        if (!seen?.isIntersecting || still) return;
        watch.disconnect();
        all.forEach((one, i) => timers.set(one, window.setTimeout(() => {
          one.dataset.hot = '';
          timers.set(one, window.setTimeout(() => delete one.dataset.hot, 420));
        }, 34 * i)));
      },
      { rootMargin: '0px 0px -20% 0px' },
    );
    watch.observe(box);
    return () => {
      box.removeEventListener('pointerover', over);
      watch.disconnect();
      timers.forEach((timer) => clearTimeout(timer));
    };
  }, []);
  return (
    <div className="frieze" ref={ref} aria-hidden>
      {Array.from({ length: MANY }, (_, i) => (
        <svg key={i} viewBox="-8.5 -20 17 20" shapeRendering="crispEdges">
          <path className="frieze__in" d={DOTS.inside} />
          <path className="frieze__glass" d={DOTS.glass} />
          <path className="frieze__wire" d={DOTS.filament} />
          <path className="frieze__foot" d={DOTS.foot} />
        </svg>
      ))}
    </div>
  );
}
