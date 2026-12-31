import { Logo } from '../ui/Logo';
import { Engine } from '../ui/Engine';
import '../parts/parts.css';
import './landing.css';

/** An address with no page: a block is gone, and the rest goes on. */
export default function NotFound() {
  return (
    <main className="nowhere">
      <div className="wrap">
        <a className="nowhere__brand" href="/">
          <Logo />
        </a>
        <Engine lost />
        <h1>There is no page here.</h1>
        <p>The machine goes on without it.</p>
        <a className="btn" href="/">
          Back to the engine
        </a>
      </div>
    </main>
  );
}
