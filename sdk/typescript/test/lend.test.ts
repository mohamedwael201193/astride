import { afterEach, expect, test } from "bun:test";
import { connect, type Client } from "virtax";
import { fake, type Fake } from "../src/testing/fake.js";

const open: Fake[] = [];
const clients: Client[] = [];

afterEach(async () => {
  for (const client of clients.splice(0)) await client.close();
  for (const server of open.splice(0)) await server.close();
});

const machine = {
  id: "mch_m1",
  name: "m",
  shape: { cpus: 4, memory: 8 * 2 ** 30, kind: "KIND_OCI", devices: [{ block: { name: "boot", disk: "dsk_b" } }] },
  phase: "PHASE_RUNNING",
  wanted: "PHASE_RUNNING",
  on: "worker-1",
};

test("lend asks for the processors with the one call Machine.Lend, and the machine says who runs them", async () => {
  const server = await fake({
    "Machine.Lend": ({ request }) => {
      const from: string[] = request["from"]?.length ? request["from"] : ["worker-3"];
      const lent = from.map((by) => ({ by, cpus: request["cpus"] / from.length, asked: true, memory: from.length > 1 ? 2 ** 30 : 0, room: 2 ** 31 }));
      return request["cpus"] ? { ...machine, lent, ...(from.length > 1 ? { kept: 6 * 2 ** 30 } : {}) } : machine;
    },
  });
  open.push(server);
  const client = await connect({ endpoint: "api.virtax.example", apiKey: "key-1" });
  clients.push(client);
  server.calls.splice(0);
  const by = (worker: string, cpus: number, memory = 0) => ({ by: worker, cpus, asked: true, memory, room: 2 ** 31 });
  const one = await client.machine.lend("mch_m1", 2, { from: "worker-2" });
  expect([one.lent, one.kept]).toEqual([[by("worker-2", 2)], undefined]);
  const two = await client.machine.lend("mch_m1", 2, { from: ["worker-2", "worker-4"] });
  expect([two.lent, two.kept]).toEqual([[by("worker-2", 1, 2 ** 30), by("worker-4", 1, 2 ** 30)], 6 * 2 ** 30]);
  expect((await client.machine.lend("mch_m1", 3)).lent.map((lent) => lent.by)).toEqual(["worker-3"]);
  expect((await client.machine.lend("mch_m1", 0)).lent).toEqual([]);
  expect(server.calls.map((call) => [call.method, call.request])).toEqual([
    ["Machine.Lend", expect.objectContaining({ machine: "mch_m1", cpus: 2, from: ["worker-2"] })],
    ["Machine.Lend", expect.objectContaining({ machine: "mch_m1", cpus: 2, from: ["worker-2", "worker-4"] })],
    ["Machine.Lend", expect.objectContaining({ machine: "mch_m1", cpus: 3 })],
    ["Machine.Lend", expect.objectContaining({ machine: "mch_m1" })],
  ]);
});
