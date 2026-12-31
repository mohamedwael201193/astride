import { DOTS } from '../machine/dots';

/** The valve is in the page once; every other place only points at it, and gives it its colours. */
export const DotsOnce = () => (
  <svg className="dots-once" aria-hidden>
    <symbol id="valve" viewBox="-6.5 -19 13 19" overflow="visible">
      <path className="dots__in" d={DOTS.inside} />
      <path className="dots__glass" d={DOTS.glass} />
      <path className="dots__wire" d={DOTS.filament} />
      <path className="dots__foot" d={DOTS.foot} />
    </symbol>
  </svg>
);
export const Valve = ({ lit }: { lit?: boolean }) => (
  <svg className="valve-dots" viewBox="-6.5 -19 13 19" data-lit={lit || undefined} aria-hidden>
    <use href="#valve" x="-6.5" y="-19" width="13" height="19" />
  </svg>
);
