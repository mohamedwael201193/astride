import { Limits } from '../show/Limits';
import { Shows } from '../show/Shows';
import { Backdrop } from '../ui/Backdrop';
import { End } from '../ui/End';
import { Nav } from '../ui/Nav';
import { Rule } from './Rule';
import { Stage } from './Stage';
import { Try } from './Try';

/** What it is, in one scroll: a game against it, what it is made of, what it did, what it is not for, and how to have it. */
export default function Landing() {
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
