import { useEffect, useRef } from 'react';

import './rule.css';

const WORDS = 'Nobody sees anything that a borrowed server did, before its home could go on without it.'.split(' ');

/** The one rule that the rest follows from. It is lit word by word as it is scrolled through. */
export function Rule() {
  const ref = useRef<HTMLParagraphElement>(null);
  useEffect(() => {
    const all = ref.current!;
    const words = [...all.children] as HTMLElement[];
    if (matchMedia('(prefers-reduced-motion: reduce)').matches) return;
    all.dataset.dark = '';
    const look = () => {
      const { top, height } = all.getBoundingClientRect();
      const at = ((innerHeight * 0.82 - top) / (height + innerHeight * 0.3)) * (words.length + 1);
      words.forEach((word, i) => word.toggleAttribute('data-lit', i < at));
    };
    look();
    addEventListener('scroll', look, { passive: true });
    return () => removeEventListener('scroll', look);
  }, []);
  return (
    <section className="rule" data-ground="night">
      <p className="wrap" ref={ref}>
        {WORDS.map((word, i) => (
          <span key={i}>{word} </span>
        ))}
      </p>
    </section>
  );
}
