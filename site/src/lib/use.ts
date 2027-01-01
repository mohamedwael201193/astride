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

/** Whether the person asked for less motion. Read once the page is there, so that it is the same as what was built. */
export function useStill() {
  const [still, setStill] = useState(false);
  useEffect(() => {
    const asked = matchMedia('(prefers-reduced-motion: reduce)');
    const look = () => setStill(asked.matches);
    look();
    asked.addEventListener('change', look);
    return () => asked.removeEventListener('change', look);
  }, []);
  return still;
}

/** True from the first time that the element comes near: for what is loaded only then. */
export function useNear<T extends Element>(margin = '600px 0px') {
  const [ref, seen] = useSeen<T>(margin);
  const [near, setNear] = useState(false);
  useEffect(() => {
    if (seen) setNear(true);
  }, [seen]);
  return [ref, near] as const;
}

export const thousands = (n: number) => Math.round(n).toLocaleString('en-US');

/** Whether the window is as narrow as a phone. Read once the page is there, so that it is the same as what was built. */
export function useNarrow() {
  const [narrow, setNarrow] = useState(false);
  useEffect(() => {
    const asked = matchMedia('(max-width: 640px)');
    const look = () => setNarrow(asked.matches);
    look();
    asked.addEventListener('change', look);
    return () => asked.removeEventListener('change', look);
  }, []);
  return narrow;
}
