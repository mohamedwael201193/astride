import { brand } from '../brand';
import { measured, number } from '../data/measured';
import { Reveal } from '../ui/Reveal';
import { Rise } from '../ui/Rise';

const crossing = measured.order && number(measured.order, 'word there and back us');

const COSTS = [
  ['What ran on a lost server is lost.', 'Its programs are ended, not moved. What must not stop needs a second copy somewhere else, as before.'],
  ['The machine does not always go on.', 'If a processor there was in the kernel, or held something of the kernel’s, the machine ends and says why. It starts again from its disks.'],
  ['If its home is lost, it ends.', 'Its disks, its network and its console are there. What it had synced to its disks is there when it starts again.'],
  ['With more memory than any server has, it needs all of them.', 'Each keeps a part of it that no other has. Lose any one, and that machine ends.'],
  ['Threads that write the same memory lose.', `Such a page crosses the network for every turn${crossing ? `: ${crossing} µs there and back` : ''}. The vmm sees it and brings the processors home, which takes it some seconds.`],
  ['AMD only, so far.', 'And four small virtual servers at the most. Larger ones, faster networks and longer days are not known.'],
] as const;

export function Costs() {
  return (
    <section className="costs" id="dies" data-dark aria-labelledby="costs-title">
      <div className="wrap">
        <div id="costs-title">
          <Rise text={'Several servers\nbreak more often\nthan one.'} />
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
  return (
    <footer className="close">
      <div className="wrap">
        <Rise text={'Read how\nit is done.'} />
        <div className="close__doors">
          <a className="btn" href={brand.source}>
            The code
          </a>
          <a className="btn btn--line" href={`${brand.source}/blob/main/HALVES.md`}>
            The design, on one page
          </a>
        </div>
        <p>
          A fork of <a href={brand.virtax}>virtax</a> 0.1.25 by Boxd. The idea of one machine over several servers is older than this, and <a href={`${brand.source}/blob/main/HALVES.md`}>the design</a> names the work it stands on.
        </p>
        <p className="close__last">An engine has all of its cylinders in one block. This one does not have to.</p>
      </div>
    </footer>
  );
}
