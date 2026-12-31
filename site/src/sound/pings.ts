// Between the page and its sound, which is loaded only when somebody turns it on: until then these do nothing.
export type Scene = { /** On which server each of the eight processors runs, or null. */ runs: (number | null)[]; /** Whether the world is answered. */ world: boolean };
export type Sound = { ping(note: number, soft?: number): void; click(down: boolean): void; scene(of: Scene): void; stop(): void };

let sound: Sound | null = null;
let last: Scene | null = null;
export const plays = (now: Sound | null) => {
  sound = now;
  if (sound && last) sound.scene(last);
};
export const ping = (note: number, soft = 1) => sound?.ping(note, soft);
export const click = (down: boolean) => sound?.click(down);
export const scene = (of: Scene) => {
  last = of;
  sound?.scene(of);
};
