/** The pages of the documentation, in the order in which they are read. */
export type Entry = { slug: string; name: string; part: string; about: string };
export const PAGES: Entry[] = [
  { slug: 'start', name: 'Start', part: 'Begin', about: 'Two servers, one install, and a machine that is larger than either.' },
  { slug: 'fits', name: 'What it is for', part: 'Begin', about: 'What gains, what loses, and what is simpler another way.' },
  { slug: 'limits', name: 'Its limits', part: 'Begin', about: 'What gains nothing, what a machine needs, and what was not tried.' },
  { slug: 'commands', name: 'Commands', part: 'Use it', about: 'Every command that is new, and what it answers.' },
  { slug: 'keep', name: 'When its home dies', part: 'Use it', about: 'Keep a machine by its points, with its connections open.' },
  { slug: 'agents', name: 'Ask an agent', part: 'Use it', about: 'Five tools that see what a death would cost, and lend.' },
  { slug: 'idea', name: 'The idea', part: 'How it works', about: 'A live move that stops halfway, and may stay there.' },
  { slug: 'memory', name: 'Memory', part: 'How it works', about: 'Who has a page, and what is done with page tables.' },
  { slug: 'lots', name: 'Lots and losses', part: 'How it works', about: 'Why a server can be lost with nothing.' },
  { slug: 'processors', name: 'Processors and interrupts', part: 'How it works', about: 'Stand-ins, and how a processor leaves alone.' },
  { slug: 'time', name: 'Time', part: 'How it works', about: 'Clocks, ticks and timers of a processor that is away.' },
  { slug: 'disks', name: 'Disks and network', part: 'How it works', about: 'Devices stay at home, and are written once.' },
  { slug: 'threads', name: 'Placing threads', part: 'How it works', about: 'Which threads go away, and which are had home.' },
  { slug: 'tables', name: 'Two top tables', part: 'How it works', about: 'What a kernel that guards itself against Meltdown changes.' },
  { slug: 'jail', name: 'The jail of a vmm', part: 'How it works', about: 'What somebody who breaks out of a machine finds.' },
  { slug: 'game', name: 'The game', part: 'Proof', about: 'What the first page shows, and how it was recorded.' },
  { slug: 'measures', name: 'Measures', part: 'Proof', about: 'What was measured, and how to do it again.' },
  { slug: 'faults', name: 'Faults we met', part: 'Proof', about: 'What went wrong, why, and what was changed.' },
  { slug: 'raw', name: 'Raw results', part: 'Proof', about: 'Where every number is from, and how to read a file.' },
];
