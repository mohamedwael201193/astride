import { describe, expect, it } from 'vitest';

import { CHAPTERS, CPUS, ENDS, HOME, NEXT, story } from '../machine/state';
import { flatOf } from './FlatStory';

const at = (of: number) => flatOf(story(of));
const runs = ({ of }: ReturnType<typeof at>, server: number) => of[server]!.flatMap((state, cpu) => (state === 'runs' ? [cpu] : []));

describe('the story without the scene', () => {
  it('has every processor on its server at first', () => expect([0, 1, 2, 3].map((server) => runs(at(2), server))).toEqual([[0, 1], [2, 3], [4, 5], [6, 7]]));
  it('tells home before worker-2 goes dark, and goes on there', () => {
    expect(at(4.5).of[HOME]!.slice(4, 6)).toEqual(['told', 'told']);
    expect(at(5)).toMatchObject({ dark: [2] });
    expect(runs(at(5), HOME)).toEqual([0, 1, 4, 5]);
  });
  it('is dark when the home dies, and then goes on at another server', () => {
    const gone = at(6.1);
    expect(gone.dark).toContain(HOME);
    expect([0, 1, 2, 3].flatMap((server) => runs(gone, server))).toEqual([]);
    const end = at(CHAPTERS + ENDS);
    expect(end.home).toBe(NEXT);
    expect([0, 1, 2, 3].flatMap((server) => runs(end, server)).sort()).toHaveLength(CPUS);
  });
});
