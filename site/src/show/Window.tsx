import type { ReactNode, RefObject } from 'react';

import { Valve } from '../ui/Dots';
import { Lit } from '../ui/Lit';
import { Plate } from '../ui/Plate';
import type { Tape } from './tape';
import './window.css';

/** A frame in which something that happened is played. */
export function Window({ name, tabs, tape, box, foot, now, children, className = '' }: { name: ReactNode; tabs?: ReactNode; /** When and where it was recorded, and its file. */ foot: ReactNode; /** It is no recording. */ now?: boolean; tape?: Tape; box?: RefObject<HTMLDivElement>; children: ReactNode; className?: string }) {
  return (
    <div className={`window frame ${className}`} ref={box} data-on={tape && !tape.fresh ? '' : undefined}>
      <div className="window__bar">
        <Valve lit={tape?.goes ?? true} />
        {tabs ?? <span className="window__name">{name}</span>}
        {tape && (
          <button onClick={tape.turn} aria-label={`${tape.goes ? 'Pause' : 'Play'}: ${typeof name === 'string' ? name : 'the recording'}`}>
            {tape.goes ? 'Pause' : 'Play'}
          </button>
        )}
      </div>
      <div className="window__in">{children}</div>
      <div className="window__foot">
        <Plate now={now}>{foot}</Plate>
      </div>
    </div>
  );
}

/** One thing that was done: the claim stands still on the left while it plays on the right. */
export function Show({ id, title, words, more, children }: { id: string; title: string[]; words: ReactNode; more?: ReactNode; children: ReactNode }) {
  return (
    <section className="show" id={id} data-ground="night" aria-labelledby={`${id}-title`}>
      <div className="wrap">
        <div className="show__says">
          <Lit id={`${id}-title`} lines={title} />
          <p>{words}</p>
          {more}
        </div>
        {children}
      </div>
    </section>
  );
}
