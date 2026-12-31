import { useReducedMotion } from 'framer-motion';
import { useEffect, useRef, useState } from 'react';

import { useSeen } from '../lib/use';
import { at, Block, Bore, face, Flywheel, path, Piston } from '../ui/iso';
import { Reveal } from '../ui/Reveal';
import { Rise } from '../ui/Rise';
import '../ui/iso.css';
import './nothing.css';

const STEPS = [
  ['A far half runs.', 'Its processors compute and write pages of the machine’s memory. Nobody sees anything of that yet.'],
  ['Before anything is shown, a lot goes home.', 'The processors are held out of the machine for that moment. What each of them is at, and every page written since the last lot, cross the line in one message, sealed.'],
  ['Home takes it whole, or not at all.', 'It lays the bytes into its own memory, under the mark that the page is elsewhere: nothing can read them there. Then, and not before, is the world shown what was done.'],
  ['The plug is pulled.', 'What the far half did since the last lot goes with it. Nobody had seen any of that.'],
  ['Home goes on from the last lot.', 'The marks are taken away, and those processors go on at home, as if they had been held still for a moment. What they had done since is done once more.'],
] as const;

export function Nothing() {
  const still = useReducedMotion();
  const [step, setStep] = useState(0);
  const items = useRef<(HTMLLIElement | null)[]>([]);
  const [ref, seen] = useSeen<HTMLDivElement>();
  useEffect(() => {
    // The step that is across the reading line. On a narrow screen the drawing holds the top, so the line is lower.
    const line = matchMedia('(max-width: 860px)').matches ? '-74% 0px -25% 0px' : '-55% 0px -44% 0px';
    const watch = new IntersectionObserver((all) => all.forEach((one) => one.isIntersecting && setStep(Number((one.target as HTMLElement).dataset.step))), { rootMargin: line });
    items.current.forEach((item) => item && watch.observe(item));
    return () => watch.disconnect();
  }, [still]);
  return (
    <section className="lot" id="lot" aria-labelledby="lot-title">
      <div className={`wrap${seen ? '' : ' is-unseen'}`} ref={ref}>
        <div className="gains__head">
          <div id="lot-title">
            <Rise text={'How a loss\ncosts nothing.'} />
          </div>
          <Reveal>
            <p>
              <strong>Nobody sees anything of a far half that home could not go on from without it.</strong> That one rule does the rest.
            </p>
          </Reveal>
        </div>
        {still ? (
          <ol className="lot__all">
            {STEPS.map(([title, words], i) => (
              <li key={title}>
                <Figure step={i} />
                <h3>{title}</h3>
                <p>{words}</p>
              </li>
            ))}
          </ol>
        ) : (
          <div className="lot__two">
            <ol className="lot__steps">
              {STEPS.map(([title, words], i) => (
                <li key={title} data-step={i} aria-current={i === step ? 'step' : undefined} ref={(item) => void (items.current[i] = item)}>
                  <h3>{title}</h3>
                  <p>{words}</p>
                </li>
              ))}
            </ol>
            <div className="lot__figure">
              <Figure step={step} />
            </div>
          </div>
        )}
      </div>
    </section>
  );
}

/* Home is at x 0, the far half at x 330; their memory lies in front of them; the line runs between the two. */
const [D, H] = [120, 76];
const tile = (x: number, y: number) => face([x, y, 0], [x + 36, y, 0], [x + 36, y + 26, 0], [x, y + 26, 0]);
const HOME_PAGES = [0, 1, 2, 3].flatMap((i) => [0, 1].map((j) => [8 + i * 46, D + 38 + j * 36] as const));
const FAR_PAGES = [0, 1].flatMap((i) => [0, 1].map((j) => [346 + i * 46, D + 38 + j * 36] as const));
/** Which of home's pages are with the far half, under the mark. */
const AWAY = [4, 5, 6, 7];

const Label = ({ x, y, z = 0, children, className }: { x: number; y: number; z?: number; children: string; className?: string }) => (
  <text x={at(x, y, z)[0]} y={at(x, y, z)[1]} className={className}>
    {children}
  </text>
);

const SAID = [
  'Home and a far half. The far half’s two processors run and write two pages of memory.',
  'The far half’s processors are held, and a lot with its pages and the account of each processor crosses the line to home.',
  'Home has the whole lot, lays its bytes under the mark, and then something is shown to the world.',
  'The plug of the far half is pulled. What it wrote since the last lot is gone with it.',
  'Home takes the marks away, and the two processors go on at home from the last lot.',
];

