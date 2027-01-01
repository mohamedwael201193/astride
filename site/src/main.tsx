import './styles/base.css';

import { createRoot, hydrateRoot } from 'react-dom/client';

import { App } from './App';
import { late } from './lib/late';
import { tidy } from './lib/router';
import { find } from './routes';

const path = tidy(location.pathname);
const root = document.getElementById('root')!;
// The page that was made as the site was built is taken over as it is, once its program is here.
void late(find(path).load)
  .then(({ default: Page }) => {
    const app = <App path={path} first={Page} />;
    if (root.firstElementChild) hydrateRoot(root, app);
    else createRoot(root).render(app);
  });
