import { Backdrop } from '../ui/Backdrop';
import { End } from '../ui/End';
import { Lit } from '../ui/Lit';
import { Nav } from '../ui/Nav';
import { Find } from './Find';
import { PAGES } from './pages';
import './index.css';

/** What people come for, and the page that has it. */
const WANTS = [
  ['start', 'Make a machine larger than a server', 'vx machine create "$DEBIAN" --cpus 8 --memory 2G'],
  ['keep', 'Have it go on when its home dies', 'vx machine keep "$M" --hold --every 5'],
  ['commands', 'See what each loss would cost', 'sudo halves look "$M"'],
  ['measures', 'Count our numbers again', './verify'],
] as const;

/** Where the documentation begins: what one may want, and every page. */
export default function Index() {
  const parts = [...new Set(PAGES.map((one) => one.part))];
  return (
    <div data-ground="night" className="index">
      <Backdrop />
      <Nav ground="night">
        <Find />
      </Nav>
      <main id="main" tabIndex={-1} className="before-it">
        <section className="index__head" data-ground="night" aria-labelledby="index-title">
          <div className="wrap">
            <Lit as="h1" id="index-title" lines={['What do you', 'want to do?']} warm now />
            <ul>
              {WANTS.map(([slug, want, code]) => (
                <li key={slug}>
                  <a href={`/docs/${slug}`}>
                    <b>{want}</b>
                    <code>{code}</code>
                  </a>
                </li>
              ))}
            </ul>
          </div>
        </section>
        <section className="index__all" data-ground="night" aria-label="All pages">
          <div className="wrap">
            {parts.map((part) => (
              <div key={part}>
                <h2>{part}</h2>
                <ul>
                  {PAGES.filter((one) => one.part === part).map((one) => (
                    <li key={one.slug}>
                      <a href={`/docs/${one.slug}`}>
                        <b>{one.name}</b>
                        <span>{one.about}</span>
                      </a>
                    </li>
                  ))}
                </ul>
              </div>
            ))}
          </div>
        </section>
      </main>
      <div className="before-it">
        <End />
      </div>
    </div>
  );
}
