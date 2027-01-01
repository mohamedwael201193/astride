import { useEffect, useRef, useState } from 'react';

import { useFrames, useSeen, useStill } from '../lib/use';

export type Tape = { t: number; goes: boolean; /** Nothing has been shown to move here yet. */ fresh: boolean; still: boolean; turn: () => void; again: () => void; seek: (t: number) => void };

/** A recording that plays while it is looked at, rests at its end, and begins again. Before any program runs, and for
 *  somebody who wants no motion, it stands at its end: that is what came of it. */
export function useTape(long: number, rest = 4) {
  const [box, seen] = useSeen<HTMLDivElement>('-22% 0px -22% 0px');
  const still = useStill();
  const [t, setT] = useState(long);
  const [goes, setGoes] = useState(false);
  const [fresh, setFresh] = useState(true);
  const at = useRef(long);
  const put = (to: number) => {
    at.current = to;
    // Twenty pictures a second are enough for lamps.
    setT(Math.min(long, Math.round(to * 20) / 20));
  };
  useEffect(() => {
    if (!seen || !fresh) return;
    setFresh(false);
    if (still || matchMedia('(prefers-reduced-motion: reduce)').matches) return;
    put(0);
    setGoes(true);
  }, [seen]); // eslint-disable-line
  useFrames(goes && seen, (dt) => put(at.current >= long + rest ? 0 : at.current + dt));
  const tape: Tape = {
    t,
    goes,
    fresh,
    still,
    turn: () => {
      if (!goes && at.current >= long) put(0);
      setGoes(!goes);
    },
    again: () => {
      put(0);
      setGoes(true);
    },
    seek: (to) => {
      setGoes(false);
      put(to);
    },
  };
  return [box, tape] as const;
}

/** Calls once whenever time goes over one of these moments, forwards. */
export function usePasses(t: number, moments: [at: number, run: () => void][]) {
  const before = useRef(t);
  useEffect(() => {
    if (t > before.current && t - before.current < 1) for (const [at, run] of moments) if (before.current < at && t >= at) run();
    before.current = t;
  }, [t]); // eslint-disable-line
}
