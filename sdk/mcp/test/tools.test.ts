import { Client as Asks } from "@modelcontextprotocol/sdk/client/index.js";
import { InMemoryTransport } from "@modelcontextprotocol/sdk/inMemory.js";
import { afterEach, beforeEach, expect, test } from "bun:test";
import { type Client, connect, type Machine } from "virtax";
import { type Control, control } from "virtax/testing";

import { keptBy, lossOf, movesFrom } from "../src/loss.ts";
import { server } from "../src/tools.ts";

let cluster: Control;
let client: Client;
let agent: Asks;

beforeEach(async () => {
  cluster = await control();
  client = await connect({ endpoint: "api.virtax.example", apiKey: "key-1" });
  agent = new Asks({ name: "an agent", version: "0" });
  const [here, there] = InMemoryTransport.createLinkedPair();
  await Promise.all([server(client).connect(there), agent.connect(here)]);
});

afterEach(async () => {
  await agent.close();
  await client.close();
  await cluster.close();
});

async function calls(name: string, words: Record<string, unknown> = {}) {
  const answer = (await agent.callTool({ name, arguments: words })) as { content: { text: string }[]; isError?: boolean };
  return { failed: answer.isError ?? false, said: JSON.parse(answer.content[0]!.text) };
}

async function web(cpus = 4): Promise<Machine> {
  const image = await client.image.oci("docker.io/library/nginx:1.29");
  const machine = await client.machine.create({ name: "web", from: image, cpus });
  await client.machine.until(machine, "running");
  return client.machine.get(machine);
}

test("a machine is lent processors, and it is said what each server's loss would cost", async () => {
  const { on } = await web();
  const lender = on === "worker-1" ? "worker-2" : "worker-1";
  const { failed, said } = await calls("lend", { machine: "web", processors: 2, from: [lender] });
  expect(failed).toBe(false);
  expect(said.home).toEqual({ server: on, processors: 2, if_it_dies: "the machine" });
  expect(said.lent_by).toEqual([{ server: lender, processors: 2, if_it_dies: "nothing" }]);
  expect((await calls("where_it_runs")).said).toEqual([said]);
  expect((await calls("where_it_runs", { machine: "web" })).said).toEqual(said);
});

test("whether a machine is kept is said by the points that were taken for it", async () => {
  const machine = await web();
  const none = (await calls("is_it_kept", { machine: "web" })).said;
  expect(none).toMatchObject({ kept: false, home: machine.on, to_keep_it: `vx machine keep ${machine.id}` });
  // One that somebody took for something else is no point to go on from.
  await client.machine.capture(machine, { name: "kept" }, { wait: true });
  expect((await calls("is_it_kept", { machine: "web" })).said.kept).toBe(false);
  await client.machine.capture(machine, { name: "kept", labels: { "kept-point": "yes" } }, { wait: true });
  const said = (await calls("is_it_kept", { machine: "web" })).said;
  expect(said.kept).toBe(true);
  expect(said.newest_point_s_ago).toBeLessThan(60);
  expect(said.to_keep_it).toBeUndefined();
  // Its points stay when whoever kept it has ended.
  const later = new Date(Date.now() + 3_600_000);
  expect(keptBy(machine, await client.point.list({ of: machine }), later)).toMatchObject({ kept: false, to_keep_it: `vx machine keep ${machine.id}` });
});

test("a drain says what moves, and one asks before what it would", async () => {
  const { on, id } = await web();
  const lender = on === "worker-1" ? "worker-2" : "worker-1";
  await client.machine.lend(id, 1, { from: lender });
  const moves = (await calls("what_a_drain_moves", { server: on })).said;
  expect(moves.move_to_another_home).toEqual([{ machine: "web", id, phase: "running" }]);
  expect(moves.lose_this_lender).toEqual([]);
  expect(moves).toMatchObject({ membership: "serving", may_be_turned_off: false });
  expect((await calls("what_a_drain_moves", { server: lender })).said.lose_this_lender).toHaveLength(1);
  expect(cluster.server.calls.some((call) => call.method === "Cluster.Drain")).toBe(false);
  const { said } = await calls("drain", { server: lender });
  expect(["draining", "drained"]).toContain(said.membership);
  // It says itself when that server may be turned off, and not before.
  const until = Date.now() + 5_000;
  let now = (await calls("what_a_drain_moves", { server: lender })).said;
  while (now.membership !== "drained" && Date.now() < until) now = (await calls("what_a_drain_moves", { server: lender })).said;
  expect(now).toMatchObject({ membership: "drained", may_be_turned_off: true });
  expect((await calls("drain", { server: lender, back: true })).said.membership).toBe("serving");
});

test("only what empties a server waits for the person, at each call", async () => {
  const { tools } = await agent.listTools();
  const asks = tools.filter((tool) => tool._meta?.["anthropic/requiresUserInteraction"] === true).map((tool) => tool.name);
  expect(asks).toEqual(["drain"]);
  expect(tools.filter((tool) => tool.annotations?.readOnlyHint).map((tool) => tool.name)).toEqual(["where_it_runs", "is_it_kept", "what_a_drain_moves"]);
});

test("what the cluster refuses is said, and changes nothing", async () => {
  await web();
  const { failed, said } = await calls("lend", { machine: "web", processors: 4 });
  expect(failed).toBe(true);
  expect(said.refused).toContain("keeps one of its processors at home");
  expect((await calls("what_a_drain_moves", { server: "no-such-server" })).failed).toBe(true);
  expect((await calls("lend", { machine: "wbe", processors: 1 })).said).toEqual({ refused: "no machine is named wbe" });
  await web();
  expect((await calls("where_it_runs", { machine: "web" })).said.refused).toStartWith("2 machines are named web: mch_");
});

test("where a part of the memory has its place with those that lend, each of them is needed", () => {
  const machine = (memory: number) => ({ on: "a", lent: [{ by: "b", cpus: 2, asked: false, memory, room: 0 }] }) as unknown as Machine;
  expect(["a", "b", "c"].map((one) => lossOf(machine(0), one))).toEqual(["the machine", "nothing", "no part of it"]);
  expect(["a", "b", "c"].map((one) => lossOf(machine(1 << 30), one))).toEqual(["the machine", "the machine", "no part of it"]);
  expect(movesFrom("b", [machine(0)])).toMatchObject({ move_to_another_home: [], lose_this_lender: [{}] });
});
