import { Reveal } from '../ui/Reveal';
import { Rise } from '../ui/Rise';

const COMMAND = 'vx machine create debian --cpus 8 --memory 1024M';
const MORE = [
  ['Tried on four servers.', 'The machine has a home, and home speaks to each of the others. The code takes up to fifteen others; more than three were not tried.'],
  ['Any it borrows may die.', 'What ran there goes on at home, from the last instant that anybody had seen. Then the machine is lent others.'],
  ['More memory than any one has.', 'Each server keeps a part of it, and pages go to where they are used.'],
  ['Who listens cannot read it.', 'What goes between the parts of a machine is encrypted, with keys made for that connection alone. The first key comes over the workers’ own channel, which is not: who can change what goes there can sit in the middle.'],
] as const;

/** The same request to two builds, on the same four servers. The words are what they printed. */
export function Asked() {
  return (
    <section className="asked" aria-labelledby="asked-title">
      <div className="wrap">
        <div id="asked-title">
          <Rise text={'Eight processors,\nand no server has more than two.'} />
        </div>
        <div className="asked__two">
          <Reveal>
            <figure className="term">
              <figcaption>virtax 0.1.27, on four servers</figcaption>
              <pre>
                <b>$ {COMMAND}</b>
                {'\n'}error: no worker has room for the machine{'\n'}  why: every worker lacks processors:{'\n'}  worker-0 has 2 processors and the{'\n'}  machine needs 8; worker-1 has 2{'\n'}  processors and the machine needs 8; …
              </pre>
            </figure>
            <p>Right, for a machine that has to be in one server.</p>
          </Reveal>
          <Reveal delay={0.12}>
            <figure className="term term--on">
              <figcaption>Astride, on the same four</figcaption>
              <pre>
                <b>$ {COMMAND}</b>
                {'\n'}       Phase: running{'\n'}      Worker: worker-0{'\n'}  Processors: 8 of at most 8{'\n'}        <mark>Lent: 2 on worker-1, 2 on worker-2, 2 on worker-3</mark>
              </pre>
            </figure>
            <p>Inside is one Linux with eight processors and one memory.</p>
          </Reveal>
        </div>
        <ul className="asked__more">
          {MORE.map(([title, words], i) => (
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
