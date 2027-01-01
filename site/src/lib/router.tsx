// The few pages of the site, each loaded when it is wanted. Links are plain links: with the program they change the page
// in place, without it they load it.
import { late } from './late';
import { type AnchorHTMLAttributes, type ComponentType, createContext, type MouseEvent, useContext, useEffect, useState } from 'react';

export type PageProps = { path: string };
export type Loaded = { default: ComponentType<PageProps> };
export type Route = { title: string; about: string; load: () => Promise<Loaded> };

const Where = createContext<{ path: string; go: (to: string) => void }>({ path: '/', go: () => {} });
export const usePath = () => useContext(Where).path;

export const tidy = (path: string) => (path.replace(/\/index\.html$/, '/').replace(/(.)\/+$/, '$1') || '/');
/** Whether a click is ours, or means a new tab, a download or another site. */
export const isOurs = (event: Pick<MouseEvent, 'button' | 'metaKey' | 'ctrlKey' | 'shiftKey' | 'altKey' | 'defaultPrevented'>, href: string) =>
  !event.defaultPrevented && event.button === 0 && !event.metaKey && !event.ctrlKey && !event.shiftKey && !event.altKey && href.startsWith('/') && !/\.\w+$/.test(href.split('#')[0]!);

export function Router({ first, find, start }: { first: ComponentType<PageProps>; find: (path: string) => Route; start: string }) {
  const [now, setNow] = useState({ path: start, Page: first });
  const go = async (to: string, back = false) => {
    const url = new URL(to, location.href);
    const path = tidy(url.pathname);
    const same = path === tidy(location.pathname) && !back;
    if (!back) {
      history.replaceState({ y: scrollY }, '');
      history.pushState({ y: 0 }, '', url);
    }
    if (!same) {
      const route = find(path);
      // What cannot be loaded in place is loaded whole.
      const page = await late(route.load, undefined, [300, 1200]).catch(() => null);
      if (!page) return location.assign(url);
      const { default: Page } = page;
      document.title = route.title;
      setNow({ path, Page });
    }
    // Once the page is there.
    requestAnimationFrame(() =>
      requestAnimationFrame(() => {
        const place = url.hash && document.getElementById(decodeURIComponent(url.hash.slice(1)));
        if (back) scrollTo({ top: (history.state as { y?: number } | null)?.y ?? 0, behavior: 'instant' });
        else if (place) place.scrollIntoView({ behavior: same && !matchMedia('(prefers-reduced-motion: reduce)').matches ? 'smooth' : 'instant' });
        else scrollTo({ top: 0, behavior: 'instant' });
        if (!same) document.getElementById('main')?.focus({ preventScroll: true });
      }),
    );
  };
  useEffect(() => {
    history.scrollRestoration = 'manual';
    const back = () => void go(location.href, true);
    // Links in text that was made from Markdown are caught here as well.
    const click = (event: globalThis.MouseEvent) => {
      const link = (event.target as Element).closest?.('a');
      const href = link?.getAttribute('href');
      if (!link || !href || link.target || !isOurs(event as never, href.startsWith('#') ? `/${href}` : href)) return;
      event.preventDefault();
      void go(href);
    };
    addEventListener('popstate', back);
    document.addEventListener('click', click);
    if (location.hash) requestAnimationFrame(() => document.getElementById(decodeURIComponent(location.hash.slice(1)))?.scrollIntoView());
    return () => {
      removeEventListener('popstate', back);
      document.removeEventListener('click', click);
    };
  }, []); // eslint-disable-line
  const { Page, path } = now;
  return (
    <Where.Provider value={{ path, go: (to) => void go(to) }}>
      <Page path={path} />
    </Where.Provider>
  );
}

export function Link({ to, ...rest }: { to: string } & AnchorHTMLAttributes<HTMLAnchorElement>) {
  const path = usePath();
  return <a href={to} aria-current={to === path ? 'page' : undefined} {...rest} />;
}
export const useGo = () => useContext(Where).go;
