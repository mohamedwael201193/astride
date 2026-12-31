import Lenis from 'lenis';
import { useEffect } from 'react';

import { Asked } from '../parts/Asked';
import { Close, Costs } from '../parts/Costs';
import { Gains } from '../parts/Gains';
import { Losses } from '../parts/Losses';
import { Hours } from '../parts/Hours';
import { Nav } from '../parts/Nav';
import { Nothing } from '../parts/Nothing';
import '../parts/parts.css';
import { Rules } from '../rules/Rules';
import { Run } from '../run/Run';
import { Hero } from './Hero';
import './landing.css';

/** Grounds in order: key, paper, mist, night, pale key, night, mist, paper, pair, ink. No two neighbours alike. */
export default function Landing() {
  useEffect(() => {
    // Smooth wheel scrolling. `?nolenis` turns it off for screenshots.
    if (matchMedia('(prefers-reduced-motion: reduce)').matches || location.search.includes('nolenis')) return;
    const lenis = new Lenis({ lerp: 0.11, anchors: { offset: -20 } });
    let raf = requestAnimationFrame(function loop(t) {
      lenis.raf(t);
      raf = requestAnimationFrame(loop);
    });
    return () => {
      cancelAnimationFrame(raf);
      lenis.destroy();
    };
  }, []);
  return (
    <div className="landing">
      <Nav />
      <main id="main">
        <Hero />
        <Asked />
        <Run />
        <Rules />
        <Nothing />
        <Hours />
        <Losses />
        <Gains />
        <Costs />
      </main>
      <Close />
    </div>
  );
}
