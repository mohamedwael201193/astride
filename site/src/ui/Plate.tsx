import type { ReactNode } from 'react';

import './plate.css';

/** What stands at everything that was recorded: a red lamp, and when it was. What happens now has an amber one. */
export const Plate = ({ now, children }: { now?: boolean; children: ReactNode }) => (
  <p className="plate" data-now={now || undefined}>
    <i aria-hidden />
    <span>{children}</span>
  </p>
);
