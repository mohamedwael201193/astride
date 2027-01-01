import { useState } from 'react';

import { brand } from '../brand';
import { click, ping } from '../sound/pings';
import { codeIsPublic } from './Code';
import './end.css';

const NAME = [...'Astride'];

/** The name as seven lamps. Any may be switched off but the first: that one is its home. */
export function End() {
  const [off, setOff] = useState<number[]>([]);
  const dead = off.includes(0);
  const press = (i: number) => {
    click(!off.includes(i));
    if (off.includes(i)) ping(i);
    setOff((had) => (dead ? [] : had.includes(i) ? had.filter((one) => one !== i) : [...had, i]));
  };
  const says = dead ? 'That was its home. Press any letter to begin again.' : off.length === NAME.length - 1 ? 'Six are gone, and it runs.' : off.length ? 'It runs on. Another?' : 'Switch off any letter. The A is its home.';
  return (
    <footer className="end" data-ground="night">
      <div className="end__name" role="group" aria-label="The name of the product as seven lamps">
        {NAME.map((letter, i) => (
          <button key={i} onPointerEnter={() => dead || off.includes(i) || ping(i, 0.7)} data-off={dead || off.includes(i) || undefined} aria-pressed={!(dead || off.includes(i))} aria-label={`${letter}, ${i ? `lamp ${i + 1}` : 'the home'}`} onClick={() => press(i)}>
            {letter}
          </button>
        ))}
      </div>
      <div className="wrap end__foot">
        <p className="end__says" role="status">
          {says}
        </p>
        <nav aria-label="All pages">
          <a href="/">First page</a>
          <a href="/play">Play</a>
          <a href="/how">How it works</a>
          <a href="/results">Results</a>
          <a href="/docs">Docs</a>
          <a href="/docs/faults">Faults we met</a>
          {codeIsPublic && <a href={brand.source}>Code</a>}
        </nav>
        <p className="end__last">
          Early computers were made of valves, and one that burned out could stop them. This one goes on. It is a fork of <a href={brand.virtax}>virtax</a> 0.1.29 by Boxd, made in a hackathon. What is drawn here is a drawing; what is counted here was measured.
        </p>
      </div>
    </footer>
  );
}
