// After `vite build`: writes each page as a file of its own, so that the words are there before any program is.
import { mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { pathToFileURL } from 'node:url';

import { build } from 'vite';

await build({ logLevel: 'warn', build: { ssr: 'src/made.tsx', outDir: 'dist-made', emptyOutDir: true, copyPublicDir: false }, ssr: { noExternal: true } });
const { made, PATHS } = await import(pathToFileURL(join(process.cwd(), 'dist-made/made.js')).href);
const shell = readFileSync('dist/index.html', 'utf8');
const manifest = JSON.parse(readFileSync('dist/.vite/manifest.json', 'utf8'));
/** What a page needs before it can be shown as it is: its styles, its two or three faces, and its program, which may come a little later. */
const needs = (entries) => {
  const seen = new Set();
  const walk = (key) => {
    if (seen.has(key)) return;
    seen.add(key);
    manifest[key].imports?.forEach(walk);
  };
  entries.forEach(walk);
  const all = [...seen].map((key) => manifest[key]);
  const styles = [...new Set(all.flatMap((one) => one.css ?? []))].filter((file) => !shell.includes(file));
  const programs = all.map((one) => one.file).filter((file) => !shell.includes(file));
  const faces = Object.values(manifest).map((one) => one.file).filter((file) => /(bitcount|jersey|hanken).*woff2$/.test(file));
  return [
    ...faces.map((file) => `<link rel="preload" as="font" type="font/woff2" href="/${file}" crossorigin />`),
    ...styles.map((file) => `<link rel="stylesheet" href="/${file}" />`),
    ...programs.map((file) => `<link rel="modulepreload" href="/${file}" />`),
  ].join('\n    ');
};
const OF = { '/': 'src/landing/Landing.tsx', '/play': 'src/play/Play.tsx', '/how': 'src/how/How.tsx', '/results': 'src/results/Results.tsx', '/docs': 'src/docs/Index.tsx', '/404': 'src/landing/NotFound.tsx' };
const source = (path) => (OF[path] ? [OF[path]] : ['src/docs/Docs.tsx', `src/docs/text/${path.slice(6)}.md`]);
const quoted = (words) => words.replaceAll('&', '&amp;').replaceAll('"', '&quot;');
for (const path of PATHS) {
  const { title, about, html } = await made(path);
  const page = shell
    .replace(/<title>.*?<\/title>/, () => `<title>${quoted(title)}</title>`)
    .replace(/(<meta name="description" content=")[^"]*/, (_, before) => before + quoted(about))
    .replace(/(<meta property="og:title" content=")[^"]*/, (_, before) => before + quoted(title))
    .replace(/(<meta property="og:description" content=")[^"]*/, (_, before) => before + quoted(about))
    .replace('</head>', () => `  ${needs(source(path))}\n  </head>`)
    .replace('<div id="root"></div>', () => `<div id="root" data-of="${path}">${html}</div>`);
  const file = join('dist', path === '/' ? 'index.html' : path === '/404' ? '404.html' : `${path}.html`);
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, page);
}
rmSync('dist-made', { recursive: true });
rmSync('dist/.vite', { recursive: true });
console.log(`${PATHS.length} pages written`);
