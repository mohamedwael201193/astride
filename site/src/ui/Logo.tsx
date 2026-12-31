import { VALVE } from '../machine/Flat';

/** A valve; the filament in it is an A. */
export const Mark = ({ size = 34 }: { size?: number }) => (
  <svg width={size * 0.66} height={size} viewBox="-17 -49 34 56" aria-hidden>
    <path d={VALVE.glass} fill="none" stroke="currentColor" strokeWidth="3" strokeLinejoin="round" />
    <path d="M-6 -5L0 -27L6 -5M-4 -12.5H4" fill="none" stroke="var(--mark, var(--lit))" strokeWidth="4" strokeLinejoin="round" strokeLinecap="round" />
    <path d={VALVE.foot} fill="currentColor" />
  </svg>
);
