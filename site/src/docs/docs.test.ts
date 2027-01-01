import { readdirSync, readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

import { factsOf, filled, page, slug } from '../../build/text';
import faults from '../data/faults.json';
import opening from '../data/opening.json';
import sentences from '../data/said.json';
import { find, PATHS } from '../routes';
import { FIGURES } from './figures';
import { finds } from './finds';
import { PAGES } from './pages';

const all = readdirSync('src/docs/text').map((file) => ({ slug: file.replace('.md', ''), source: readFileSync(`src/docs/text/${file}`, 'utf8') }));
const made = (facts: Record<string, string | null>) => all.map(({ slug: of, source }) => page(of, source, facts, (code) => `<pre>${code}</pre>`, null));
const places = readdirSync('src', { recursive: true, encoding: 'utf8' })
  .filter((file) => file.endsWith('.tsx'))
  .flatMap((file) => [...readFileSync(`src/${file}`, 'utf8').matchAll(/\bid="([\w-]+)"/g)].map((found) => found[1]!));
const said = factsOf(sentences, opening) as Record<string, string | null>;
const none = Object.fromEntries(Object.keys(said).map((name) => [name, null]));

describe('the text of the documentation', () => {
  it('has a page for each that is listed, and no other', () => expect(all.map((one) => one.slug).sort()).toEqual(PAGES.map((one) => one.slug).sort()));
  it('is whole with every number missing: nothing is left half said', () => {
    for (const { page: one } of made(none)) {
      expect(one.title).toBeTruthy();
      expect(one.lead).toBeTruthy();
      expect(JSON.stringify(one.blocks)).not.toMatch(/\{\{|undefined|null/);
    }
  });
  it('leads only to pages, places and figures that are there', () => {
    const pages = made(said);
    for (const { page: one } of pages)
      for (const block of one.blocks) {
        if ('figure' in block) expect(FIGURES[block.figure], block.figure).toBeTruthy();
        else
          for (const [, href] of block.html.matchAll(/href="([^"]+)"/g)) {
            if (!href!.startsWith('/')) continue;
            const [path, id] = href!.split('#');
            expect(PATHS, `${one.slug} leads to ${href}`).toContain(path);
            // The heads of the faults come with their list.
            const own = path === '/docs/faults' ? (faults ?? []).map((part) => slug(part.title)) : [];
            // Of the other pages the place has to be written somewhere.
            if (id && !path!.startsWith('/docs')) expect(places, href).toContain(id);
            else if (id) expect([...own, ...(pages.find((other) => `/docs/${other.page.slug}` === path)?.page.toc.map((head) => head.id) ?? [])]).toContain(id);
          }
      }
  });
  it('takes out what has no number, and the heading over nothing', () => {
    const text = '# T\n\nLead.\n\n## A\n\nIt is {{x}}.\n\n## B\n\n- one {{x}}\n- two {{y}}\n\n```\n{{x}} stays\n```';
    const now = filled(text, { x: null, y: '2' });
    expect(now).not.toContain('## A');
    expect(now).toContain('- two 2');
    expect(now).not.toContain('- one');
    expect(now).toContain('{{x}} stays');
    expect(() => filled('{{z}}', {})).toThrow();
  });
});

describe('the search', () => {
  const found = made(said).flatMap((one) => one.found);
  it('finds a heading before a mention', () => expect(finds(found, 'stand-in')[0]!.slug).toBe('processors'));
  it('wants every word', () => {
    expect(finds(found, 'lot home').length).toBeGreaterThan(0);
    expect(finds(found, 'lot zeppelin')).toEqual([]);
    expect(finds(found, '  ')).toEqual([]);
  });
});

describe('the addresses', () => {
  it('has a title for each', () => PATHS.forEach((path) => expect(find(path).title).toBeTruthy()));
  it('knows what is not there', () => expect(find('/docs/nothing').title).toMatch(/Not here/));
});
