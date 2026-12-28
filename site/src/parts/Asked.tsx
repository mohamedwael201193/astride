import { Reveal } from '../ui/Reveal';
import { Rise } from '../ui/Rise';

const COMMAND = 'vx machine create debian --cpus 8 --memory 2G';

/** The same request to two builds, on the same two servers. The words are what they printed. */
export function Asked() {
  return (
    <section className="asked" aria-labelledby="asked-title">
      <div className="wrap">
        <div id="asked-title">
          <Rise text={'Eight processors,\nand no server has more than four.'} />
        </div>
        <div className="asked__two">
          <Reveal>
            <figure className="term">
              <figcaption>virtax 0.1.25</figcaption>
              <pre>
                <b>$ {COMMAND}</b>
                {'\n'}error: no worker has room for the machine{'\n'}  why: every worker lacks processors:{'\n'}  worker-0 has 4 processors and the{'\n'}  machine needs 8; worker-1 has 4{'\n'}  processors and the machine needs 8
              </pre>
            </figure>
            <p>Right, for a machine that has to be in one server.</p>
          </Reveal>
          <Reveal delay={0.12}>
            <figure className="term term--on">
              <figcaption>Astride, the same two servers</figcaption>
              <pre>
                <b>$ {COMMAND}</b>
                {'\n'}       Phase: running{'\n'}      Worker: worker-0{'\n'}  Processors: 8 of at most 8{'\n'}        <mark>Lent: 4 of them run on worker-1</mark>
                {'\n'}      Memory: 2 GiB of at most 2 GiB
              </pre>
            </figure>
            <p>Inside is an ordinary Linux with eight processors and one memory.</p>
          </Reveal>
        </div>
      </div>
    </section>
  );
}
