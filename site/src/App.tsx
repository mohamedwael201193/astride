import { type ComponentType, StrictMode } from 'react';

import { type PageProps, Router } from './lib/router';
import { find } from './routes';
import { DotsOnce } from './ui/Dots';

export function App({ path, first }: { path: string; first: ComponentType<PageProps> }) {
  return (
    <StrictMode>
      <DotsOnce />
      <Router start={path} first={first} find={find} />
    </StrictMode>
  );
}
