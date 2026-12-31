// Draws the small pictures of public/ that are made of dots: run once, by hand, when the dots change.
import sharp from 'sharp';

const { BAYER, DOTS } = await import('../src/machine/dots.ts');
const [w, h, dot] = [8, 32, 3];
for (const [name, down] of [['dissolve', false], ['dissolve-down', true]]) {
  const px = Buffer.alloc(w * h * 4);
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) {
    const full = ((down ? h - 1 - y : y) + 0.5) / h;
    px[(y * w + x) * 4 + 3] = full > (BAYER[(y % 8) * 8 + x] + 0.5) / 64 ? 255 : 0;
  }
  await sharp(px, { raw: { width: w, height: h, channels: 4 } }).resize(w * dot, h * dot, { kernel: 'nearest' }).png().toFile(`public/${name}.png`);
}
const { writeFileSync } = await import('node:fs');
writeFileSync('public/favicon.svg', `<svg xmlns="http://www.w3.org/2000/svg" viewBox="-11 -20.5 22 22" shape-rendering="crispEdges"><path fill="#0b0a09" d="M-11-20.500h22v22h-22z"/><path fill="#c25c0a" d="${DOTS.inside}"/><path fill="#ffa733" d="${DOTS.glass}${DOTS.foot}"/><path fill="#fff3da" d="${DOTS.filament}"/></svg>\n`);
