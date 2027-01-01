// Pictures of every page at five sizes, to be looked at: npm run build && npm run preview, then node shots.mjs [address]
import { mkdirSync } from 'node:fs';

import { chromium } from '@playwright/test';

const at = process.argv[2] ?? 'http://localhost:5181';
const SIZES = { phone: [390, 844], tablet: [768, 1024], small: [1024, 768], wide: [1440, 900], large: [1920, 1080] };
/** Of each page the places that are looked at; none: its head. */
const PAGES = {
  '/': ['top', 'how', 'asks', 'count', 'database', 'home-dies', 'hours', 'lot', 'limits', 'try'],
  '/play': ['hall', 'rules', 'losses', 'printer'],
  '/how': ['halves', 'page', 'lot', 'closely', 'threads', 'keep'],
  '/results': ['speed', 'count', 'programs', 'losses', 'run', 'database', 'files'],
  '/docs': [],
  '/docs/start': [],
  '/docs/keep': [],
  '/docs/lots': [],
  '/docs/faults': [],
  '/404': [],
};
mkdirSync('shots', { recursive: true });
const browser = await chromium.launch({ channel: 'chrome', args: ['--enable-gpu', '--ignore-gpu-blocklist'] });
let wrong = 0;
for (const [size, [width, height]] of Object.entries(SIZES)) {
  const touch = width < 1000;
  const page = await (await browser.newContext({ viewport: { width, height }, isMobile: touch, hasTouch: touch })).newPage();
  page.on('pageerror', (error) => (wrong++, console.log(size, error.message)));
  page.on('console', (said) => {
    // Without the live servers the one question to them is answered by a 404, which a browser writes down.
    if (said.type() === 'error' && !said.location().url.includes('/live/')) (wrong++, console.log(size, said.text()));
  });
  for (const [path, places] of Object.entries(PAGES)) {
    await page.goto(at + path);
    await page.waitForTimeout(path === '/' || path === '/play' ? 4000 : 1000);
    const name = `shots/${size}${path.replaceAll('/', '-')}`;
    await page.screenshot({ path: `${name}.png` });
    for (const place of places) {
      await page.evaluate((id) => document.getElementById(id)?.scrollIntoView({ behavior: 'instant' }), place);
      await page.waitForTimeout(1800);
      await page.screenshot({ path: `${name}-${place}.png` });
    }
    // Against the size that was asked for: the window of a phone grows with what is in it.
    const over = (await page.evaluate(() => document.documentElement.scrollWidth)) - width;
    if (over > 0) (wrong++, console.log(`${size} ${path} is ${over} pixels wider than the window`));
  }
}
await browser.close();
console.log(wrong ? `${wrong} things are wrong` : 'nothing wrong was seen by the program; look at shots/');
process.exit(wrong ? 1 : 0);
