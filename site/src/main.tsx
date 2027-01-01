import './styles/base.css';

import { createRoot, hydrateRoot } from 'react-dom/client';

import { App } from './App';
import { late } from './lib/late';
import { tidy } from './lib/router';
import { find } from './routes';

const path = tidy(location.pathname);
const root = document.getElementById('root')!;
const route = find(path);
// The page that was made for this address as the site was built is taken over as it is, once its program is here. For an
// address that is not there a server may send any page: then it is drawn anew.
void late(route.load).then(({ default: Page }) => {
  const app = <App path={path} first={Page} />;
  if (root.dataset.of && find(root.dataset.of) === route) return hydrateRoot(root, app);
  root.replaceChildren();
  createRoot(root).render(app);
});
