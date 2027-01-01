/** After how long what did not load is asked for again, in milliseconds. */
export const WAITS = [300, 1000, 2500, 5000, 10000];

/** What is loaded late is loaded again if it did not come: a phone goes through a tunnel, a server starts anew. `missed` is told each time. */
export async function late<T>(load: () => Promise<T>, missed: () => void = () => {}, waits = WAITS, rests = (ms: number) => new Promise<void>((on) => setTimeout(on, ms))): Promise<T> {
  for (const wait of waits) {
    try {
      return await load();
    } catch {
      missed();
      await rests(wait);
    }
  }
  return load();
}
