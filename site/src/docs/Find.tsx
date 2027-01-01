import { useEffect, useMemo, useRef, useState } from 'react';

import type { Found } from '../../build/text';
import { late } from '../lib/late';
import { useGo } from '../lib/router';
import { finds } from './finds';
import { PAGES } from './pages';
import './find.css';

const FIRST = ['start', 'keep', 'lots', 'limits', 'game'];

/** Search over all of the documentation, from the keyboard: Ctrl K or a slash, arrows, Enter. */
export function Find() {
  const box = useRef<HTMLDialogElement>(null);
  const [all, setAll] = useState<Found[]>([]);
  const [asked, setAsked] = useState('');
  const [at, setAt] = useState(0);
  const go = useGo();
  const open = () => {
    if (!all.length) void late(() => import('virtual:find')).then((found) => setAll(found.default), () => {});
    setAsked('');
    setAt(0);
    if (!box.current?.open) box.current?.showModal();
  };
  useEffect(() => {
    const key = (event: KeyboardEvent) => {
      const typing = (event.target as Element).closest?.('input, textarea');
      if ((event.key === 'k' && (event.metaKey || event.ctrlKey)) || (event.key === '/' && !typing)) {
        event.preventDefault();
        open();
      }
    };
    addEventListener('keydown', key);
    return () => removeEventListener('keydown', key);
  });
  // Before anything is asked, the pages that most begin with.
  const found = useMemo(() => (asked.trim() ? finds(all, asked) : FIRST.flatMap((slug) => all.filter((one) => one.slug === slug && !one.id).map((one) => ({ ...one, near: PAGES.find((page) => page.slug === slug)?.about ?? '' })))), [all, asked]);
  const visit = (one?: Found) => {
    if (!one) return;
    box.current?.close();
    go(`/docs/${one.slug}${one.id ? `#${one.id}` : ''}`);
  };
  return (
    <>
      <button className="find" onClick={open}>
        Search <kbd>Ctrl K</kbd>
      </button>
      <dialog className="finder frame" ref={box} aria-label="Search the documentation" onClick={(event) => event.target === box.current && box.current?.close()}>
        <div>
          <input
            type="search"
            placeholder="What do you look for?"
            aria-label="What do you look for?"
            aria-controls="found"
            aria-activedescendant={found[at] ? `found-${at}` : undefined}
            role="combobox"
            aria-expanded={found.length > 0}
            value={asked}
            autoComplete="off"
            onChange={(event) => {
              setAsked(event.target.value);
              setAt(0);
            }}
            onKeyDown={(event) => {
              const by = { ArrowDown: 1, ArrowUp: -1 }[event.key];
              if (by) {
                event.preventDefault();
                setAt((now) => (found.length ? (now + by + found.length) % found.length : 0));
              } else if (event.key === 'Enter') visit(found[at]);
            }}
          />
          <ul id="found" role="listbox" aria-label="Found">
            {found.map((one, i) => (
              <li key={`${one.slug}${one.id}`} id={`found-${i}`} role="option" aria-selected={i === at} onPointerMove={() => setAt(i)} onClick={() => visit(one)} ref={(li) => void (i === at && li?.scrollIntoView({ block: 'nearest' }))}>
                <b>{one.head}</b>
                <small>{one.head === one.page ? '' : one.page}</small>
                <span>{one.near}</span>
              </li>
            ))}
          </ul>
          <p className="finder__keys" aria-hidden>
            <kbd>↑</kbd> <kbd>↓</kbd> to choose, <kbd>Enter</kbd> to open, <kbd>Esc</kbd> to close
          </p>
          {asked && all.length > 0 && !found.length && <p>Nothing here has these words. Try one of them alone.</p>}
        </div>
      </dialog>
    </>
  );
}
