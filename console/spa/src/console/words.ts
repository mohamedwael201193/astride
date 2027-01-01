import type { Placed } from "@/api/types/cluster";
import type { Pinned } from "@/api/types/model";

export type Described = { name?: string; labels?: Record<string, string>; tags?: string[] };

export function shortened(id: string): string {
  return id.length > 14 ? `${id.slice(0, 8)}…${id.slice(-4)}` : id;
}

export function called(thing: Described, id: string): string {
  return thing.name ? thing.name : shortened(id);
}

type Seen = { labels: Record<string, string[]>; tags: string[] };

const seenOf = new WeakMap<readonly Described[], Seen>();

export function seen(things: Described[]): Seen {
  const known = seenOf.get(things);
  if (known !== undefined) return known;
  const found = seenIn(things);
  seenOf.set(things, found);
  return found;
}

function seenIn(things: Described[]): Seen {
  const labels: Record<string, Set<string>> = {};
  const tags = new Set<string>();
  for (const thing of things) {
    for (const [key, value] of Object.entries(thing.labels ?? {})) (labels[key] ??= new Set()).add(value);
    for (const tag of thing.tags ?? []) tags.add(tag);
  }
  return {
    labels: Object.fromEntries(Object.keys(labels).sort().map((key) => [key, [...labels[key]].sort()])),
    tags: [...tags].sort(),
  };
}

export function counted(count: number, one: string, many: string): string {
  return `${count} ${count === 1 ? one : many}`;
}

export function pinnedOn(pinned: Pinned | undefined): string {
  if (!pinned) return "No";
  if (pinned.workers === 0) return "No worker of its architecture yet";
  const where = pinned.on.length === pinned.workers && !pinned.to ? "On every worker" : `On ${pinned.on.length} of ${pinned.workers} workers`;
  return pinned.waiting ? `${where}: ${pinned.waiting}` : where;
}

type Lent = Pick<Placed, "id" | "lent"> & Described;

/** Who runs processors of this machine beside its own worker. */
export function lentTo(machine: Lent): string {
  return (machine.lent ?? []).map((one) => `${counted(one.cpus, "processor", "processors")} on ${one.by}`).join(", ");
}

/** What this worker runs of machines that are at home elsewhere, a line for each. */
export function lentBy(worker: string, machines: readonly Lent[]): string[] {
  return machines.flatMap((machine) =>
    (machine.lent ?? []).filter((one) => one.by === worker && one.cpus > 0).map((one) => `${counted(one.cpus, "processor", "processors")} to ${called(machine, machine.id)}`),
  );
}
