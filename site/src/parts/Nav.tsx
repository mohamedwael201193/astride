import { useEffect, useState } from 'react';

import { brand } from '../brand';
import { Logo } from '../ui/Logo';
import { Code } from '../ui/Code';

const LINKS = [
  ['#run', 'The run'],
  ['#rules', 'The rules'],
  ['#lot', 'A loss'],
  ['#losses', 'What came of them'],
  ['#gains', 'What gains'],
  ['#costs', 'What it costs'],
] as const;

export function Nav() {
  const [pill, setPill] = useState(false);
  useEffect(() => {
    const look = () => setPill(scrollY > 40);
    look();
    addEventListener('scroll', look, { passive: true });
    return () => removeEventListener('scroll', look);
  }, []);
  return (
    <header className={`nav${pill ? ' is-pill' : ''}`}>
      <a className="skip" href="#main">
        Skip to the page
      </a>
      <div className="nav__in">
        <a className="nav__brand" href="#top" aria-label={`${brand.name}, to the top`}>
          <Logo />
        </a>
        <nav aria-label="Page">
          {LINKS.map(([to, label]) => (
            <a key={to} href={to}>
              {label}
            </a>
          ))}
        </nav>
        <Code className="btn btn--small">
          Read the code
        </Code>
      </div>
    </header>
  );
}
