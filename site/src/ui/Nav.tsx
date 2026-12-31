import { useEffect, useState } from 'react';

import { brand } from '../brand';
import { usePath } from '../lib/router';
import { SoundSwitch } from '../sound/Switch';
import { codeIsPublic } from './Code';
import { Mark } from './Logo';
import './nav.css';

const LINKS = [
  ['/docs/idea', 'How it works'],
  ['/results', 'Results'],
  ['/docs/start', 'Docs'],
] as const;

export function Nav({ ground = 'page', children }: { ground?: 'night' | 'page'; children?: React.ReactNode }) {
  const path = usePath();
  const [open, setOpen] = useState(false);
  useEffect(() => setOpen(false), [path]);
  useEffect(() => {
    if (!open) return;
    const key = (event: KeyboardEvent) => event.key === 'Escape' && setOpen(false);
    addEventListener('keydown', key);
    return () => removeEventListener('keydown', key);
  }, [open]);
  const section = path.startsWith('/docs') ? '/docs/start' : path;
  return (
    <header className="nav" data-ground={ground}>
      <a className="skip" href="#main">
        Skip to the content
      </a>
      <div className="nav__in">
        <a className="nav__home" href="/" aria-label="Astride, the first page">
          <Mark />
          Astride
        </a>
        <nav className={open ? 'is-open' : ''} id="pages" aria-label="Pages">
          {LINKS.map(([to, words]) => (
            <a key={to} href={to} aria-current={path === to || (to === '/docs/start' && section === to && !LINKS.some(([one]) => one === path)) ? 'page' : undefined}>
              {words}
            </a>
          ))}
          {codeIsPublic && <a href={brand.source}>Code</a>}
        </nav>
        {children}
        <SoundSwitch />
        <button className="nav__more" aria-expanded={open} aria-controls="pages" onClick={() => setOpen(!open)}>
          {open ? 'Close' : 'Menu'}
        </button>
      </div>
    </header>
  );
}
