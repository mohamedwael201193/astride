import { describe, expect, test } from "bun:test";
import { lentBy, lentTo } from "../src/console/words";

const wide = { id: "mch_1", name: "wide", lent: [{ by: "worker-1", cpus: 2 }, { by: "worker-2", cpus: 1 }] };

describe("processors that other workers lend", () => {
  test("a machine says who lends to it, and how many", () => {
    expect(lentTo(wide)).toBe("2 processors on worker-1, 1 processor on worker-2");
    expect(lentTo({ id: "mch_2" })).toBe("");
  });
  test("a worker says to whom it lends", () => {
    expect(lentBy("worker-1", [wide, { id: "mch_2" }])).toEqual(["2 processors to wide"]);
    expect(lentBy("worker-0", [wide])).toEqual([]);
  });
});
