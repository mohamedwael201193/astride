// After `vite build`: writes each page as a file of its own, so that the words are there before any program is.
import { mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { pathToFileURL } from 'node:url';

import { build } from 'vite';

await build({ logLevel: 'warn', build: { ssr: 'src/made.tsx', outDir: 'dist-made', emptyOutDir: true, copyPublicDir: false }, ssr: { noExternal: true } });
const { made, PATHS } = await import(pathToFileURL(join(process.cwd(), 'dist-made/made.js')).href);
const shell = readFileSync('dist/index.html', 'utf8');
const quoted = (words) => words.replaceAll('&', '&amp;').replaceAll('"', '&quot;');
for (const path of PATHS) {
  const { title, about, html } = await made(path);
  const page = shell
    .replace(/<title>.*?<\/title>/, () => `<title>${quoted(title)}</title>`)
    .replace(/(<meta name="description" content=")[^"]*/, (_, before) => before + quoted(about))
    .replace(/(<meta property="og:title" content=")[^"]*/, (_, before) => before + quoted(title))
    .replace(/(<meta property="og:description" content=")[^"]*/, (_, before) => before + quoted(about))
    .replace('<div id="root"></div>', () => `<div id="root">${html}</div>`);
  const file = join('dist', path === '/' ? 'index.html' : path === '/404' ? '404.html' : `${path}.html`);
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, page);
}
rmSync('dist-made', { recursive: true });
console.log(`${PATHS.length} pages written`);
