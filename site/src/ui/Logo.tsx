import { DOTS } from '../machine/dots';

/** A valve; the filament in it is an A. */
export const Mark = ({ size = 38 }: { size?: number }) => (
  <svg width={(size * 13) / 19} height={size} viewBox="-6.5 -19 13 19" shapeRendering="crispEdges" aria-hidden>
    <path d={DOTS.inside} fill="var(--mark-in, #b9560a)" />
    <path d={DOTS.glass} fill="currentColor" />
    <path d={DOTS.filament} fill="var(--mark, #ffe3b0)" />
    <path d={DOTS.foot} fill="currentColor" />
  </svg>
);
