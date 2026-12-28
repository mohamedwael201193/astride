#!/usr/bin/env python3
"""The page's data, from what was printed and recorded on the two servers
(worker/try/halves/results): python3 site/data.py. Nothing is written by hand."""

import json
import re
import statistics
from pathlib import Path

HERE = Path(__file__).resolve().parent
RESULTS = HERE.parent / "worker/try/halves/results"
WHAT = {
    "openssl": "sha256, 8 processes", "primesieve": "primes, 8 threads", "john": "bcrypt, OpenMP", "povray": "a picture, 8 threads", "x265": "video, 8 threads",
    "7zip": "8 threads", "xz": "8 threads", "zstd": "8 threads", "openblas": "matrices, 8 threads", "stockfish": "chess, one shared table", "gcc": "make -j",
    "sysbench-threads": "threads that take turns", "redis": "a server and its clients", "python": "",
}


def passes(text):
    """The middle of what one server did in 20 s, in thousand passes a second."""
    return statistics.median(float(found) for found in re.findall(r", home, .*?([\d.]+) thousand passes a second for 20\.0 s", text))


def flight(name, alone):
    was = json.loads((RESULTS / f"{name}.json").read_text())
    began, looks = was["work"]["began"], was["looks"]
    keep = [look for look in looks if look["at"] >= began - 0.2 and "asked" in look]
    record = {
        "processors": was["processors"], "each": was["on_each_server"], "alone": round(alone, 1), "tenths": was["work"]["each_tenth"],
        "events": [{"at": round(one["at"] - began, 2), "took": round(one["done"] - one["at"], 3), "what": one["what"]} for one in was["events"]],
        "looks": [[round(look["at"] - began, 2), sum(1 << cpu for cpu in look["away"]), look["asked"], look["lent"], look["interrupts"]] for look in keep],
    }
    ended = next((one for one in was["phases"] if one["phase"] != "running"), None)
    if ended:
        at = round(ended["at"] - began, 1)
        record["after"] = {"phase": ended["phase"], "at": at, "why": ended["why"]}
        record["tenths"] += [0] * (round(at * 10) + 40 - len(record["tenths"]))
    record["seconds"] = len(record["tenths"]) / 10
    return record


def programs(text):
    rows = []
    for name, home, other, both, expected in re.findall(r"^(\S+)\s+([\d.]+) s at home,\s+([\d.]+) s on the other server,\s+([\d.]+) s on both: .*expected: (\w+)", text, re.M):
        base = name.removesuffix("-jobs")
        rows.append({"name": base, "what": "a queue of jobs, one thread each" if name != base else WHAT[base], "queue": name != base, "home": float(home), "other": float(other), "both": float(both), "expected": expected})
    return {"rounds": max(map(int, re.findall(r"^round (\d+)", text, re.M))), "rows": rows}


def main():
    out = HERE / "src/data"
    write = lambda name, what: (out / name).write_text(json.dumps(what, separators=(",", ":")) + "\n")
    alone = passes((RESULTS / "speed.txt").read_text())
    write("run-moves.json", flight("flight-moves", alone))
    write("run-dies.json", flight("flight-death", alone))
    write("programs.json", programs((RESULTS / "programs.txt").read_text()))


if __name__ == "__main__":
    main()
