import { McpServer } from "@modelcontextprotocol/sdk/server/mcp.js";
import { type Client, type Machine, type MachineId, VirtaxError } from "virtax";
import { z } from "zod";

import { keptBy, movesFrom, runsOn } from "./loss.ts";

type Said = { content: { type: "text"; text: string }[]; isError?: boolean };

const says = (what: unknown): Said => ({ content: [{ type: "text", text: JSON.stringify(what, null, 2) }] });

/** The API knows machines by their ids. A name may be that of several. */
async function named(client: Client, machine: string): Promise<Machine> {
  if (/^mch_[0-9a-z]+$/.test(machine)) return client.machine.get(machine as MachineId);
  const found = (await client.machine.list()).filter((one) => one.name === machine);
  if (found.length === 1) return found[0]!;
  throw new Unclear(found.length ? `${found.length} machines are named ${machine}: ${found.map((one) => one.id).join(", ")}` : `no machine is named ${machine}`);
}

class Unclear extends Error {}

/** What the cluster refuses is an answer: whoever asked can do something about it. */
async function told(what: () => Promise<unknown>): Promise<Said> {
  try {
    return says(await what());
  } catch (error) {
    if (error instanceof Unclear) return { ...says({ refused: error.message }), isError: true };
    if (!(error instanceof VirtaxError)) throw error;
    return { ...says({ refused: error.message, failure: error.failure }), isError: true };
  }
}

/** Every call is one to the cluster's API, with the rights of the key that this program was given. */
export function server(client: Client): McpServer {
  const mcp = new McpServer({ name: "virtax", version: "0.1.0" });
  const machine = z.string().describe("the machine's name or id");
  const node = z.string().describe("the server's name, as `vx node list` has it");

  mcp.registerTool(
    "where_it_runs",
    {
      description: "On which servers a machine runs, or each machine if none is named: its home, who lends it processors, and what the loss of each of these servers would cost. Changes nothing.",
      inputSchema: { machine: machine.optional() },
      annotations: { readOnlyHint: true, openWorldHint: false },
    },
    ({ machine }) => told(async () => (machine ? runsOn(await named(client, machine)) : (await client.machine.list()).map(runsOn))),
  );

  mcp.registerTool(
    "lend",
    {
      description:
        "Has other servers run so many of a running machine's processors, beside its home; 0 has all at home again that the home has processors for. It pays for programs that compute on memory of their own for more than some seconds. It gains nothing for threads that write the same memory, for builds of many short processes, or for a program that waits for the network. Answers what the cluster agreed; `where_it_runs` says when they are there.",
      inputSchema: { machine, processors: z.number().int().min(0), from: z.array(node).optional().describe("the servers that are to lend, in this order; without it the cluster chooses") },
      annotations: { readOnlyHint: false, destructiveHint: false, idempotentHint: true, openWorldHint: false },
    },
    ({ machine, processors, from }) => told(async () => runsOn(await client.machine.lend(await named(client, machine), processors, from ? { from } : {}))),
  );

  mcp.registerTool(
    "is_it_kept",
    {
      description:
        "Whether `vx machine keep` looks after a machine, so that it goes on by itself on another server if its home dies: from how old a point it would, and what to run if nobody keeps it. What the machine did since that point is done again, and its connections end. Changes nothing.",
      inputSchema: { machine },
      annotations: { readOnlyHint: true, openWorldHint: false },
    },
    ({ machine }) =>
      told(async () => {
        const one = await named(client, machine);
        return keptBy(one, await client.point.list({ of: one }), new Date());
      }),
  );

  mcp.registerTool(
    "what_a_drain_moves",
    {
      description: "Which machines a server's drain would move to another home, and which would only be lent processors by another; and, once it drains, whether it may be turned off: ask again until may_be_turned_off is true. Changes nothing.",
      inputSchema: { server: node },
      annotations: { readOnlyHint: true, openWorldHint: false },
    },
    ({ server }) =>
      told(async () => {
        const membership = membershipOf(await client.node.get(server));
        return { ...movesFrom(server, await client.machine.list()), membership, may_be_turned_off: membership === "drained" };
      }),
  );

  mcp.registerTool(
    "drain",
    {
      description:
        "Empties a server while its machines run, or has it take machines again (back). It returns at once: the server may be turned off only when `what_a_drain_moves` says so. Before it is emptied, show the person what `what_a_drain_moves` says. If this session itself runs in a machine there, by `vx machine exec`, it ends as that machine moves.",
      inputSchema: { server: node, back: z.boolean().default(false).describe("have the server take machines again") },
      annotations: { readOnlyHint: false, destructiveHint: true, idempotentHint: true, openWorldHint: false },
      // Claude Code asks the person at each call, whatever else it was allowed, and that reaches a phone through
      // Remote Control. Another client sees no more than the hints above.
      _meta: { "anthropic/requiresUserInteraction": true },
    },
    ({ server, back }) =>
      told(async () => {
        if (back) return { server, membership: membershipOf(await client.node.undrain(server)) };
        const before = movesFrom(server, await client.machine.list());
        return { ...before, membership: membershipOf(await client.node.drain(server, { wait: false })) };
      }),
  );
  return mcp;
}

const membershipOf = (node: object): string => ("membership" in node ? String(node.membership) : "not a member that can be drained");