function Figure({ step }: { step: number }) {
  return (
    <svg className="iso lot__svg" data-step={step + 1} viewBox="-270 -135 700 535" role="img" aria-label={SAID[step]}>
      {/* The line. */}
      <path className="iso__thin lot__line" d={path([200, D + 130, 0], [392, D + 130, 0])} />
      <path className="iso__thin lot__line" d={path([174, D + 100, 0], [174, D + 130, 0], [200, D + 130, 0])} />
      <path className="iso__thin lot__line" d={path([392, D + 116, 0], [392, D + 130, 0])} />
      <Label x={320} y={D + 178}>the line</Label>

      {/* Home. */}
      <Flywheel x={-78} y={D / 2} z={34} r={44} />
      <path className="iso__thin" d={path([-78, D / 2, 34], [0, D / 2, 34])} />
      <Block x={0} y={0} w={220} d={D} h={H} />
      <Bore x={140} y={34} z={H} />
      <Bore x={188} y={34} z={H} />
      <Piston x={46} y={34} z={H} n={0} beat={0} />
      <Piston x={94} y={34} z={H} n={1} beat={1} />
      <g className="lot__gone-home">
        <Piston x={140} y={34} z={H} n={2} beat={2} />
        <Piston x={188} y={34} z={H} n={3} beat={3} />
      </g>
      {HOME_PAGES.map(([x, y], i) => (
        <g key={i}>
          <path d={tile(x, y)} />
          {AWAY.includes(i) && (
            <g className="lot__mark">
              <path className="iso__thin" d={`${path([x + 6, y + 22, 0], [x + 24, y + 4, 0])}${path([x + 16, y + 22, 0], [x + 32, y + 6, 0])}`} />
              {i < 6 && <path className="lot__held" d={face([x + 8, y + 7, 0], [x + 28, y + 7, 0], [x + 28, y + 19, 0], [x + 8, y + 19, 0])} />}
            </g>
          )}
        </g>
      ))}
      <Label x={-34} y={D + 66}>worker-0, home</Label>

      {/* The far half, and its cable. */}
      <g className="lot__far">
        <path className="iso__thin lot__cable" d={path([438, 40, 14], [470, 40, 0], [486, 40, 0])} />
        <Block x={330} y={0} w={108} d={D} h={H} />
        <g className="lot__there">
          <Piston x={362} y={34} z={H} n={2} beat={2} />
          <Piston x={406} y={34} z={H} n={3} beat={3} />
        </g>
        <Bore x={362} y={88} z={H} />
        <Bore x={406} y={88} z={H} />
        {FAR_PAGES.map(([x, y], i) => (
          <g key={i}>
            <path d={tile(x, y)} />
            {i < 2 && <path className="lot__wrote" d={tile(x, y)} />}
            {i > 1 && <path className="lot__since" d={tile(x, y)} />}
          </g>
        ))}
        <Label x={470} y={D + 66}>worker-1</Label>
      </g>
      <g className="lot__plug">
        <path d={face([486, 28, 0], [506, 28, 0], [506, 52, 0], [486, 52, 0])} />
        <path className="iso__thin" d={`${path([506, 34, 0], [516, 34, 0])}${path([506, 46, 0], [516, 46, 0])}`} />
      </g>

      {/* The lot: two pages, and the account of two processors. */}
      <g className="lot__load">
        {[0, 1].map((i) => (
          <path key={i} className="lot__page" d={tile(352 + i * 46, D + 112)} />
        ))}
        {[0, 1].map((i) => (
          <g key={i}>
            <path d={face([360 + i * 46, D + 112, 36], [392 + i * 46, D + 112, 36], [392 + i * 46, D + 138, 36], [360 + i * 46, D + 138, 36])} />
            <Label x={376 + i * 46} y={D + 126} z={36}>{`cpu ${i + 2}`}</Label>
          </g>
        ))}
        <Label x={398} y={D + 112} z={66} className="lot__name">
          the lot
        </Label>
      </g>

      {/* What the world is shown, once home has the lot. */}
      <g className="lot__shown">
        <path className="iso__thin" d={`${path([232, 20, 76], [232, -54, 126])}${path([232, -40, 126], [232, -54, 126], [232, -54, 112])}`} />
        <Label x={232} y={-54} z={140}>shown to the world</Label>
      </g>
    </svg>
  );
}
