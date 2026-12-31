import { useState } from 'react';

import { click } from '../sound/pings';
import { Valve } from '../ui/Dots';
import { End } from '../ui/End';
import { Lit } from '../ui/Lit';
import { Nav } from '../ui/Nav';
import './notfound.css';

/** An address with nothing at it is a socket whose valve is cold. */
export default function NotFound() {
  const [lit, setLit] = useState(false);
  return (
    <div data-ground="night">
      <Nav ground="night" />
      <main id="main" tabIndex={-1} className="lost wrap" data-lit={lit || undefined}>
        <button
          aria-pressed={lit}
          aria-label={lit ? 'Let the valve go cold' : 'Warm the valve'}
          onClick={() => {
            setLit(!lit);
            click(lit);
          }}
        >
          <Valve lit={lit} />
        </button>
        <div>
          <Lit as="h1" lines={['Nothing', 'runs here.']} now />
          <p>{lit ? 'It is warm now, and still there is no page at this address.' : 'There is no page at this address. The valve is cold; you may warm it.'}</p>
          <div>
            <a className="btn" href="/">
              To the first page
            </a>
            <a className="btn btn--line" href="/docs/start">
              To the docs
            </a>
          </div>
        </div>
      </main>
      <End />
    </div>
  );
}
