// Pictures of every page at three sizes, to be looked at: npm run build && npm run preview, then node shots.mjs [address]
import { mkdirSync } from 'node:fs';

import { chromium } from '@playwright/test';

const at = process.argv[2] ?? 'http://localhost:5181';
const SIZES = { wide: [1440, 900], tablet: [1024, 768], phone: [390, 844] };
const PAGES = ['/', '/docs/start', '/docs/lots', '/docs/faults', '/results', '/404'];
const PLACES = ['top', 'count', 'how', 'play', 'database', 'try', 'run', 'losses', 'printer', 'rules', 'gains'];
mkdirSync('shots', { recursive: true });
const browser = await chromium.launch({ channel: 'chromium', args: ['--enable-gpu', '--ignore-gpu-blocklist'] });
let wrong = 0;
for (const [size, [width, height]] of Object.entries(SIZES)) {
  const page = await (await browser.newContext({ viewport: { width, height }, isMobile: width < 500, hasTouch: width < 500 })).newPage();
  page.on('pageerror', (error) => (wrong++, console.log(size, error.message)));
  page.on('console', (said) => said.type() === 'error' && (wrong++, console.log(size, said.text())));
  for (const path of PAGES) {
    await page.goto(at + path);
    await page.waitForTimeout(path === '/' ? 4500 : 1200);
    for (const place of path === '/' ? PLACES : ['']) {
      if (place) await page.evaluate((id) => document.getElementById(id)?.scrollIntoView({ behavior: 'instant' }), place);
      await page.waitForTimeout(place ? 1800 : 0);
      await page.screenshot({ path: `shots/${size}${path.replaceAll('/', '-')}${place}.png` });
    }
    const over = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
    if (over > 0) (wrong++, console.log(`${size} ${path} is ${over} pixels wider than the window`));
  }
}
await browser.close();
console.log(wrong ? `${wrong} things are wrong` : 'nothing wrong was seen by the program; look at shots/');
process.exit(wrong ? 1 : 0);
