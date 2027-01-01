#!/usr/bin/env python3
"""The page's data, from what was printed and recorded on the servers
(worker/try/halves/results). No number on the page is written by hand:

    python3 site/data.py            writes src/data
    python3 site/data.py --check    says whether src/data is what the results say

Results of two kinds are read: those of `measure` as it is, whose first lines
say on which servers and with which build and whose last line says all in
numbers, and the older ones of a machine on two servers. What has no result is
null here, and the page says nothing of it. What physical servers did is read from
results/metal, by the same names, and stands beside the rest, never in its sums."""

import bisect
import gzip
import json
import re
import statistics
import sys
import time
from importlib.machinery import SourceFileLoader
from pathlib import Path

HERE = Path(__file__).resolve().parent
RESULTS = Path(sys.argv[sys.argv.index("--results") + 1]) if "--results" in sys.argv else HERE.parent / "worker/try/halves/results"
OUT = Path(sys.argv[sys.argv.index("--out") + 1]) if "--out" in sys.argv else HERE / "src/data"
WHAT = {
    "openssl": "sha256, a process on each processor", "primesieve": "primes, a thread on each", "john": "bcrypt, OpenMP", "povray": "a picture, a thread on each",
    "x265": "a video, a thread on each", "7zip": "packing, a thread on each", "xz": "packing, a thread on each", "zstd": "packing, a thread on each",
    "openblas": "matrices, a thread on each", "stockfish": "chess, one shared table", "gcc": "make -j", "sysbench-threads": "threads that take turns",
    "redis": "a server and its clients", "smallpt": "a picture, by light followed back", "npb-ep": "random numbers, NASA’s", "rsbench": "cross sections, worked out",
    "xsbench": "cross sections, looked up in a table",
}
sys.dont_write_bytecode = True
# It reads the lines of programs for the README, and the page has the same rows.
told = SourceFileLoader("told", str(HERE.parent / "worker/try/halves/told")).load_module()
# Beside this, "metal/" while the results of physical servers are read.
under = ""


def text(name):
    path = RESULTS / f"{under}{name}.txt"
    return path.read_text(encoding="utf-8") if path.exists() else None


def head(said):
    """When, on how many servers, with how many processors each, and which build."""
    day = re.search(r"^# (\d{4}-\d\d-\d\d) [\d:]+ UTC", said, re.M)
    servers = re.search(r"^# .* UTC, on (\d+) servers", said)
    if servers:
        each = [int(one) for one in re.findall(r"^# \S+?(?:, the home)?: (\d+) processors of an", said, re.M)]
        tree = re.search(r"worker/vmm is the git tree (\w+)", said)
        return {"day": day[1], "servers": int(servers[1]), "each": max(each, default=None), "tree": tree and tree[1][:12], "earlier": False, **({"physical": True} if under else {})}
    if not day:
        return None
    if re.search(r"^# .* UTC, on one ", said):
        tree = re.search(r"worker/vmm is the git tree (\w+)", said)
        return {"day": day[1], "servers": 1, "each": None, "tree": tree and tree[1][:12], "earlier": False}
    each, tree = re.search(r"two servers, each (\d+) processors", said), re.search(r"worker/vmm is the tree (\w{8,})", said)
    return {"day": day[1], "servers": 2, "each": each and int(each[1]), "tree": tree and tree[1], "earlier": True}


def numbers(name):
    """The last line of a result, if it has one."""
    said = text(name)
    last = said.strip().splitlines()[-1] if said else ""
    if not last.startswith("In numbers: "):
        return None
    number = lambda one: float(one) if "." in one else int(one)
    every = dict(one.split(": ", 1) for one in last.removeprefix("In numbers: ").split("; "))
    if every.get("control") in ("NOT FOUND", "REFUSED") or every.get("controls found") == "NOT ALL":
        print(f"data.py: {under}{name}.txt is left out: its control was not found, so it proves nothing", file=sys.stderr)
        return None
    return {"build": head(said), **{key: number(one) if re.fullmatch(r"-?\d+(\.\d+)?", one) else one for key, one in every.items()}}


def alone(servers, each):
    """The best that one server of this size did, in thousand passes a second:
    the middle of the rounds, once it was at full speed."""
    for path in sorted(RESULTS.glob("speed*.txt")):
        said = path.read_text(encoding="utf-8")
        build = head(said)
        if not build or (build["servers"], build["each"]) != (servers, each):
            continue
        if build["earlier"]:
            return statistics.median(float(one) for one in re.findall(r", home, .*?([\d.]+) thousand passes a second for 20\.0 s", said))
        middles = re.findall(r"^  \S+ +whole run +[\d.]+ \([^)]*\), after the ramp +([\d.]+) \([^)]*\)$", said, re.M)
        return max(map(float, middles), default=None)
    return None


