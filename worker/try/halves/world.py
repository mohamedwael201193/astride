"""The home is taken away for good, and the connections that the machine itself opened to the world live: `measure world`.

`vx machine keep --hold` lets nobody hear of the machine what no other server has. What the machine says to the world goes
out by the address of a server, which translates it, and that was its home: with the home such connections end. With
`--outside` they leave by the server that follows the machine. It translates them, and it is where the machine goes on.

Here a program in the machine has connections open to a computer that is no part of the cluster. On each it says one
number after another, each written to a file there and made to reach the disk first, and that computer says each number back with
how many it has had on this connection. Then the machine's home is reset. That computer sees what
becomes of each connection, by its own clock: whether it goes on, whether a number is missing, comes twice or out of its place, and for
how long it heard nothing. As a control one more connection is open that was made before the machine was kept so, by the home: it has to end."""

import json
import random
import shlex
import time

from goes_back import BACK, GONE, as_it_is
from held import BY_CLUSTER, keeps, middle
from killed import is_back
from replaced import looks
from servers import SSH, Machine, Stops, asked, cut, named, run, tried, until

import os
import subprocess

PORT, CONNECTIONS = 7074, 4
# On the computer outside. All in one line for each connection once it is told to end.
HEARS = f"""
import json, socket, sys, threading, time
all_ = {{}}
def one(c, at):
    c.setsockopt(6, 1, 1); c.settimeout(60)
    did = dict(name=None, heard=0, wrong=0, last=time.time(), gaps=[], ended=None, by=at[0])
    try:
        did["name"] = c.recv(8, socket.MSG_WAITALL).decode(); all_[did["name"]] = did
        while len(said := c.recv(8, socket.MSG_WAITALL)) == 8:
            now = time.time()
            if now - did["last"] > 0.2: did["gaps"].append([did["last"], now])
            did["last"] = now
            did["heard"] += 1; did["wrong"] += int(said) != did["heard"]
            c.sendall(b"%08d" % did["heard"])
        did["ended"] = "it was closed"
    except OSError as why:
        did["ended"] = str(why)
s = socket.create_server(("", {PORT}), reuse_port=True)
def takes():
    while True:
        threading.Thread(target=one, args=s.accept(), daemon=True).start()
threading.Thread(target=takes, daemon=True).start()
for line in sys.stdin:
    print(json.dumps([dict(one, silent=time.time() - one["last"]) for one in all_.values()]), flush=True)
"""
SAYS = f"""
import os, socket, sys, time
name = sys.argv[2]
c = socket.create_connection((sys.argv[1], {PORT}), 30); c.setsockopt(6, 1, 1); c.settimeout(None)
c.sendall(b"%08d" % int(name))
file, n = os.open("/var/tmp/world." + name, os.O_CREAT | os.O_WRONLY | os.O_APPEND), 0
while True:
    n += 1
    os.write(file, b"%08d\\n" % n); os.fsync(file)
    c.sendall(b"%08d" % n)
    got = c.recv(8, socket.MSG_WAITALL)
    if len(got) < 8 or int(got) != n:
        os.write(file, b"WRONG %r\\n" % got); break
"""


