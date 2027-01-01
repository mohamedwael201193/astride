import { Receipts } from '../losses/Receipts';
import { Rules } from '../rules/Rules';
import { Backdrop } from '../ui/Backdrop';
import { End } from '../ui/End';
import { Nav } from '../ui/Nav';
import { HallStage } from './HallStage';
import './play.css';

/** What one can do with one's hands: switch servers off, be the network, and print what was written down of each loss. */
export default function Play() {
  return (
    <div data-ground="night">
      <Backdrop />
      <Nav ground="night" />
      <main id="main" tabIndex={-1} className="before-it">
        <HallStage />
        <div className="seam seam--under" aria-hidden />
        <nav className="toys wrap" aria-label="What there is to play with">
          <a href="/">
            <b>Kill this computer</b>
            <span>The game of chess, with a red button for each server</span>
          </a>
          <a href="#rules">
            <b>Be the network</b>
            <span>Hold messages back between the servers, and try to make a program notice</span>
          </a>
          <a href="#printer">
            <b>Print a loss</b>
            <span>Every server that was lost in a long run left a receipt</span>
          </a>
        </nav>
        <Rules />
        <Receipts />
      </main>
      <div className="before-it">
        <End />
      </div>
    </div>
  );
}