def speed():
    """How much more several servers get done than the best one alone: over the
    whole run and once the programs are spread, second by second, and with more
    and fewer programs than the machine has processors."""
    # On more servers than the rest, where that was measured.
    name = "curve" if numbers("curve") else "speed"
    said = text(name)
    if not said:
        return None
    build = head(said)
    if build["earlier"]:
        rows = [{"seconds": int(seconds), "times": float(times), "share": int(share)}
                for seconds, times, share in re.findall(r"^(\d+) s, thousand .*?: ([\d.]+) times home alone, (\d+)%", said, re.M)]
        return {"build": build, "earlier": rows}
    every = numbers(name)
    if not every:
        return None
    of = lambda key: {"times": every[f"{key} times"], "after": every[f"{key} times after the ramp"], "ramp": every.get(f"{key} ramp s"), "share": every.get(f"{key} percent")}
    on = [{"servers": many, **of(f"on {many}")} for many in range(2, every["servers"] + 1)]
    some = sorted(int(found[1]) for found in (re.fullmatch(r"(\d+) programs times", name) for name in every) if found)
    # The middle of the rounds in each second, against the best server alone.
    lines = {}
    for place, seconds in re.findall(r"^round \d+, (.+?), \d+ processors, \d+ programs: .*second by second: ([\d. ]+)$", said, re.M):
        lines.setdefault(place, []).append(list(map(float, seconds.split())))
    middle = {place: [statistics.median(at) for at in zip(*rounds)] for place, rounds in lines.items()}
    best = max((middle[place] for place in middle if re.fullmatch(r"\S+", place)), key=statistics.median)
    one = statistics.median(best)
    curves = [{"servers": many, "times": [round(at / one, 2) for at in line]} for many, line in [(1, best), *((row["servers"], middle[f"{row['servers']} servers"]) for row in on)]]
    return {"build": build, "rounds": every["rounds"], "seconds": every["seconds"], "on": on, "programs": [{"programs": some_, **of(f"{some_} programs")} for some_ in some], "curves": curves}


DAILY = {"exec": "Running `true` in it, from vx to its end", "processes": "200 processes, one after another", "file": "64 MiB written to a file, read and summed", "lines": "400 lines of output"}


def daily():
    every = numbers("daily")
    if not every:
        return None
    rows = [{"what": DAILY[found[1]], "beside": int(found[2]), "one": every[name], "all": every[f"{found[1]} {found[2]} on all ms"]}
            for name, found in ((name, re.fullmatch(r"(\w+) (\d+) on one ms", name)) for name in every) if found]
    return {"build": every["build"], "rounds": every["rounds"], "rows": rows}


def losses():
    """Every result in which servers were lost on purpose, by the kind of
    programs that ran."""
    rows = []
    for name in ("lost", "lost-kernel", "lost-two", "lost-flood", "reset"):
        every = numbers(name)
        for kind in [one.removesuffix(" losses") for one in every or {} if one.endswith(" losses")]:
            what = lambda which: every[f"{kind} {which}"]
            rows.append({"build": every["build"], "result": name, "kind": kind, "reset": name == "reset", "at_once": every["servers at once"], "losses": what("losses"), "nothing": what("cost nothing"), "connections": what("cost connections"),
                         "programs": what("cost programs"), "machine": what("cost the machine"), "unknown": what("not known"), "silence": what("longest silence s"),
                         "other": every["programs that said other than without a loss"], "files": every["files confirmed"], "files_lost": every["files lost"], "bad": every["not as they should be"]})
    return rows or None


def homes():
    """What comes of a home that loses its power, and how one leaves a home before."""
    died, left = numbers("home"), numbers("replaced")
    if not died or not left:
        return None
    steps = [{"what": what, "silence": float(silence)} for what, silence in re.findall(r"^ +\d+ s  (.*): [\d.]+ s; the connection's longest silence ([\d.]+) s$", text("replaced"), re.M)]
    return {"died": died, "left": left, "steps": steps[:4]}


def goes_back():
    """A home that is gone for good, and the machine that goes on from its last point."""
    every = numbers("goes-back")
    return every and {**every, "lines": sum(map(int, re.findall(r"They came to their end by themselves: (\d+) lines", text("goes-back"))))}


def beside():
    """Two machines on the same servers."""
    every = numbers("beside")
    return every and {**every, "lines": sum(map(int, re.findall(r"and of (\d+) lines \d+ are wrong$", text("beside"), re.M)))}