def once(say, every, number, given):
    _, home, *_ = every
    machine = Machine(2 * home.cpus, given.memory, on=home, name=f"world-{number}", disk=named("disk", os.environ.get("PROGRAMS_DISK", "programs")))
    kept, other, hears = None, None, None
    try:
        hears = subprocess.Popen([*SSH, given.outside, f"python3 -c {shlex.quote(HEARS)}"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
        def heard():
            hears.stdin.write("\n")
            hears.stdin.flush()
            return {int(one["name"]): one for one in json.loads(hears.stdout.readline())}
        until(120, lambda: looks(home, machine).get("lenders", 0) >= 1, "nobody lends to it", 0.3)
        machine.do("python3", "-c", "import sys; open('/program.py', 'w').write(sys.argv[1])", SAYS)
        begins = lambda name: machine.do("sh", "-c", f"setsid python3 /program.py {given.outside} {name} > /said.{name} 2>&1 < /dev/null &")
        # It answers once it listens.
        heard()
        begins(0)
        until(30, lambda: 0 in heard(), "the computer outside hears nothing of the machine", 0.5)
        boot, address = machine.boot(), machine.address()
        kept = keeps(given, machine, outside=True)
        until(60, kept.ready, "no point of it is ready", 0.2)
        until(60, lambda: machine.state().get("labels", {}).get("kept-at"), "no server follows it", 0.3)
        time.sleep(4)
        for name in range(1, CONNECTIONS + 1):
            # A command that is refused has begun nothing, and is given again.
            until(20, lambda name=name: begins(name)[1] == 0, "a command into the machine is refused", 0.3)
        until(30, lambda: len(heard()) == CONNECTIONS + 1, "not every connection is open", 0.5)
        time.sleep(random.uniform(10, 20))
        before = heard()
        by = {one["by"] for name, one in before.items() if name}
        at = cut(home, given, GONE)
        went, _ = kept.went_on(240)
        other = as_it_is(machine, went)
        other.up(120)
        time.sleep(20)
        after = heard()
        ours = [after[name] for name in range(1, CONNECTIONS + 1)]
        on = [one for one in ours if one["ended"] is None and one["silent"] < 5]
        said = {name: other.do("cat", f"/var/tmp/world.{name}")[0].split() for name in range(1, CONNECTIONS + 1)}
        # What that computer has heard the machine has written down, and both have the same numbers.
        missing = sum(said[int(one["name"])][: one["heard"]] != [f"{n:08d}" for n in range(1, one["heard"] + 1)] for one in ours)
        control = after[0]["silent"] > 15 or after[0]["ended"] is not None
        # Its clock and this one's may differ by some thousandths of a second. What began before the loss and ended after it is the loss's.
        spans = lambda one: max((end - start for start, end in one["gaps"] if start < at + 2 and end > at), default=0.2)
        numbers = {"on": len(on), "heard": sum(one["heard"] for one in ours), "wrong": sum(one["wrong"] for one in ours), "missing": missing, "same": other.boot() == boot and other.address() == address,
                   "longest": max(map(spans, ours)), "first": min(map(spans, ours)), "other": max((end - start for one in ours for start, end in one["gaps"] if not (start < at + 2 and end > at)), default=0.2), "control": control, "by": by, "after": sum(one["heard"] - before[int(one["name"])]["heard"] for one in ours)}
        say(f"  {number}: {home.name} is gone for good, with {CONNECTIONS} connections open from the machine to a computer outside, which saw them come from {', '.join(sorted(by))}. The machine went on at {other.state()['on']}, {'with the same boot of its kernel and the same address' if numbers['same'] else 'NOT THE SAME'}. "
            f"{len(on)} of them went on: {numbers['heard']} numbers heard there, {numbers['after']} of them after that, {numbers['wrong']} missing, twice or out of their place, the first silent for {numbers['first']:.2f} s by the loss and the last for {numbers['longest']:.2f} s, and none for more than {numbers['other']:.2f} s at any other time; files of the machine without one that was heard: {missing}. The one that was made before {'ended' if control else 'WENT ON AS WELL'}.")
        return numbers
    finally:
        if hears:
            hears.stdin.close()
            hears.kill()
        if kept:
            kept.ends()
        if other:
            other.__exit__()
        run([*SSH, "-O", "exit", home.at])
        until(240, lambda: run([*SSH, home.at, "true"], 8)[1] == 0, f"{home.name} does not come back", 2)
        home.do(BACK, 60)
        is_back(home, given.after)
        machine.__exit__()
        for one in asked("point", "list")["points"]:
            if (one.get("name") or "").startswith("kept"):
                until(20, lambda one=one: tried("point", "remove", one["id"])[1] == 0, every=1)


def world(given, say, every):
    if len(every) < 3 or not given.outside:
        raise Stops("it takes three servers, and with --outside the address of a computer that is none of them and lets this one in by ssh")
    say(__doc__.split("\n\n", 1)[1].strip() + "\n" + (BY_CLUSTER + "\n" if given.by_cluster else "") + f"\nA point every {given.each_s:g} s.\n")
    all_ = [once(say, every, number, given) for number in range(1, (given.times or 5) + 1)]
    total = lambda what: sum(one[what] for one in all_)
    say.ends(homes_lost=len(all_), connections_open=len(all_) * CONNECTIONS, connections_went_on=total("on"), numbers_heard=total("heard"), heard_after_the_loss=total("after"), not_in_their_place=total("wrong"), files_without_one=total("missing"),
             silent_by_the_loss_s_middle=f"{middle([one['longest'] for one in all_]):.2f}", silent_by_the_loss_s_most=f"{max(one['longest'] for one in all_):.2f}", silent_at_another_time_s_most=f"{max(one['other'] for one in all_):.2f}", control="ended each time" if all(one["control"] for one in all_) else "DID NOT END", servers=len(every))
    return all(one["same"] and one["on"] == CONNECTIONS and not (one["wrong"] or one["missing"]) and one["control"] for one in all_)
