"""Everything that `measure` measures, one after another, for a night in which
nobody looks: `measure all`. What fails is tried once more at the end, and what
came of each try is kept. It ends with one line that says what is missing."""

import json
import os
import re
import shlex
import subprocess
import sys
import time

from servers import HERE, run, until, vx

# The result, the words of `measure` for it, and how long it may take in
# minutes. In the order in which they are worth the most: what is not reached
# in a night is at the end, but for the resets, which leave servers that were
# started anew behind them. {hours} is what is left for those that take whatever
# they are given.
LIST = [
    ("speed", "speed", 60),
    ("daily", "daily", 30),
    ("lost", "lost --times 9 --kinds counts holds mixed --beside home", 100),
    ("lost-kernel", "lost --times 10 --kinds kernel --beside home", 60),
    ("lost-two", "lost --times 10 --kinds counts --at-once 2 --beside home", 60),
    ("lost-flood", "lost --times 4 --kinds flood --beside home", 40),
    ("lost-everywhere", "lost --times 4 --kinds counts --beside everywhere", 30),
    ("lost-held", "lost --times 8 --kinds forks direct --beside home", 60),
    ("memory", "memory", 30),
    ("asked", "asked", 30),
    ("secret", "secret", 15),
    ("moves", "moves --minutes 15", 40),
    ("safe", "safe", 15),
    ("soak", "soak --minutes 20", 40),
    ("flight", "flight --steps '5 fetch, 15 send, 40 die'", 15),
    ("made", "refused", 10),
    ("programs", "programs --alone 1 --hours {programs}", None),
    ("order", "order --minutes {order}", None),
    ("reset", "reset --times 5 --kinds counts --beside home --after '{after}'", 60),
]
# Those that need this repository with cargo, and no server.
SOURCES = [("rules", "rules", 60), ("mistakes", "mistakes", 240)]
# What cannot be made on this build, and where it comes from.
ELSEWHERE = {"refused": "`measure refused` on a cluster of virtax as it was released, before this fork is installed"}


def is_whole(file):
    return file.exists() and file.read_text().rstrip().splitlines()[-1].startswith("In numbers: ")


def cleared():
    """What a measurement that was ended by force left: its machines and disks,
    by the names that they are given here."""
    ours = re.compile(r"(measured-\d+|asked-\d+|from-the-point|web)")
    out, code = run(["vx", "machine", "list", "--json"])
    for one in json.loads(out)["machines"] if code == 0 else ():
        if ours.fullmatch(one["name"]):
            vx("machine", "stop", one["id"], "--force", "--wait", check=False)
            vx("machine", "remove", one["id"], check=False)
    out, code = run(["vx", "disk", "list", "--json"])
    for one in json.loads(out)["disks"] if code == 0 else ():
        if re.fullmatch(r"measure-\d+", one["name"]):
            vx("disk", "remove", one["id"], check=False)


def with_programs(into, say):
    """The disk that `programs` needs, made if there is none."""
    out, code = run(["vx", "disk", "list", "--json"])
    if code != 0 or any(one["name"] == os.environ.get("PROGRAMS_DISK", "programs") for one in json.loads(out)["disks"]):
        return
    began = time.time()
    with (into / "disk.log").open("w") as log:
        code = subprocess.run([sys.executable, "-u", str(HERE / "measure"), "disk"], stdin=subprocess.DEVNULL, stdout=log, stderr=subprocess.STDOUT, timeout=1800).returncode
    say(f"{time.strftime('%H:%M', time.gmtime())} the disk for `programs`: {'made' if code == 0 else 'NOT MADE, see disk.log'} in {(time.time() - began) / 60:.0f} min")


