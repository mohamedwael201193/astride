/** Which servers and which build a number or a recording is of, as data.py found it at the head of the result. */
export type Build = { day: string; servers: number; each: number | null; tree: string | null; earlier: boolean; physical?: boolean };

const MANY = ['no', 'one', 'two', 'three', 'four', 'five', 'six', 'seven', 'eight', 'nine', 'ten', 'eleven', 'twelve'];
export const many = (n: number) => MANY[n] ?? String(n);

export const day = (of: string) => new Date(`${of}T00:00:00Z`).toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric', timeZone: 'UTC' });

/** "on two servers of four processors each" */
export const on = (build: Build) => `${many(build.servers)} ${build.physical ? 'physical ' : ''}servers${build.each ? ` of ${many(build.each)} processors each` : ''}`;

export const which = (build: Build) =>
  build.earlier ? `an earlier build, for two servers only${build.tree ? ` (vmm sources ${build.tree})` : ''}` : build.tree ? `the vmm sources ${build.tree}` : 'a build that is not said';
