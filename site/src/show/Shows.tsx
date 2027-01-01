import { many } from '../lib/build';
import { held } from '../proof/proofs';
import { Lit } from '../ui/Lit';
import { Asks } from './Asks';
import { Count } from './Count';
import { Home } from './Home';
import { Hours } from './Hours';
import { Page } from './Page';
import { There } from './There';
import './shows.css';

const ALL = [
  ['asks', 'More than a server has'],
  ['count', 'A server lost in a count'],
  ['database', 'A database and its clients'],
  ...(held ? [['home-dies', 'The home itself']] : []),
  ['hours', 'Hour after hour'],
  ['lot', 'Why nothing is lost'],
] as const;

/** What was done with it, each in its frame. */
export function Shows() {
  return (
    <div className="shows">
      <section className="shows__head" data-ground="night" aria-labelledby="shows-title">
        <div className="wrap">
          <Lit id="shows-title" lines={['Do not believe it.', 'Look at it.']} />
          <div>
            <p>{many(ALL.length)[0]!.toUpperCase() + many(ALL.length).slice(1)} things that it did. Each frame plays what was written down on the servers, and says when that was. The last one is worked out in your browser.</p>
            <ol>
              {ALL.map(([id, name]) => (
                <li key={id}>
                  <a href={`#${id}`}>{name}</a>
                </li>
              ))}
            </ol>
          </div>
        </div>
      </section>
      <Asks />
      <Count />
      <There />
      <Home />
      <Hours />
      <Page />
    </div>
  );
}
