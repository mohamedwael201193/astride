import { useState } from 'react';

import { brand } from '../brand';
import { measured, number, type Numbers } from '../data/measured';
import { many, on } from '../lib/build';
import { thousands } from '../lib/use';
import { Reveal } from '../ui/Reveal';
import { Rise } from '../ui/Rise';
import { Code, codeIsPublic } from '../ui/Code';
import { Engine } from '../ui/Engine';

const crossing = measured.order && number(measured.order, 'word there and back us');

/** Two machines on the same servers, against one of them by itself. */
function shared(of: Numbers) {
  const n = (name: string) => number(of, name);
  const again = n('started again');
  return `Two machines were on the same ${on(of.build)}, each with as many processors as all of them. Together they did ${(n('two together') / n('one by itself')).toFixed(2)} times the work of one by itself. A server that lent to both was reset, in each of ${many(n('rounds'))} rounds. ${again ? `In ${many(again)} of them a machine started again` : 'Neither machine started again'}, and ${thousands(n('lines wrong'))} of ${thousands(n('lines'))} lines that their programs wrote were wrong.`;
}
const { beside, metal } = measured;
const physical = metal && [metal.speed, metal.losses?.[0], metal.goes_back, metal.beside, metal.memory, metal.homes?.died].find((one) => one)?.build;

const COSTS: readonly (readonly [string, string])[] = [
  ['The one server that is its home must live.', 'Its memory, its network and the newest writes to its disks are there. If home loses its power, the machine and every program in it are gone, and it starts again from its disks once that server is back. To retire a home one moves it first, while the machine runs, to a server that has room.'],
  ['A program that writes more than the network takes is slowed.', 'It alone, until the machine has it home again. Programs that are bound to a lent processor stay there, and can keep the whole machine from answering for 20 seconds and more.'],
  ['Home needs room for all of the memory.', 'Only then does the loss of another server cost nothing. A machine with more memory than any server has ends with each server it is on, and says why.'],
  ['What shares memory gains nothing.', `Nor does a build that starts a hundred short processes. What they share crosses the network${crossing ? `, ${crossing} µs there and back` : ''}. The machine sees it and keeps them at home.`],
  ['Every server that lends holds memory of the machine.', 'Its secrets too. Trust each as you trust the home.'],
  ['Everyday work is slower.', 'Starting a process touches what all processors share.'],
  ...[beside, metal?.beside].flatMap((one) => (one ? [[one.build.physical ? 'So do they on physical servers.' : 'Two machines share what is there.', shared(one)] as const] : [])),
  ['Small servers, so far.', `Four virtual ones at the most, with AMD processors and for less long with Intel ones, never both under one machine.${physical ? ` And ${on(physical)}.` : ''} Larger ones and faster networks are not known.`],
];

export function Costs() {
  return (
    <section className="costs" id="costs" data-dark aria-labelledby="costs-title">
      <div className="wrap">
        <div id="costs-title">
          <Rise text={'What it\nstill costs.'} />
        </div>
        <ul>
          {COSTS.map(([title, words], i) => (
            <li key={title}>
              <Reveal delay={i * 0.06}>
                <h3>{title}</h3>
                <p>{words}</p>
              </Reveal>
            </li>
          ))}
        </ul>
      </div>
    </section>
  );
}

export function Close() {
  const [lost, setLost] = useState(false);
  return (
    <footer className="close" data-dark>
      <div className="wrap">
        <div className="close__two">
          <div>
            <Rise text={'Read how\nit is done.'} />
            <div className="close__doors">
              <Code className="btn">
                The code
              </Code>
              <Code at="/blob/main/HALVES.md" className="btn btn--line">
                The design, on one page
              </Code>
              {!codeIsPublic && <p>The code opens here when the work is handed in.</p>}
            </div>
          </div>
          <div className="close__engine">
            <Engine lost={lost} />
            <button className="close__plug" onClick={() => setLost(!lost)}>
              {lost ? 'Bolt on a new one' : 'Pull the plug'}
            </button>
          </div>
        </div>
        <p className="close__last">An engine has all of its cylinders in one block. This one does not have to.</p>
        <p className="close__fork">
          A fork of <a href={brand.virtax}>virtax</a> 0.1.28 by Boxd. The idea of one machine over several servers is older than this, and <Code at="/blob/main/HALVES.md">the design</Code> names the work it stands on.
        </p>
        <a className="close__up" href="#top">
          Back to the top
        </a>
      </div>
    </footer>
  );
}
