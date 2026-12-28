import { brand } from '../brand';

/** Two blocks on one shaft, and the pistons that stand in both. */
export function Mark({ size = 34 }: { size?: number }) {
  return (
    <svg viewBox="0 0 48 48" width={size} height={size} aria-hidden fill="currentColor">
      <rect x="2" y="22" width="20" height="18" rx="4" />
      <rect x="26" y="22" width="20" height="18" rx="4" />
      <rect x="20" y="29" width="8" height="5" />
      <rect x="6" y="9" width="12" height="10" rx="2.5" />
      <rect x="30" y="14" width="12" height="5" rx="2.2" />
    </svg>
  );
}

export function Logo({ size = 34 }: { size?: number }) {
  return (
    <span className="logo">
      <Mark size={size} />
      <span>{brand.name}</span>
    </span>
  );
}
