// The documentation is written in Markdown (src/docs/text), and made into pages when the site is built: headings with
// anchors, code in the site's own colours, places for figures, and the numbers of data.py in the places marked {{so}}.
// A sentence whose number was not measured is left out with its paragraph; nothing is put in its place.
import { readdirSync, readFileSync } from 'node:fs';
import { basename, resolve } from 'node:path';

import { marked, type Tokens } from 'marked';
import { createCssVariablesTheme, createHighlighter } from 'shiki';
import type { Plugin } from 'vite';

export type Block = { html: string } | { figure: string };
export type Page = { slug: string; title: string; lead: string; blocks: Block[]; toc: { id: string; text: string; level: number }[]; words: number };
export type Found = { slug: string; page: string; id: string; head: string; text: string };
export type Facts = Record<string, string | null | undefined>;

export const slug = (text: string) =>
  text
    .toLowerCase()
    .replace(/<[^>]+>|&\w+;/g, '')
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-|-$/g, '');

const MANY = ['no', 'one', 'two', 'three', 'four', 'five', 'six', 'seven', 'eight', 'nine', 'ten', 'eleven', 'twelve'];
/** What the text may ask for: the sentences of data.py, and what is known of the recorded games. */
export function factsOf(said: Facts, games: { day: string; many: number; resets: number; where: string } | null): Facts {
  const word = (many: number) => MANY[many] ?? String(many);
  return {
    ...said,
    'games': games && word(games.many),
    'games-reset': games && word(games.resets),
    'games-where': games && games.where,
    'games-day': games && new Date(`${games.day}T00:00:00Z`).toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric', timeZone: 'UTC' }),
  };
}

/** Puts the facts in, and takes out each paragraph, item or row that wants one that is not there. */
export function filled(source: string, facts: Facts) {
  const fenced: string[] = [];
  const kept = source.replace(/^```[\s\S]*?^```$/gm, (code) => `\u0000${fenced.push(code) - 1}\u0000`);
  const put = (part: string) => {
    let whole = true;
    const now = part.replace(/\{\{([\w-]+)\}\}/g, (_, name: string) => {
      const fact = facts[name];
      if (fact === undefined) throw new Error(`the text wants {{${name}}}, and data.py says nothing by that name`);
      if (fact === null) whole = false;
      return fact ?? '';
    });
    return whole ? now : null;
  };
  const blocks = kept.split(/\n{2,}/).map((block) => {
    if (/^(- |\d+\. |\|)/.test(block)) {
      const items = block.split(/\n(?=- |\d+\. |\|)/).map(put);
      return items.filter((one) => one !== null).join('\n');
    }
    return put(block) ?? '';
  });
  // A heading with nothing under it goes too.
  const some = blocks.filter((block) => block.trim());
  const level = (block?: string) => /^#+(?= )/.exec(block ?? '')?.[0].length ?? 0;
  for (let i = some.length - 1; i > 0; i--) if (level(some[i]) > 1 && (i === some.length - 1 || (level(some[i + 1]) && level(some[i + 1]) <= level(some[i])))) some.splice(i, 1);
  return some.join('\n\n').replace(/\u0000(\d+)\u0000/g, (_, at: string) => fenced[+at]!);
}

