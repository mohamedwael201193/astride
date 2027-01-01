import { PAGES } from '../docs/pages';
import { FIGURES, Plays } from '../docs/figures';
import { Show } from '../show/Window';
import { Backdrop } from '../ui/Backdrop';
import { End } from '../ui/End';
import { Lit } from '../ui/Lit';
import { Nav } from '../ui/Nav';
import { Moment } from './Moment';
import './how.css';

const Drawn = ({ of }: { of: string }) => {
  const Figure = FIGURES[of]!;
  return (
    <Plays.Provider value>
      <Figure />
    </Plays.Provider>
  );
};
const More = ({ to, children }: { to: string; children: string }) => (
  <a className="link" href={to}>
    {children}
  </a>
);

const GAVE = [
  ['The host module owns every mapping of a machine’s memory', 'A memory may be in several halves, and home keeps what a page held after it gave it away'],
  ['A move saves and sets all processors at once', 'One processor leaves and arrives alone, while the others run'],
  ['Workers reach each other’s vmms for a move', 'The same way leads to those that lend, with a key for each machine'],
  ['The cluster’s rules place a machine', 'They lend as well: who, how many processors, how much memory, and again after every change'],
  ['A point is all of a machine at one moment', 'A machine is kept by its points, and goes on from the last one when its home is gone'],
] as const;

/** How it works, in pictures that one can touch, each of which leads on into the docs. */
export default function How() {
  return (
    <div data-ground="night">
      <Backdrop />
      <Nav ground="night" />
      <main id="main" tabIndex={-1} className="before-it how">
        <section className="how__head" data-ground="night" aria-labelledby="how-title">
          <div className="wrap">
            <Lit as="h1" id="how-title" lines={['A running machine,', 'moved halfway.']} warm now />
            <p>
              A live move sends a running machine’s memory and processors to another server. For a moment both have a part of it. Astride stops the move there, towards as many servers as you like, and for as long as you like.
            </p>
          </div>
        </section>
        <Show id="halves" title={['Every server has', 'all eight processors.']} words="Each of them has all of the machine: its memory, and every processor. We call that a half. A processor runs in one half, and in the others a stand-in sleeps in its place. Switch a server off, and see where its two go." more={<More to="/docs/processors">Processors and stand-ins</More>}>
          <Drawn of="bench" />
        </Show>
        <Show id="page" title={['One writes,', 'or all may read.']} words="There is one memory. Home puts all that want a page in a line, and tells the others to let go of it before it lets one write. Whatever they hear later comes behind that word, so no program can tell that there are several servers." more={<More to="/docs/memory">Who has a page</More>}>
          <Drawn of="page" />
        </Show>
        <Show id="lot" title={['The lot goes home', 'before the world hears.']} words="A borrowed server may vanish between any two instructions. So before anybody sees what it did, home gets all it needs to go on without it, in one message. That is the rule from which the rest follows." more={<More to="/docs/lots">Lots and losses</More>}>
          <Drawn of="lot" />
        </Show>
        <Moment />
        <Show id="threads" title={['It decides by itself', 'what goes away.']} words="Ten times a second it reckons what the machine gains by each thread that is on another server. One that gains nothing is had home. Nobody has to tell it, and no program is changed." more={<More to="/docs/threads">How threads are placed</More>}>
          <Drawn of="threads" />
        </Show>
        <Show id="keep" title={['When the home dies,', 'a point goes on.']} words={
            <>
              The home is the one server that a machine needs. So <code>vx machine keep</code> puts a point of the whole machine into the pool every few seconds. With <code className="nobr">--hold</code>, nothing that a point does not know leaves the machine, and its connections go on as well.
            </>
          } more={<More to="/docs/lots#if-home-is-lost">What that costs</More>}>
          <Drawn of="keep" />
        </Show>

        <div className="gave">
          <div className="dissolve" aria-hidden />
          <section data-ground="lit" aria-labelledby="gave-title">
            <div className="wrap">
              <Lit id="gave-title" lines={['Most of it', 'was there.']} />
              <p>Astride is a fork of virtax, and stands on what its authors built. Each line begins with what virtax does, and ends with what was added to it.</p>
              <dl>
                {GAVE.map(([was, added]) => (
                  <div key={was}>
                    <dt>{was}</dt>
                    <dd>{added}</dd>
                  </div>
                ))}
              </dl>
            </div>
          </section>
          <div className="dissolve dissolve--down" aria-hidden />
        </div>

        <section className="readon" data-ground="night" aria-labelledby="readon-title">
          <div className="wrap">
            <Lit id="readon-title" lines={['Read on.']} />
            <ul>
              {PAGES.filter((one) => one.part === 'How it works').map((one) => (
                <li key={one.slug}>
                  <a href={`/docs/${one.slug}`}>
                    <b>{one.name}</b>
                    <span>{one.about}</span>
                  </a>
                </li>
              ))}
            </ul>
          </div>
        </section>
      </main>
      <div className="before-it">
        <End />
      </div>
    </div>
  );
}
