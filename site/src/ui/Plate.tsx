import type { ReactNode } from 'react';

import './plate.css';

/** What stands at everything that was recorded: a red lamp, and when it was. What happens now has an amber one, and it is out while nothing is heard. */
export const Plate = ({ now, off, children }: { now?: boolean; off?: boolean; children: ReactNode }) => (
  <p className="plate" data-now={now || undefined} data-off={off || undefined}>
    <i aria-hidden />
    <span>{children}</span>
  </p>
);
