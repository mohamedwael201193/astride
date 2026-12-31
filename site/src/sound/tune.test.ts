import { describe, expect, it } from 'vitest';

import { CPUS, SERVERS } from '../machine/state';
import { NOTES, pitch, SIDE, TUNE } from './tune';

describe('the tune', () => {
  it('has a note for each processor and a side for each server', () => {
    expect(NOTES).toHaveLength(CPUS);
    expect(SIDE).toHaveLength(SERVERS);
    expect(SIDE[0]).toBe(0);
  });
  it('has every processor in it, so that one that is missing would be heard', () => {
    for (let cpu = 0; cpu < CPUS; cpu++) expect(TUNE).toContain(cpu);
  });
  it('goes on an octave higher', () => expect(pitch(8)).toBeCloseTo(NOTES[0]! * 2));
});
