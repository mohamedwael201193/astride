import { useEffect, useRef, useState } from 'react';

import { late } from '../lib/late';
import { click, plays, type Sound } from './pings';
import './switch.css';

/** Sound is off until somebody wants it, and stays as they left it on the pages that follow, but not on the next visit. */
export function SoundSwitch() {
  const [on, setOn] = useState(false);
  const sound = useRef<Sound | null>(null);
  const turn = async () => {
    if (on) {
      sound.current?.stop();
      sound.current = null;
      plays(null);
      return setOn(false);
    }
    setOn(true);
    const { open } = await late(() => import('./tune'));
    sound.current = open();
    plays(sound.current);
    click(false);
  };
  useEffect(() => {
    // The buttons of the page have a sound of their own.
    const press = (event: PointerEvent) => {
      if ((event.target as Element).closest?.('.btn, .card__do button, .words button')) click(false);
    };
    document.addEventListener('pointerdown', press);
    return () => {
      document.removeEventListener('pointerdown', press);
      sound.current?.stop();
      plays(null);
    };
  }, []);
  return (
    <button className="sound" aria-pressed={on} onClick={() => void turn()} title={on ? 'Turn the sound off' : 'One quiet tune, played by the eight processors'}>
      <span className="sound__bars" aria-hidden>
        <i />
        <i />
        <i />
        <i />
      </span>
      Sound {on ? 'on' : 'off'}
    </button>
  );
}
