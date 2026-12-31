import type { Machine, NodeName, Point } from "virtax";

/** What the loss of one server would cost a machine, as far as the cluster knows it. */
export type Loss = "the machine" | "nothing" | "no part of it";

/** The servers that have a part of a machine: its home first, then those that lend. */
export function serversOf(machine: Machine): NodeName[] {
  return [machine.on, ...machine.lent.map((one) => one.by)];
}

/**
 * - Its home: the machine and every program in it. It starts again from its disks.
 * - A server that lends processors: nothing. What ran there goes on at home.
 * - Unless a part of the machine's memory has its place at a server that lends, as home has no room for all of it:
 *   then each of them is needed.
 *
 * This is what the design says of such a machine. What its vmm says at this moment is `halves look`, on its home.
 */
export function lossOf(machine: Machine, server: NodeName): Loss {
  if (!serversOf(machine).includes(server)) return "no part of it";
  if (server === machine.on) return "the machine";
  return machine.lent.some((one) => one.memory > 0) ? "the machine" : "nothing";
}

export function runsOn(machine: Machine) {
  const lent = machine.lent.reduce((all, one) => all + one.cpus, 0);
  return {
    machine: machine.name ?? machine.id,
    id: machine.id,
    phase: machine.phase,
    processors: machine.cpus,
    // One that is stopped is on no server.
    home: machine.on ? { server: machine.on, processors: machine.cpus - lent, if_it_dies: lossOf(machine, machine.on) } : null,
    lent_by: machine.lent.map((one) => ({ server: one.by, processors: one.cpus, if_it_dies: lossOf(machine, one.by) })),
    ...(machine.lacks ? { lacks: "it is lent fewer processors than it was to be; others are looked for" } : {}),
  };
}

/** `vx machine keep` labels each point it takes (cli/src/keep.rs), and takes one every 15 seconds unless told otherwise. */
const MARK = "kept-point";
/** Older than this, and nobody has taken one for a while: whoever kept it has ended. */
const OLD_S = 180;

/** From which point a machine would go on if its home died now. */
export function keptBy(machine: Machine, points: readonly Point[], now: Date) {
  const ages = points.filter((one) => one.labels && MARK in one.labels && one.ready && one.made).map((one) => (now.getTime() - one.made!.getTime()) / 1000);
  const age = ages.length ? Math.max(0, Math.round(Math.min(...ages))) : undefined;
  const kept = age !== undefined && age <= OLD_S;
  return {
    machine: machine.name ?? machine.id,
    id: machine.id,
    home: machine.on,
    kept,
    ...(age === undefined ? {} : { newest_point_s_ago: age }),
    ...(kept ? {} : { to_keep_it: `vx machine keep ${machine.id}`, where: "on any computer that reaches the API, but not on its home" }),
  };
}

/** What becomes of each machine that has a part on a server when that server is emptied. */
export function movesFrom(server: NodeName, machines: readonly Machine[]) {
  const phase = (one: Machine) => ({ machine: one.name ?? one.id, id: one.id, phase: one.phase });
  return {
    server,
    // Their home is there: each needs another server with room for what it has at home.
    move_to_another_home: machines.filter((one) => one.on === server).map(phase),
    // They stay where they are, and others lend in the place of this one.
    lose_this_lender: machines.filter((one) => one.on !== server && one.lent.some((lent) => lent.by === server)).map(phase),
  };
}
