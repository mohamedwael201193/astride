// How a lot goes home, as a few steps on the vmm's own compiled rules: each is done to a page of memory and told in a
// sentence. Nothing in it is drawn that the rules did not say.
import { World, WRITE } from '../rules/world';

const FAR = 2;
export const STEPS: { does: (world: World) => void; says: string | ((world: World) => string) }[] = [
  { does: () => {}, says: 'One page of the machine’s memory. Home has it, and nobody has written it yet.' },
  { does: (w) => w.program(FAR, WRITE), says: 'A program on worker-2 wants to write it. worker-2 asks home.' },
  { does: (w) => w.through(FAR, 'from'), says: 'Home lets go of it, and sends it over.' },
  { does: (w) => w.through(FAR, 'to'), says: 'worker-2 has it alone, and writes 1.' },
  { does: (w) => w.prints(FAR), says: 'Now worker-2 has something to show the world. So a lot goes home: what is shown, and all that home needs without worker-2.' },
  { does: (w) => w.through(FAR, 'from'), says: 'Home has all of the lot. Now, and not before, the world sees writing 1.' },
  { does: (w) => w.program(FAR, WRITE), says: 'worker-2 goes on, and writes 2. Nobody has seen that.' },
  { does: (w) => w.loses(FAR), says: (w) => w.loss ?? '' },
];
/** The world after so many of them, from the beginning: the rules keep one world at a time. */
export function after(world: World, steps: number) {
  world.begin('none');
  for (const { does } of STEPS.slice(0, steps + 1)) does(world);
  const { says } = STEPS[steps]!;
  return typeof says === 'string' ? says : says(world);
}
