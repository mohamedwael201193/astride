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
    "Machine.Lend": ({ request }) => (request["cpus"] ? { ...machine, lent: { by: request["from"] ?? "worker-3", cpus: request["cpus"], asked: true } } : machine),
  });
  open.push(server);
  const client = await connect({ endpoint: "api.virtax.example", apiKey: "key-1" });
  clients.push(client);
  server.calls.splice(0);
  expect((await client.machine.lend("mch_m1", 2, { from: "worker-2" })).lent).toEqual({ by: "worker-2", cpus: 2, asked: true });
  expect((await client.machine.lend("mch_m1", 3)).lent?.by).toBe("worker-3");
  expect((await client.machine.lend("mch_m1", 0)).lent).toBeUndefined();
  expect(server.calls.map((call) => [call.method, call.request])).toEqual([
    ["Machine.Lend", expect.objectContaining({ machine: "mch_m1", cpus: 2, from: "worker-2" })],
    ["Machine.Lend", expect.objectContaining({ machine: "mch_m1", cpus: 3 })],
    ["Machine.Lend", expect.objectContaining({ machine: "mch_m1" })],
  ]);
});
