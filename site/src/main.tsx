import '@fontsource-variable/azeret-mono';
import '@fontsource-variable/big-shoulders';
import '@fontsource-variable/red-hat-text';
import './styles/base.css';

import { MotionConfig } from 'framer-motion';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';

import Landing from './landing/Landing';
import NotFound from './landing/NotFound';

// The page is one; any other address has none.
const here = ['/', '/index.html'].includes(location.pathname);

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <MotionConfig reducedMotion="user">
      {here ? <Landing /> : <NotFound />}
    </MotionConfig>
  </StrictMode>,
);
