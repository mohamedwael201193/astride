import { useState } from 'react';

import { brand } from '../brand';
import { measured, number } from '../data/measured';
import { Reveal } from '../ui/Reveal';
import { Rise } from '../ui/Rise';
import { Code, codeIsPublic } from '../ui/Code';
import { Engine } from '../ui/Engine';

const crossing = measured.order && number(measured.order, 'word there and back us');

const COSTS = [
  ['The one server that is its home must live.', 'The disks, the network and all that the machine has shown the world are there. If home dies, the machine ends, and starts again from its disks.'],
  ['A program that writes more than the network takes is slowed.', 'It alone, and for the second or two until the machine has it home again. Nothing that it wrote is lost if its server dies meanwhile.'],
  ['Home needs room for all of the memory.', 'Only then does the loss of another server cost nothing. A machine with more memory than any server has ends with each server it is on, and says why.'],
  ['What shares memory gains nothing.', `Nor does a build that starts a hundred short processes. What they share crosses the network${crossing ? `, ${crossing} µs there and back` : ''}. The machine sees it and keeps them at home.`],
  ['Everyday work is slower.', 'Starting a process touches what all processors share. Eight programs that begin at once and write their output line by line hold everything up for a second or two.'],
  ['Small servers, so far.', 'Four virtual ones at the most, with AMD processors and for less long with Intel ones, never both under one machine. Larger ones and faster networks are not known.'],
] as const;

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
          A fork of <a href={brand.virtax}>virtax</a> 0.1.26 by Boxd. The idea of one machine over several servers is older than this, and <Code at="/blob/main/HALVES.md">the design</Code> names the work it stands on.
        </p>
        <a className="close__up" href="#top">
          Back to the top
        </a>
      </div>
    </footer>
  );
}
