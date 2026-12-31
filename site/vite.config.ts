import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

import { docs } from './build/text';
import { brand } from './src/brand';

export default defineConfig({
  plugins: [docs(brand.source), react()],
  build: {
    target: 'es2022',
    // three.js, which loads after the page.
    chunkSizeWarningLimit: 900,
  },
});
