import json from '../data/measured.json';
import type { Marathon } from '../data/measured';
import { thousands } from '../lib/use';

const marathons = ((json as { marathons: unknown }).marathons ?? []) as Marathon[];

const RANK = ['power', 'reset', 'killed'];
const WAS = { power: 'lost its power', reset: 'was reset', killed: 'was killed' };

/** Of the runs on separate servers the one with the most losses, lost power before resets and these before kills, if nothing in it was as it should not be. */
export const best = marathons
  .filter((one) => one.real && !one.failed && !one.wrong && !one.broken)
  .sort((a, b) => RANK.indexOf(a.how) - RANK.indexOf(b.how) || b.losses - a.losses)[0];

export const headline = best && {
  what: `${thousands(best.losses)} times`,
  came: `a borrowed server ${WAS[best.how]} under a running machine, for ${best.hours === 1 ? 'an hour' : `${best.hours} hours`}. It took ${thousands(best.orders)} orders meanwhile, and lost none.`,
};
