import type { Route } from './lib/router';
import { PAGES } from './docs/pages';

const NAME = 'Astride';
const landing: Route = {
  title: 'Astride: kill this computer',
  about: 'One running Linux machine, spread over several servers. Any server it borrows can vanish, and every program goes on. Kept with one command, it goes on if its home dies as well, with its connections open.',
  load: () => import('./landing/Landing'),
};
const play: Route = { title: `Play, ${NAME}`, about: 'Switch servers off under a running computer, be the network between them, and print the receipt of every loss.', load: () => import('./play/Play') };
const how: Route = { title: `How it works, ${NAME}`, about: 'A live move that stops halfway, and why any server it borrows can vanish.', load: () => import('./how/How') };
const results: Route = { title: `Results, ${NAME}`, about: 'Every number of this site, with the raw file that it is from.', load: () => import('./results/Results') };
const docs: Route = { title: `Docs, ${NAME}`, about: 'How to start, how to keep a machine, how it works, and how it was measured.', load: () => import('./docs/Index') };
const lost: Route = { title: `Not here, ${NAME}`, about: 'There is no such page.', load: () => import('./landing/NotFound') };

const pages = new Map(
  PAGES.map((page): [string, Route] => [`/docs/${page.slug}`, { title: `${page.name}, ${NAME}`, about: page.about, load: () => import('./docs/Docs').then(async (all) => (await all.ready(page.slug), all)) }]),
);

/** The same page for the same address, always the same one. */
export function find(path: string): Route {
  if (path === '/') return landing;
  if (path === '/play') return play;
  if (path === '/how') return how;
  if (path === '/results') return results;
  if (path === '/docs') return docs;
  return pages.get(path) ?? lost;
}
/** What is made into files when the site is built. */
export const PATHS = ['/', '/play', '/how', '/results', '/docs', ...PAGES.map((one) => `/docs/${one.slug}`), '/404'];
