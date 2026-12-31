import json from '../data/measured.json';
import type { Marathon } from '../data/measured';
import { thousands } from '../lib/use';

const marathons = ((json as { marathons: unknown }).marathons ?? []) as Marathon[];

/** Of the runs on separate servers the one with the most losses, resets before kills, if nothing in it was as it should not be. */
export const best = marathons
  .filter((one) => one.real && !one.failed && !one.wrong && !one.broken)
  .sort((a, b) => Number(b.how === 'reset') - Number(a.how === 'reset') || b.losses - a.losses)[0];

export const headline = best && {
  what: `${thousands(best.losses)} times`,
  came: `a borrowed server was ${best.how === 'reset' ? 'reset' : 'killed'} under a running machine, for ${best.hours === 1 ? 'an hour' : `${best.hours} hours`}. It took ${thousands(best.orders)} orders meanwhile, and lost none.`,
};
