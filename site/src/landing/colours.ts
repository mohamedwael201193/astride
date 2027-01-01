import type { Colours } from '../machine/show';

const COLOURS = ['night', 'lit', 'home', 'lender', 'ink'] as const;
/** The colours of the page, for the scene. */
export function coloursOf(element: Element): Colours {
  const style = getComputedStyle(element);
  const token = (of: string) => style.getPropertyValue(`--${of}`).trim();
  return { ...Object.fromEntries(COLOURS.map((of) => [of, token(of)])), hot: token('lit-hot'), text: token('night-text') } as Colours;
}