def text_of(file):
    """Of a long run what was written line by line is kept packed."""
    packed = file.with_name(file.name + ".gz")
    return gzip.decompress(packed.read_bytes()).decode() if packed.exists() else file.read_text(encoding="utf-8")


def lines_of(file):
    return [json.loads(line) for line in text_of(file).splitlines()]


def marathons():
    """The hours in which servers were lost while customers placed orders, by where
    and how: the sums of all runs, counted from what was written as it happened,
    and one of them drawn: orders in each part of it, and when a server was lost."""
    kinds = {}
    for about in sorted((RESULTS / "marathon").glob("*/about.json")):
        run, said = about.parent, json.loads(about.read_text(encoding="utf-8"))
        if not (run / "end.json").exists():
            continue
        seconds = lines_of(run / "customers.jsonl")
        losses = lines_of(run / "losses.jsonl")
        lost = [one["unix"] for one in losses if "loss" in one]
        end, last = json.loads((run / "end.json").read_text(encoding="utf-8")), seconds[-1]
        journals = end.get("journals")
        whole = bool(last.get("over") and isinstance(journals, dict) and journals["numbers"] == last["heard"] and not journals["twice"] and not journals["missing"] and end["nothing_lost"])
        one = "one server" if said["where"].startswith("one server") else "physical" if "physical" in said["where"] else "Intel" if "Intel" in said["where"] else "AMD"
        all_ = kinds.setdefault((one, said["how"]), {"where": said["where"], "real": one != "one server", "how": said["how"], "day": said["began_utc"][:10], "tree": said["tree"][:12], "runs": 0, "failed": 0,
                                                     "losses": 0, "orders": 0, "connections": 0, "broken": 0, "wrong": 0, "hours": 0, "line": [], "lost_at": []})
        all_["runs"] += 1
        all_["failed"] += not whole
        all_["losses"] += len(lost)
        all_["orders"] += last["confirmed"]
        all_["connections"] += last.get("connections", last.get("open", 0) + last["broken"])
        all_["broken"] += last["broken"]
        all_["wrong"] += last["wrong"]
        all_["hours"] += last.get("seconds", last.get("s", 0)) / 3600
        # How long nobody at all was answered in the three seconds after each loss.
        said_so = [(one["unix"], one["nobody_answered_s"]) for one in seconds if "nobody_answered_s" in one]
        for at in lost:
            first = bisect.bisect_left(said_so, (at, 0))
            after = [long for unix, long in said_so[first : first + 4] if unix <= at + 3]
            all_.setdefault("waits", []).extend([max(after)] if after else [])
        each = [one for one in seconds if "in_it" in one]
        if len(each) > 60 and len(each) > all_.get("drawn", 0):
            # Five minutes from the middle, as they were: each second, and each loss.
            begin = max(0, len(each) // 2 - 150)
            some = each[begin : begin + 300]
            all_["drawn"] = len(each)
            all_["line"] = [one["in_it"] for one in some]
            all_["lost_at"] = [round(at - some[0]["unix"], 1) for at in lost if 0 <= at - some[0]["unix"] <= len(some)]
    for all_ in kinds.values():
        all_.pop("drawn", None)
        waits = sorted(all_.pop("waits", []))
        all_["waited"] = {"middle": waits[len(waits) // 2], "longest": waits[-1]} if waits else None
        all_["hours"] = round(all_["hours"], 1)
    return sorted(kinds.values(), key=lambda one: (not one["real"], RANK[one["how"]], "Intel" in one["where"])) or None


def programs():
    """The programs of both results, with how often each was run, and the ones that failed or were not reached."""
    there = [name for name in ("programs", "programs-science", "programs-long") if numbers(name)]
    # Until this build has run all that were named, the last one that did speaks, by its name: two that gain say nothing of the rest.
    before = not under and "programs" not in there
    there = [told.ALL_PROGRAMS] if before else there
    rows = told.in_order([row for name in there for row in told.rows_of(text(name))])
    if not rows:
        return None
    where = lambda place: "as one machine on all servers" if place == "all" else f"on one server with {place}" if " at once" in place else f"on {place} alone"
    return {"builds": [head(text(name)) for name in there], "of": "the best server", **({"before": there[0].split("/")[1]} if before else {}), "rows": [
        {"name": row["name"], "what": "a queue of jobs, one thread each" if row["queue"] else WHAT.get(row["name"], ""), "queue": row["queue"], "rounds": row["rounds"], "alone": row["alone"], "many": row["all"], "times": row["times"], "came": row["came"], "expected": row["expected"],
         **({"why": [{"where": where(place), "failed": of["failed"], "other": of["other"], "of": len(of["took"]) + of["failed"] + of["other"]} for place, of in row["places"].items() if of["failed"] or of["other"]]} if row["times"] is None else {})}
        for row in rows]}


HOW = {"without power": "power", "reset": "reset"}


def known():
    """The count of primes, each time that it was done: how long, whether it was right, and when a server was lost under it."""
    every = numbers("known")
    if not every:
        return None
    said = text("known")
    alone = re.search(r"^  alone: ([\d,]+): (\w+), ([\d.]+) s, .*nproc says (\d+)$", said, re.M)
    runs = []
    for number, says, seconds in re.findall(r"^  (\d+), (?:no|a) loss: (.*?), ([\d.]+) s, the same boot, nproc says \d+$", said, re.M):
        lost = re.search(r", with (\S+) (without power|reset) ([\d.]+) s after it began, on which its processors \[([\d, ]*)\] ran", says)
        runs.append({"n": int(number), "seconds": float(seconds), "right": says.endswith(": right"), **({"lost": {"server": lost[1], "how": HOW[lost[2]], "at": float(lost[3]), "ran": [int(one) for one in lost[4].split(", ") if one]}} if lost else {})})
    # What the last line sums up has to be what the lines are.
    whole = alone and len([run for run in runs if "lost" in run]) == every["servers lost"] and sum(run["right"] for run in runs if "lost" in run) == every["right after a loss"]
    if not whole:
        print(f"data.py: {under}known.txt is left out: its lines are not what its last one says", file=sys.stderr)
        return None

    def middle(which):
        """The run in the middle by its time; of two the slower, so that it is never the better one that is shown."""
        some = sorted((run for run in runs if ("lost" in run) == which), key=lambda run: run["seconds"])
        return some[len(some) // 2] if some else None

    version = re.search(r"^primesieve ([\d.]+)", said, re.M)
    return {"build": every["build"], "file": f"worker/try/halves/results/{under}known.txt", "version": version and version[1], "answer": alone[1], "alone": float(alone[3]), "each": int(alone[4]),
            "without": middle(False), "with": middle(True), "losses": every["servers lost"], "right": every["right after a loss"], "worst": every["with a loss s most"]}


def database():
    """What clients of a database saw confirmed, and what was there, after each loss."""
    every = numbers("postgres")
    if not every:
        return None
    said = text("postgres")
    rows = []
    for name, what, done, a_second, still, there, sums, broken, failed, start in re.findall(
            r"^  (\w+): (.*?): ([\d,]+) transactions confirmed, (\d+) in a second, none for (\d+) s at the longest; ([\d,]+ rows of [\d,]+)[^,]*, ([^,]+), (\d+) connections broken, (\d+) failed, (.+)$", said, re.M):
        lost = re.match(r"(\S+) (without power|reset) ([\d.]+) s after it began", what)
        rows_, of = (int(one.replace(",", "")) for one in there.split(" rows of "))
        rows.append({"name": name, "confirmed": int(done.replace(",", "")), "a_second": int(a_second), "still": int(still), "rows": rows_, "of": of,
                     "good": rows_ == of and sums == "all sums are one" and start == "the same start of the database" and broken == failed == "0", **({"lost": {"server": lost[1], "how": HOW[lost[2]], "at": float(lost[3])}} if lost else {})})
    losses = [row for row in rows if "lost" in row]
    if len(losses) != every["servers lost"] or sum(row["good"] for row in losses) != every["right after a loss"] or not losses or losses[-1]["of"] != every["confirmed transactions"]:
        print(f"data.py: {under}postgres.txt is left out: its lines are not what its last one says", file=sys.stderr)
        return None
    version, clients = re.search(r"^postgres \(PostgreSQL\) (\S+)", said, re.M), re.search(r"home: (\w+) connections", said)
    return {"build": every["build"], "file": f"worker/try/halves/results/{under}postgres.txt", "version": version and version[1], "clients": clients and clients[1], "steps": [row for row in rows if row["name"] != "alone"],
            "alone": every["alone tps"], "without": every["without a loss tps"], "with": every["with a loss tps middle"], "confirmed": every["confirmed transactions"], "losses": every["servers lost"], "right": every["right after a loss"],
            "broken": every["connections broken"], "still": every["not a transaction for s most"], "clean": every["clean"] == "yes"}


def on_both(tell):
    """What a result says of the virtual servers and of the physical ones, each if it is there."""
    global under
    virtual = tell()
    under = "metal/"
    try:
        physical = tell()
    finally:
        under = ""
    # What was done on real iron first.
    return [one for one in (physical, virtual) if one] or None


def iron():
    """What the physical servers are, in the words that each result has at its top."""
    for path in sorted((RESULTS / "metal").glob("*.txt")):
        found = re.search(r"^# \S+?(?:, the home)?: (\d+) processors of an? (.+?), [\d.]+ GiB", path.read_text(encoding="utf-8"), re.M)
        build = found and head(path.read_text(encoding="utf-8"))
        if build:
            return {"servers": build["servers"], "each": int(found[1]), "of": re.sub(r"\(R\)|\(TM\)| CPU| @.*", "", found[2])}
    return None


def metal():
    """The same from physical servers, as far as it was measured there."""
    global under
    under = "metal/"
    try:
        said = {"speed": speed(), "losses": losses(), "homes": homes(), "goes_back": goes_back(), "beside": beside(), "programs": programs(), "memory": numbers("memory")}
    finally:
        under = ""
    return said if any(said.values()) else None


def plain(words):
    """A sentence of the README without its marks."""
    return re.sub(r"\s+", " ", re.sub(r"[*`]", "", words)).strip()


def sentences():
    """The sentences that `told` puts into the README, so that the page and the README say the same. The tables are not among them."""
    every = {}
    for name, tell in told.NUMBERS.items():
        if name in ("programs", "programs-in-short", "daily", "curve", "loss"):
            continue
        try:
            every[name] = plain(str(tell()))
        except (told.Missing, KeyError, ValueError, ZeroDivisionError):
            every[name] = None
        finally:
            told.under = ""
        if every[name] is None and name in ALONE:
            # Measured on physical servers and not yet on virtual ones.
            physical = says_of(name, "metal/")
            every[name] = physical and f"on {MANY[numbers_at('metal/' + name)]} physical servers, {physical}"
    real = iron()
    every["iron"] = real and f"{MANY[real['servers']]} physical servers of {real['each']} processors each ({real['of']})"
    return every


MANY = {1: "one", 2: "two", 3: "three", 4: "four", 5: "five", 6: "six"}
# What each result says by itself, wherever it was measured.
ALONE = {"known": told.known, "postgres": told.postgres, "home": told.home, "replaced": told.replaced, "goes-back": told.goes_back, "held": told.held, "beside": told.beside, "memory": told.memory,
         **{name: (lambda name=name: told.lost(name)) for name in ("lost", "lost-kernel", "lost-two", "lost-flood", "lost-held", "lost-everywhere", "reset")}}


def numbers_at(name):
    """On how many servers a result was made."""
    return head((RESULTS / f"{name}.txt").read_text(encoding="utf-8"))["servers"]


def says_of(name, where=""):
    """The sentence of the README about one result, of the virtual servers or of the physical ones alone."""
    if name not in ALONE:
        return None
    told.under = where
    try:
        return plain(ALONE[name]())
    except (told.Missing, KeyError, ValueError, ZeroDivisionError):
        return None
    finally:
        told.under = ""


# What is nearest to a server that dies comes first.
RANK = {"power": 0, "reset": 1, "killed": 2}


def the_run():
    """The run whose losses are shown one by one: of separate servers if there is one, of servers whose power was
    taken before those that were reset, and these before vmms killed, then the one with the most losses."""
    runs = []
    for about in sorted((RESULTS / "marathon").glob("*/about.json")):
        run = about.parent
        if not (run / "end.json").exists():
            continue
        of = json.loads(about.read_text(encoding="utf-8"))
        many = sum('"loss"' in line for line in text_of(run / "losses.jsonl").splitlines())
        if many:
            runs.append(((of["where"].startswith("one server"), RANK[of["how"]], -many, run.name), run, of))
    return min(runs, key=lambda one: one[0])[1:] if runs else None


def fresh(looks):
    """An engine says what it counted in the last thought until it begins to count in this one: that is nothing yet."""
    for at in range(max((len(look["engines"]) for look in looks), default=0)):
        after = None
        for look in reversed(looks):
            one = look["engines"][at]
            if not look["thinks"] or after is None or after[0] != look["moves"]:
                after = (look["moves"], one[1]) if look["thinks"] else None
            elif one[1] > after[1]:
                one[1], one[2] = 0, None
            else:
                after = (look["moves"], one[1])


def games():
    """The games of chess that `try/plug/record` kept, a server lost in each but one, as the page plays them: five looks a second, each at the moment its answer was heard. Where an engine
    runs is the server that has its processor: who is away is asked twice a second only, and what a server without power had is at home by the first answer."""
    path = RESULTS / "games.jsonl.gz"
    if not path.exists():
        return None
    head, *runs = [json.loads(line) for line in gzip.open(path, "rt", encoding="utf-8")]
    names, each = head["names"], head["each"]
    said, kept = {"home": "h", "lends": "l", "out": "o", "comes": "c"}, []
    whole = [run for run in runs if not run.get("failed")]
    if len(whole) != len(runs):
        raise SystemExit(f"{path}: {len(runs) - len(whole)} games failed: the page would have to say so")
    for run in runs:
        looks, before = [], -1
        for look in run["looks"]:
            if look["error"] or not look["engines"]:
                continue
            states = "".join(said[one] for one in look["servers"])
            away = {cpu for cpu in look["away"] or [] if states[cpu // each] != "o"}
            is_new = not looks or (look["moves"], look["thinks"], states) != (looks[-1]["moves"], looks[-1]["thinks"], looks[-1]["servers"])
            heard = round(look["t"] + look["took"], 2)
            if heard - before < 0.19 and not is_new:
                continue
            before = heard
            looks.append({"t": heard, "moves": look["moves"], "thinks": bool(look["thinks"]), "servers": states,
                          "engines": [[on // each if on in away else 0, nodes, of, on] for on, nodes, _, of, _ in look["engines"]]})
        fresh(looks)
        out = [look["t"] for look in run["looks"] if "out" in (look["servers"] or [])]
        kept.append({
            "server": names.index(run["server"]) if run["server"] else None, "thought": run["thought"], "pulled": run.get("pulled"), "longest": round(max(look["took"] for look in run["looks"]), 2),
            "back": round(max(out) - run["pulled"], 1) if out else None, "up": [round(run["before"]["up"]), round(run["since"]["up"])] if run["server"] else None, "looks": looks})
    moves = {" ".join(run["moves"]) for run in runs}
    if len(moves) != 1:
        raise SystemExit(f"{path}: the games are not all the same, move for move")
    return {"day": head["day"], "tree": head["tree"], "where": head["where"], "names": names, "moves": moves.pop().split(), "begun": 8, "games": kept}


def opening(all_):
    """What the first picture of the page needs of the games, so that it stands before they are there."""
    if not all_:
        return None
    games_ = all_["games"]
    return {**{key: value for key, value in all_.items() if key != "games"}, "first": next(look for one in games_ if one["server"] is None for look in one["looks"] if look["thinks"] and look["t"] > 2.4), "many": len(games_), "resets": sum(one["server"] is not None for one in games_)}


def held():
    """A home that is gone for good with connections open to the machine: each round, as its line has it, and the sums of the last one."""
    every = numbers("held")
    if not every:
        return None
    said, rows = text("held"), []
    for number, home, away, of, share, on, boot, address, first, runs, went, answers, wrong, longest, each, missing, lines, bad in re.findall(
            r"^  (\d+): (\S+) is gone for good, with (\d+) of the machine's (\d+) processors at other servers, as (\d+)% of the time before, and \d+ connections open\. [\d.]+ s after, the machine answered on ([^,]+), "
            r"(with the same boot of its kernel|WITH ANOTHER BOOT) and (the same address|ANOTHER ADDRESS)\. The first client had its next answer after ([\d.]+) s, and every one after ([\d.]+) s\. (\d+) connections went on(?: \(ENDED: .*?\))?: (\d+) answers, (\d+) wrong, the longest after ([\d.]+) s, "
            r"and before the loss one at the middle after ([\d.]+) ms, 19 of 20 within [\d.]+ ms, where it took [\d.]+ ms with nobody to keep the machine; "
            r"files with a confirmed number missing: (\d+)\. Of (\d+) lines computed (\d+) wrong\.$", said, re.M):
        rows.append({"n": int(number), "home": home, "away": int(away), "of": int(of), "share": int(share), "first": float(first), "runs": float(runs), "on": on, "same": boot.startswith("with") and address.startswith("the"), "went": int(went),
                     "answers": int(answers), "wrong": int(wrong), "longest": float(longest), "each": float(each), "missing": int(missing), "lines": int(lines), "lines_wrong": int(bad)})
    if len(rows) != every["homes lost"] or sum(row["went"] for row in rows) != every["connections went on"] or sum(row["answers"] for row in rows) != every["answers"]:
        print(f"data.py: {under}held.txt is left out: its lines are not what its last one says", file=sys.stderr)
        return None
    return {"build": every["build"], "file": f"worker/try/halves/results/{under}held.txt", "cut": " --cut " in said, "rounds": rows, "open": every["connections open"], "went": every["connections went on"], "answers": every["answers"], "wrong": every["answers wrong"],
            "missing": every["confirmed missing"], "every": every["a point every s"], "first": every["first heard again after s middle"], "after": every["all heard again after s middle"], "waited": every["all heard again after s most"], "each": every["an answer after ms middle"], "alone": every["not kept an answer after ms"], "share": every["spread percent middle"]}


def together():
    """Every server lost at the same moment, and when every client was answered again."""
    every = numbers("together")
    return every and {"build": every["build"], "file": f"worker/try/halves/results/{under}together.txt", "times": every["all servers lost"], "went": every["went on"], "answers": every["answers"], "missing": every["confirmed missing"], "wrong": every["answers wrong"],
                      "after": every["served again after s middle"], "most": every["served again after s most"]}


def known_home():
    """The count of primes with its home taken away for good, kept with a point every so many seconds."""
    every = numbers("known-home")
    if not every:
        return None
    return {"build": every["build"], "file": f"worker/try/halves/results/{under}known-home.txt", "homes": every["homes lost"], "went": every["went on from a point"], "right": len(re.findall(r": right\. [\d.]+ s in all\.$", text("known-home"), re.M)),
            "after": every["ran again after s middle"], "back": every["went back s middle"], "every": every["a point every s"]}


def lamps():
    """Every loss of that run, none left out: its line in the file, its number, the milliseconds since the first, which
    server, after how many milliseconds the machine was seen to go on, the orders confirmed by then, and the processors away, a bit for each."""
    found = the_run()
    if not found:
        return None
    run, of = found
    written = [(line, json.loads(one)) for line, one in enumerate(text_of(run / "losses.jsonl").splitlines(), 1) if '"loss"' in one]
    names = sorted({one["far"] for _, one in written})
    began = written[0][1]["unix"]
    end = lines_of(run / "customers.jsonl")[-1]
    return {"file": f"worker/try/halves/results/marathon/{run.name}/{'losses.jsonl.gz' if (run / 'losses.jsonl.gz').exists() else 'losses.jsonl'}", "run": run.name, "where": of["where"], "how": of["how"], "tree": of["tree"][:12], "began": round(began * 1000), "servers": names,
            "orders": end["confirmed"], "wrong": end["wrong"], "broken": end["broken"], "connections": end.get("connections", end.get("open", 0) + end["broken"]),
            "losses": [[line, one["loss"], round((one["unix"] - began) * 1000), names.index(one["far"]), round(one["seen_after_s"] * 1000), one["confirmed_before"], sum(1 << cpu for cpu in one["away"]),
                        # Whether home had said, of each half that lent, that nothing would end with it.
                        int(all(not half.get("ends") and not half.get("programs") for half in one["would_cost"]))] for line, one in written]}


def shelf():
    """Every result that is there: what was asked, on what, and all the numbers of its last line."""
    asked = []
    about = RESULTS / "README.md"
    for names, what in re.findall(r"^\| (`.+?) \| (.+?) \|$", about.read_text(encoding="utf-8") if about.exists() else "", re.M):
        asked.append((re.findall(r"`([^`]+)`", names), plain(what)))
    # What is measured since the list was written.
    if not any("postgres" in names for names, _ in asked):
        asked.append((["postgres"], "A database that is not ours, and what its clients saw confirmed, while servers are lost"))
    group = lambda name: next((at for at, (names, _) in enumerate(asked) for one in names if one == name or (one.endswith("*") and name.startswith(one[:-1]))), None)
    files = []
    for where in ("", "metal/"):
        for path in sorted((RESULTS / where).glob("*.txt")):
            lines = path.read_text(encoding="utf-8").strip().splitlines()
            last = lines[-1] if lines else ""
            pairs = [one.split(": ", 1) for one in last.removeprefix("In numbers: ").split("; ")] if last.startswith("In numbers: ") else []
            build = head("\n".join(lines))
            files.append({"name": where + path.stem, "group": group(path.stem), "says": says_of(path.stem, where), "build": build and {**build, **({"physical": True} if where else {})}, "lines": len(lines), "numbers": pairs})
    # What stands beside them and is no measure.
    papers = [{"name": path.relative_to(RESULTS).as_posix(), "title": plain(path.read_text(encoding="utf-8").splitlines()[0].lstrip("# "))} for path in sorted((RESULTS / "metal").glob("*.md"))]
    return {"asked": [what for _, what in asked], "files": files, "papers": papers}


def asks():
    """The same request, of virtax as it was released and of this fork: what each printed."""
    every = {}
    for name in ("refused", "made"):
        lines = text(name)
        found = lines and re.search(r"^more processors than any server:\n(\$ .*?)\nexit \d+$", lines, re.M | re.S)
        every[name] = found and {"build": head(lines), "lines": found[1].splitlines()}
    return every if all(every.values()) else None


def faults():
    """FAULTS.md, table by table, as it is."""
    path = HERE.parent / "worker/try/halves/FAULTS.md"
    if not path.exists():
        return None
    parts = []
    for title, body in re.findall(r"^## (.+?)\n(.*?)(?=^## |\Z)", path.read_text(encoding="utf-8"), re.M | re.S):
        rows = [[cell.strip() for cell in line.strip().strip("|").split(" | ")] for line in body.splitlines() if line.startswith("|")]
        parts.append({"title": title, "rows": rows[2:], "head": rows[0] if rows else [], "list": re.findall(r"^- (.+?)(?=\n- |\Z)", body.strip(), re.M | re.S) if not rows else [],
                      "words": "" if rows or body.strip().startswith("- ") else plain(body)})
    return parts


def flight(path):
    was = json.loads(path.read_text(encoding="utf-8"))
    began, each = was["work"]["began"], was["on_each_server"]
    if not began:
        return None
    # The older ones say nothing of themselves but when they were.
    earlier = "servers" not in was
    lent = {was["after"]["lent"]["by"]: was["after"]["lent"]["cpus"]} if earlier else was["lent"]
    if earlier:
        lent = {by: list(range(was["processors"] - cpus, was["processors"])) for by, cpus in lent.items()}
    names = ["worker-0", *lent] if earlier else was["servers"]
    home = [cpu for cpu in range(was["processors"]) if cpu not in sum(lent.values(), [])]
    servers = [{"name": name, "runs": lent.get(name, []) if at else home} for at, name in enumerate(names)]
    build = next((head(said) for said in (one.read_text(encoding="utf-8") for one in sorted(RESULTS.glob("*.txt"))) if re.search(rf"^{re.escape(path.name)}: ", said, re.M)), None)
    day = time.strftime("%Y-%m-%d", time.gmtime(began))
    one_alone = alone(len(names), each)
    keep = [look for look in was["looks"] if look["at"] >= began - 0.2 and "asked" in look]
    record = {
        "build": build or {"day": day, "servers": len(names), "each": each, "tree": None, "earlier": earlier},
        "servers": servers, "alone": one_alone and round(one_alone, 1), "tenths": was["work"]["each_tenth"],
        "events": [{"at": round(one["at"] - began, 2), "took": round(one["done"] - one["at"], 3), "what": one["what"].split()[0],
                    **({"server": names.index(one.get("server", names[1]))} if one["what"].startswith("die") else {})} for one in was["events"]],
        # When, who is away, pages asked for and given in all, and how many others have a part of it.
        "looks": [[round(look["at"] - began, 2), sum(1 << cpu for cpu in look["away"]), look["asked"] + look["lent"], look.get("lenders", len(names) - 1)] for look in keep],
    }
    if was["work"].get("each_program"):
        record["programs"] = was["work"]["each_program"]
    ended = next((one for one in was["phases"] if one["phase"] != "running"), None)
    if ended:
        at = round(ended["at"] - began, 1)
        record["after"] = {"phase": ended["phase"], "at": at, "why": ended["why"]}
        record["tenths"] += [0] * (round(at * 10) + 40 - len(record["tenths"]))
    record["seconds"] = len(record["tenths"]) / 10
    return record


def main():
    runs = [run for run in map(flight, sorted(RESULTS.glob("flight*.json"))) if run]
    # What the machine did before it was as it is now is shown only while there is nothing newer.
    runs = [run for run in runs if not run["build"]["earlier"]] or runs
    runs.sort(key=lambda run: (run["build"]["earlier"], -len(run["servers"]), any(one["what"] == "die" for one in run["events"]) == run["build"]["earlier"]))
    measured = {"speed": speed(), "daily": daily(), "losses": losses(), "homes": homes(), "goes_back": goes_back(), "beside": beside(), "marathons": marathons(), "programs": programs(), "metal": metal(), **{name: numbers(name) for name in ("memory", "secret", "order", "moves", "asked", "rules", "known", "mistakes", "soak")}}
    stale = []
    played = games()
    for name, what in (("runs", runs), ("measured", measured), ("said", sentences()), ("lamps", lamps()), ("games", played), ("opening", opening(played)), ("shelf", shelf()), ("faults", faults()), ("asks", asks()), ("proofs", {"known": on_both(known), "database": on_both(database), "held": on_both(held), "together": together(), "known_home": known_home()})):
        path = OUT / f"{name}.json"
        said = json.dumps(what, separators=(",", ":")) + "\n"
        if "--check" not in sys.argv:
            path.write_text(said, encoding="utf-8", newline="\n")
        elif not path.exists() or path.read_text(encoding="utf-8") != said:
            stale.append(path.name)
    if stale:
        sys.exit(f"{', '.join(stale)}: not what {RESULTS} says; run python3 site/data.py")


if __name__ == "__main__":
    main()
