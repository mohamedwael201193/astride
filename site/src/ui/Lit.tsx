import { type CSSProperties, useEffect, useRef } from 'react';

import './lit.css';

type Props = { as?: 'h1' | 'h2' | 'p'; id?: string; /** A new line for each. */ lines: string[]; className?: string; /** Its letters get hot near the hand. */ warm?: boolean; /** It is lit as the page opens, not as it is reached. */ now?: boolean };

/** Words made of lamps: they are switched on one letter after another, and those near the hand get hot. */
export function Lit({ as: Tag = 'h2', id, lines, className = '', warm, now }: Props) {
  const ref = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    const all = ref.current;
    if (!all) return;
    const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
    const undo: (() => void)[] = [];
    if (!now && !still && all.getBoundingClientRect().top > innerHeight * 0.8) {
      all.dataset.lit = 'not yet';
      const watch = new IntersectionObserver(
        ([one]) => {
          if (!one?.isIntersecting) return;
          all.dataset.lit = 'comes';
          watch.disconnect();
        },
        { rootMargin: '0px 0px -14% 0px' },
      );
      watch.observe(all);
      undo.push(() => watch.disconnect());
    }
    if (warm && !still && matchMedia('(hover: hover)').matches) {
      const letters = [...all.querySelectorAll<HTMLElement>('i')];
      const heat = letters.map(() => 0);
      let hand = { x: -9999, y: -9999 };
      let raf = 0;
      let places: { x: number; y: number }[] = [];
      const loop = () => {
        let moving = false;
        letters.forEach((letter, i) => {
          const { x, y } = places[i]!;
          const wants = Math.max(0, 1 - Math.hypot(x - hand.x, y - hand.y) / 150) ** 1.4;
          const by = wants - heat[i]!;
          if (Math.abs(by) < 0.004) return;
          moving = true;
          heat[i]! += by * (by > 0 ? 0.24 : 0.06);
          letter.style.setProperty('--heat', heat[i]!.toFixed(3));
        });
        raf = moving ? requestAnimationFrame(loop) : 0;
      };
      const move = (event: PointerEvent) => {
        const box = all.getBoundingClientRect();
        const near = event.clientY > box.top - 170 && event.clientY < box.bottom + 170;
        if (!near && hand.x < -9000) return;
        hand = near ? { x: event.clientX, y: event.clientY } : { x: -9999, y: -9999 };
        if (raf) return;
        places = letters.map((letter) => {
          const of = letter.getBoundingClientRect();
          return { x: of.left + of.width / 2, y: of.top + of.height / 2 };
        });
        raf = requestAnimationFrame(loop);
      };
      addEventListener('pointermove', move, { passive: true });
      undo.push(() => removeEventListener('pointermove', move), () => cancelAnimationFrame(raf));
    }
    return () => undo.forEach((one) => one());
  }, [warm, now]);

  let n = 0;
  return (
    <Tag id={id} ref={ref as never} className={`lit ${className}`} data-lit={now ? 'comes' : undefined}>
      <span className="sr-only">{lines.join(' ')}</span>
      {lines.map((line, at) => (
        <span className="lit__line" key={at} aria-hidden>
          {line.split(' ').map((word, i) => (
            <span key={i}>
              {i > 0 && ' '}
              <span className="lit__word">
                {[...word].map((letter, j) => (
                  // Not in the order in which they are read: as lamps on one switch are, some are quicker.
                  <i key={j} style={{ '--at': n++ * 0.6 + ((n * 7) % 5) } as CSSProperties}>
                    {letter}
                  </i>
                ))}
              </span>
            </span>
          ))}
        </span>
      ))}
    </Tag>
  );
}