def tried(name, words, minutes, into, say):
    """One of them, in a process of its own: whether its result is whole."""
    file, log = into / f"{name}.txt", into / f"{name}.log"
    file.unlink(missing_ok=True)
    began = time.time()
    command = [sys.executable, "-u", str(HERE / "measure"), *words, "--out", str(file)]
    with log.open("a") as to:
        process = subprocess.Popen(command, stdin=subprocess.DEVNULL, stdout=to, stderr=subprocess.STDOUT, start_new_session=True)
        try:
            code = process.wait(minutes * 60)
        except subprocess.TimeoutExpired:
            code = f"no end within {minutes:.0f} minutes"
            process.send_signal(2)
            try:
                process.wait(120)
            except subprocess.TimeoutExpired:
                os.killpg(process.pid, 9)
                process.wait()
    took, whole = (time.time() - began) / 60, is_whole(file)
    if whole:
        say(f"{time.strftime('%H:%M', time.gmtime())} {name}: {took:.0f} min, {'as it should be' if code == 0 else 'NOT ALL AS IT SHOULD BE'}: {file.read_text().rstrip().splitlines()[-1][:600]}")
    else:
        last = (log.read_text(errors="replace").rstrip().splitlines() or ["nothing"])[-1]
        part = file.with_name(file.name + ".unfinished")
        if part.exists():
            part.replace(file.with_name(f"{name}.broken-{time.strftime('%H%M', time.gmtime())}.txt"))
        say(f"{time.strftime('%H:%M', time.gmtime())} {name}: BROKEN OFF after {took:.0f} min ({code}): {last[:400]}")
    return whole, code


def everything(given):
    into = (given.into or HERE / "results").resolve()
    into.mkdir(parents=True, exist_ok=True)
    began, end = time.time(), time.time() + given.hours * 3600
    log = (into / "all.txt").open("w", newline="\n")

    def say(text):
        print(text, flush=True)
        log.write(text + "\n")
        log.flush()

    chosen = SOURCES if given.sources else LIST
    names = [name for name, *_ in chosen if not given.only or name in given.only]
    say(f"# {time.strftime('%Y-%m-%d %H:%M:%S', time.gmtime())} UTC, within {given.hours:g} hours: {' '.join(names)}")
    whole, bad, broken = [], [], []

    def one(name, words, minutes):
        if not given.sources:
            cleared()
            # A server that was lost or reset may be on its way back still.
            every = lambda: all(member["health"] == "alive" for member in json.loads(run(["vx", "node", "list", "--json"])[0] or '{"members":[{"health":"?"}]}')["members"])
            until(300, every, every=5)
            if name == "programs":
                with_programs(into, say)
        # What is left is shared by the two that take what they are given, once the resets have theirs.
        left = max(0.2, (end - time.time()) / 3600 - (1 if "reset" in names else 0))
        words = words.format(programs=f"{left * 0.6 if 'order' in names else left:.2f}", order=f"{max(5, left * 60 - 10):.0f}", after=given.after or "true")
        stops = [] if given.sources else ["--stop-others"]
        done, code = tried(name, [*shlex.split(words), *stops, *(["--flight", str(into / "flight.json")] if name == "flight" else [])], minutes or left * 60 + 30, into, say)
        if done:
            whole.append(name)
            if code != 0:
                bad.append(name)
        return done

    for name, words, minutes in chosen:
        if name in names and not one(name, words, minutes):
            broken.append((name, words, minutes))
    for name, words, minutes in broken:
        if time.time() > end:
            break
        say(f"once more, for it was broken off: {name}")
        one(name, words, minutes)
    missing = [name for name in names if name not in whole]
    other = [name for name, *_ in SOURCES + LIST if name not in [one for one, *_ in chosen]] if not given.only else []
    say(f"{len(whole)} of {len(names)} are there after {(time.time() - began) / 3600:.1f} hours; MISSING: {', '.join(missing) or 'none'}; not all as it should be in: {', '.join(bad) or 'none'}"
        + (f"; to be made elsewhere: {', '.join(other)} (measure all{'' if given.sources else ' --sources'})" if other else "") + f", refused ({ELSEWHERE['refused']})")
    log.close()
    sys.exit(bool(missing or bad))
