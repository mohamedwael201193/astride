/** A colour of tokens.css, for what is drawn on a canvas. */
export const token = (name: string) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();
