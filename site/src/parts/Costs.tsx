import { brand } from '../brand';
import { Reveal } from '../ui/Reveal';
import { Rise } from '../ui/Rise';

const COSTS = [
  ['Either server dies, the machine dies.', 'It ends within seconds and says why. What it had written to its disks is there when it starts again. This is no kind of high availability.'],
  ['Threads that write the same memory lose.', 'Such a page has to cross the network for every turn. The vmm sees it and brings the processors home, which takes it some seconds.'],
  ['The memory crosses unencrypted.', 'It goes over the network between your workers in clear.'],
  ['AMD only, so far.', 'And two small servers. Larger ones, faster networks and longer days are not known.'],
] as const;

export function Costs() {
  return (
    <section className="costs" id="dies" data-dark aria-labelledby="costs-title">
      <div className="wrap">
        <div id="costs-title">
          <Rise text={'Two servers\nbreak more often\nthan one.'} />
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
          A fork of <a href={brand.virtax}>virtax</a> 0.1.25 by Boxd. The idea is older: vNUMA, GiantVM and FragVisor spread one machine over servers before. This one does it inside a platform, on the KVM that Linux ships.
        </p>
        <p className="close__last">An engine has all of its cylinders in one block. This one does not have to.</p>
      </div>
    </footer>
  );
}