const bare = (html: string) =>
  html
    .replace(/<[^>]+>/g, ' ')
    .replace(/&lt;/g, '<')
    .replace(/&gt;/g, '>')
    .replace(/&amp;/g, '&')
    .replace(/&quot;/g, '"')
    .replace(/&#39;/g, "'")
    .replace(/\s+/g, ' ')
    .replace(/ ([.,;:])/g, '$1')
    .trim();

type Paint = (code: string, lang: string) => string;

export function page(of: string, source: string, facts: Facts, paint: Paint, code: string | null): { page: Page; found: Found[] } {
  const tokens = marked.lexer(filled(source.replace(/\r/g, ''), facts));
  const blocks: Block[] = [];
  const toc: Page['toc'] = [];
  const found: Found[] = [];
  let [title, lead] = ['', ''];
  const renderer = new marked.Renderer();
  renderer.link = function ({ href, tokens: inner }: Tokens.Link) {
    const words = this.parser.parseInline(inner);
    if (href.startsWith('code:')) return code ? `<a href="${code}/${href.endsWith('/') ? 'tree' : 'blob'}/main/${href.slice(5)}">${words}</a>` : words;
    return `<a href="${href}">${words}</a>`;
  };
  const html = (token: Tokens.Generic) => marked.parser([token] as never, { renderer });
  const add = (more: string) => {
    const last = blocks.at(-1);
    if (last && 'html' in last) last.html += more;
    else blocks.push({ html: more });
  };
  for (const token of tokens as Tokens.Generic[]) {
    if (token.type === 'space') continue;
    if (token.type === 'heading') {
      const text = bare(marked.parseInline(token.text) as string);
      if (token.depth === 1) {
        title = text;
        found.push({ slug: of, page: title, id: '', head: title, text: '' });
        continue;
      }
      const id = slug(text);
      toc.push({ id, text, level: token.depth });
      found.push({ slug: of, page: title, id, head: text, text: '' });
      add(`<h${token.depth} id="${id}"><a class="anchor" href="#${id}">${marked.parseInline(token.text)}</a></h${token.depth}>`);
      continue;
    }
    const figure = token.type === 'paragraph' && /^::figure ([\w-]+)$/.exec(token.text);
    if (figure) {
      blocks.push({ figure: figure[1]! });
      continue;
    }
    if (token.type === 'paragraph' && title && !lead && !toc.length) {
      lead = marked.parseInline(token.text, { renderer }) as string;
      found.at(-1)!.text += `${bare(lead)} `;
      continue;
    }
    if (token.type === 'code') add(`<div class="code" data-lang="${token.lang ?? ''}">${paint(token.text, token.lang || 'text')}<button class="copy" type="button">Copy</button></div>`);
    else if (token.type === 'table') add(`<div class="table" tabindex="0" role="region" aria-label="Table">${html(token)}</div>`);
    else add(html(token));
    if (found.length) found.at(-1)!.text += `${bare(token.type === 'code' ? token.text : html(token))} `;
  }
  const words = found.reduce((sum, one) => sum + one.text.split(/\s+/).length, 0);
  return { page: { slug: of, title, lead, blocks, toc, words }, found: found.map((one) => ({ ...one, text: one.text.trim() })) };
}

export function docs(source: string): Plugin {
  const at = resolve('src/docs/text');
  const FIND = 'virtual:find';
  let paint: Paint;
  const facts = (): Facts => {
    const read = (name: string) => JSON.parse(readFileSync(resolve(`src/data/${name}.json`), 'utf8'));
    return factsOf(read('said'), read('opening'));
  };
  const code = () => (process.env.VITE_CODE_IS_PUBLIC === '1' ? source : null);
  return {
    name: 'docs',
    async configResolved() {
      const theme = createCssVariablesTheme({ name: 'site', variablePrefix: '--code-', fontStyle: false });
      const shiki = await createHighlighter({ themes: [theme], langs: ['sh', 'console', 'toml', 'rust', 'typescript', 'json'] });
      paint = (text, lang) => shiki.codeToHtml(text, { lang: lang === 'text' ? 'text' : lang, theme: 'site' });
    },
    resolveId: (id) => (id === FIND ? `\0${FIND}` : undefined),
    load(id) {
      if (id !== `\0${FIND}`) return;
      const all = readdirSync(at).filter((file) => file.endsWith('.md'));
      const found = all.flatMap((file) => {
        this.addWatchFile(resolve(at, file));
        return page(basename(file, '.md'), readFileSync(resolve(at, file), 'utf8'), facts(), (text) => text, null).found;
      });
      return `export default ${JSON.stringify(found)}`;
    },
    transform(text, id) {
      if (!id.endsWith('.md')) return;
      this.addWatchFile(resolve('src/data/said.json'));
      this.addWatchFile(resolve('src/data/opening.json'));
      return { code: `export default ${JSON.stringify(page(basename(id, '.md'), text, facts(), paint, code()).page)}`, map: null };
    },
  };
}
