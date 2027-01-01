import type { ReactNode } from 'react';

import './plate.css';

/** What stands at everything that was recorded: a red lamp, and when it was. */
export const Plate = ({ children }: { children: ReactNode }) => (
  <p className="plate">
    <i aria-hidden />
    <span>{children}</span>
  </p>
);
