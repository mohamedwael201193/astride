// Runs only while the site is built: each page as it is before any program runs.
import { renderToString } from 'react-dom/server';

import { App } from './App';
import { find, PATHS } from './routes';

export { PATHS };
export async function made(path: string) {
  const { title, about, load } = find(path);
  const { default: Page } = await load();
  return { title, about, html: renderToString(<App path={path} first={Page} />) };
}
