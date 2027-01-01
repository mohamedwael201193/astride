import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

import { docs } from './build/text';
import { brand } from './src/brand';

export default defineConfig({
  plugins: [docs(brand.source), react(), { name: 'address', transformIndexHtml: (html) => html.replaceAll('%SITE%', brand.site) }],
  // For development only: LIVE=http://localhost:8790 leads /live to a stand-in (try/standin.ts) or to the servers themselves.
  server: process.env.LIVE ? { proxy: { '/live': { target: process.env.LIVE, rewrite: (path) => path.replace(/^\/live/, '') } } } : undefined,
  build: {
    target: 'es2022',
    // For build/pages.mjs, which puts into each page what that page needs.
    manifest: true,
    // three.js, which loads after the page.
    chunkSizeWarningLimit: 900,
  },
});
