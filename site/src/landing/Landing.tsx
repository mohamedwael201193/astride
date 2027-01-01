import { useEffect } from 'react';

import { useGo } from '../lib/router';
import { Limits } from '../show/Limits';
import { Shows } from '../show/Shows';
import { Backdrop } from '../ui/Backdrop';
import { End } from '../ui/End';
import { Nav } from '../ui/Nav';
import { Rule } from './Rule';
import { Stage } from './Stage';
import { Try } from './Try';

/** What was on this page before it was divided, and where it is now: links from elsewhere still lead there. */
const MOVED: Record<string, string> = { '#printer': '/play#printer', '#rules': '/play#rules', '#play': '/play', '#losses': '/play#losses', '#run': '/results#run', '#gains': '/results#programs' };

/** What it is, in one scroll: a game against it, what it is made of, what it did, what it is not for, and how to have it. */
export default function Landing() {
  const go = useGo();
  useEffect(() => {
    const to = MOVED[location.hash];
    if (to) go(to);
  }, []); // eslint-disable-line
  return (
    <div data-ground="night">
      <Backdrop />
      <Nav ground="night" />
      <main id="main" tabIndex={-1} className="before-it">
        <Stage />
        <div className="seam" aria-hidden />
        <Rule />
        <Shows />
        <Limits />
        <Try />
      </main>
      <div className="before-it">
        <End />
      </div>
    </div>
  );
}
