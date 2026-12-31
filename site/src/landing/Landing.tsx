import { Gains } from '../gains/Gains';
import { Losses } from '../losses/Losses';
import { Rules } from '../rules/Rules';
import { Run } from '../run/Run';
import { Database } from '../proof/Database';
import { Backdrop } from '../ui/Backdrop';
import { End } from '../ui/End';
import { Frieze } from '../ui/Frieze';
import { Nav } from '../ui/Nav';
import { isThere, Kill } from '../kill/Kill';
import { Opening } from './Opening';
import { Rule } from './Rule';
import { Try } from './Try';

export default function Landing() {
  return (
    <div data-ground="night">
      <Backdrop />
      <Nav ground="night" />
      <main id="main" tabIndex={-1} className="before-it">
        <Kill />
        <Opening isFirst={!isThere} />
        <Rule />
        <Database />
        <Try />
        <Frieze />
        <Run />
        <Losses />
        <Frieze />
        <Rules />
        <Gains />
      </main>
      <div className="before-it">
        <End />
      </div>
    </div>
  );
}
