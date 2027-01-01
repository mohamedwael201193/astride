import { useEffect, useRef, useState } from 'react';

import type { Page } from '../../build/text';
import { usePath } from '../lib/router';
import { codeIsPublic } from '../ui/Code';
import { End } from '../ui/End';
import { Nav } from '../ui/Nav';
import { FIGURES } from './figures';
import { Find } from './Find';
import { PAGES } from './pages';
import './docs.css';

/** The pages whose commands take something from the repository. */
const RUNS = ['start', 'agents', 'measures'];
const texts = import.meta.glob<{ default: Page }>('./text/*.md');
const loaded = new Map<string, Page>();
/** Before a page is shown, or built, its text is here. */
export async function ready(slug: string) {
  if (!loaded.has(slug)) loaded.set(slug, (await texts[`./text/${slug}.md`]!()).default);
}

export default function Docs() {
  const slug = usePath().split('/')[2] ?? 'start';
  const page = loaded.get(slug)!;
  const at = PAGES.findIndex((one) => one.slug === slug);
  const parts = [...new Set(PAGES.map((one) => one.part))];
  const text = useRef<HTMLElement>(null);
  const [here, setHere] = useState('');
  const [open, setOpen] = useState(false);
  useEffect(() => setOpen(false), [slug]);

  // Which part is read: the last heading that has gone over the upper third.
  useEffect(() => {
    const heads = [...text.current!.querySelectorAll<HTMLElement>('h2[id], h3[id]')];
    const look = () => setHere(heads.filter((one) => one.getBoundingClientRect().top < innerHeight * 0.3).at(-1)?.id ?? '');
    look();
    addEventListener('scroll', look, { passive: true });
    return () => removeEventListener('scroll', look);
  }, [slug]);
  // The buttons that copy are made with the text, so they are answered here.
  const press = (event: React.MouseEvent) => {
    const button = (event.target as Element).closest<HTMLButtonElement>('.copy');
    const code = button?.parentElement?.querySelector('pre');
    if (!button || !code) return;
    // Of what a console showed only what was typed.
    const all = code.innerText;
    const copied = button.parentElement!.dataset.lang === 'console' ? all.split('\n').filter((line) => line.startsWith('$ ')).map((line) => line.slice(2)).join('\n') : all;
    void navigator.clipboard.writeText(copied.trimEnd()).then(() => {
      button.textContent = 'Copied';
      setTimeout(() => (button.textContent = 'Copy'), 1600);
    });
  };
  const toc = page.toc.filter((one) => one.level < 4);
  // How far it is read: a wire under the head of the page that gets hot.
  const read = useRef<HTMLElement>(null);
  useEffect(() => {
    const look = () => {
      const { top, height } = text.current!.getBoundingClientRect();
      read.current?.style.setProperty('--read', String(Math.min(1, Math.max(0, (innerHeight * 0.5 - top) / Math.max(1, height - innerHeight * 0.3)))));
    };
    look();
    addEventListener('scroll', look, { passive: true });
    return () => removeEventListener('scroll', look);
  }, [slug]);
  return (
    <div data-ground="page" className="docs">
      <Nav>
        <Find />
        <Light />
      </Nav>
      <i className="docs__read" ref={read} aria-hidden />
      <div className="docs__three wrap">
        <aside className="tree" aria-label="All of the docs" data-open={open || undefined}>
          <button className="tree__open" aria-expanded={open} onClick={() => setOpen(!open)}>
            {PAGES[at]!.part}: {page.title}
          </button>
          <nav aria-label="Documentation">
            <a className="tree__all" href="/docs">
              All of the docs
            </a>
            {parts.map((part) => (
              <div key={part}>
                <p>{part}</p>
                <ul>
                  {PAGES.filter((one) => one.part === part).map((one) => (
                    <li key={one.slug}>
                      <a href={`/docs/${one.slug}`} aria-current={one.slug === slug ? 'page' : undefined}>
                        {one.name}
                      </a>
                    </li>
                  ))}
                </ul>
              </div>
            ))}
          </nav>
        </aside>
        <main id="main" tabIndex={-1}>
          <article className="text" ref={text} onClick={press} key={slug}>
            <h1>{page.title}</h1>
            <p className="text__lead" dangerouslySetInnerHTML={{ __html: page.lead }} />
            <p className="text__about">
              {PAGES[at]!.part}, {minutes(page.words)}
            </p>
            {!codeIsPublic && RUNS.includes(slug) && <p className="text__note">The code opens when the work is handed in. Until then the commands here have nothing to fetch.</p>}
            {page.blocks.map((block, i) => {
              if ('html' in block) return <div key={i} dangerouslySetInnerHTML={{ __html: block.html }} />;
              const Drawn = FIGURES[block.figure];
              return Drawn ? <Drawn key={i} /> : null;
            })}
          </article>
          <nav className="turn" aria-label="Previous and next page">
            {PAGES[at - 1] && (
              <a href={`/docs/${PAGES[at - 1]!.slug}`} rel="prev">
                <small>Previous</small>
                {PAGES[at - 1]!.name}
              </a>
            )}
            {PAGES[at + 1] && (
              <a href={`/docs/${PAGES[at + 1]!.slug}`} rel="next">
                <small>Next</small>
                {PAGES[at + 1]!.name}
              </a>
            )}
          </nav>
        </main>
        <aside className="toc" aria-label="This page">
          {toc.length > 1 && (
            <nav aria-label="On this page">
              <p>On this page</p>
              <ul>
                {toc.map((one) => (
                  <li key={one.id} data-level={one.level}>
                    <a href={`#${one.id}`} aria-current={here === one.id || undefined}>
                      {one.text}
                    </a>
                  </li>
                ))}
              </ul>
            </nav>
          )}
        </aside>
      </div>
      <End />
    </div>
  );
}

const minutes = (words: number) => {
  const many = Math.max(1, Math.round(words / 200));
  return many === 1 ? 'a minute to read' : `${many} minutes to read`;
};

/** The light of the room, for reading. */
export function Light() {
  const [dark, setDark] = useState<boolean>();
  useEffect(() => setDark(document.documentElement.dataset.theme === 'dark'), []);
  return (
    <button
      className="light"
      aria-pressed={dark === false}
      onClick={() => {
        const now = dark ? 'light' : 'dark';
        document.documentElement.dataset.theme = now;
        localStorage.setItem('light', now);
        setDark(!dark);
      }}
    >
      {dark === false ? 'Lights off' : 'Lights on'}
    </button>
  );
}
