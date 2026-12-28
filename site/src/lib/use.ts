import { useEffect, useRef, useState } from 'react';

/** Whether the element is on the screen: what moves rests when nobody sees it. */
export function useSeen<T extends Element>(margin = '0px') {
  const ref = useRef<T>(null);
  const [seen, setSeen] = useState(false);
  useEffect(() => {
    if (!ref.current) return;
    const watch = new IntersectionObserver(([one]) => setSeen(!!one?.isIntersecting), { rootMargin: margin });
    watch.observe(ref.current);
    return () => watch.disconnect();
  }, [margin]);
  return [ref, seen] as const;
}

/** Runs on every frame while `on`, with the seconds since the last. */
export function useFrames(on: boolean, run: (dt: number) => void) {
  const last = useRef(run);
  last.current = run;
  useEffect(() => {
    if (!on) return;
    let raf = 0;
    let before = performance.now();
    const loop = (now: number) => {
      last.current(Math.min(0.1, (now - before) / 1000));
      before = now;
      raf = requestAnimationFrame(loop);
    };
    raf = requestAnimationFrame(loop);
    return () => cancelAnimationFrame(raf);
  }, [on]);
}

export const thousands = (n: number) => Math.round(n).toLocaleString('en-US');
