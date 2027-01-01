// The first picture of the computer is a picture of the scene itself: run when the scene changes, with the page served:
//   npx vite --port 5260, then node poster.mjs [address]
import { chromium } from '@playwright/test';
import sharp from 'sharp';

const at = process.argv[2] ?? 'http://localhost:5260/';
/** How much more than the place of the computer is in the picture, on each side: as in kill.css. */
const ROUND = 0.16;
const browser = await chromium.launch({ channel: 'chrome', args: ['--enable-gpu', '--ignore-gpu-blocklist'] });
const page = await (await browser.newContext({ viewport: { width: 1900, height: 1500 } })).newPage();
// Without the games it stands at the first moment.
await page.route(/\/games(\.json|-[\w-]+\.js)/, (route) => route.abort());
await page.goto(at);
await page.waitForSelector('.acts[data-shown="live"]');
await page.waitForTimeout(3500);
const clip = await page.evaluate((round) => {
  const { left, top, width, height } = document.querySelector('.computer').getBoundingClientRect();
  return { x: left - width * round, y: top - height * round, width: width * (1 + 2 * round), height: height * (1 + 2 * round) };
}, ROUND);
await page.addStyleTag({ content: '.acts__front, .nav, .acts__drawn { visibility: hidden !important; }' });
const png = await page.screenshot({ clip });
for (const [name, width] of [['computer', 1000], ['computer-small', 620]]) {
  const { size } = await sharp(png).resize({ width }).webp({ quality: 74, effort: 6 }).toFile(`public/${name}.webp`);
  console.log(name, size);
}
await browser.close();
