import type { Found } from '../../build/text';

/** The places that have every word that was asked for, those that have them in the heading first, and the words around the first. */
export function finds(all: Found[], asked: string, most = 9): (Found & { near: string })[] {
  const words = asked.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return [];
  return all
    .map((one) => {
      const [head, text] = [`${one.head} ${one.page}`.toLowerCase(), one.text.toLowerCase()];
      let worth = 0;
      for (const word of words) {
        const inHead = head.indexOf(word);
        const inText = text.indexOf(word);
        if (inHead < 0 && inText < 0) return null;
        worth += (inHead >= 0 ? (one.head.toLowerCase().includes(word) ? 12 : 4) : 0) + (inText >= 0 ? 1 + Math.min(3, text.split(word).length - 2) : 0);
      }
      const first = Math.max(0, text.indexOf(words[0]!));
      const from = first < 50 ? 0 : one.text.indexOf(' ', first - 40) + 1;
      return { ...one, worth, near: `${from ? '… ' : ''}${one.text.slice(from, from + 120).trimEnd()}${one.text.length > from + 120 ? ' …' : ''}` };
    })
    .filter((one) => one !== null)
    .sort((a, b) => b.worth - a.worth)
    .slice(0, most);
}
