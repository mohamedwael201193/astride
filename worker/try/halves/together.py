"""Every server loses its power at the same moment: `measure together`.

`vx machine keep --hold` keeps a machine that runs on several servers, and its points lie in the
pool, which is in none of them. So when all of them are gone at once, the one that it is told by too,
nothing is left but the last point and what the cluster wrote down. Once the servers
are back, the machine goes on from that point by itself: the same boot of its kernel, and every
program in the middle of what it did.

A client outside of all the servers has connections open to a program in the machine, by a relay on
the first server, half of it on the server and half in a small machine there, as a server's own
programs reach no machine of another. Both begin again with the server, and what the machine says goes there only once a point
has it. Each number that it sends is written to a file there, the file is made to reach the disk, and
only then the number comes back. A connection through a server that lost its memory ends, so the
client makes it once more, and is told how many numbers the file has: never fewer than were
confirmed. Programs compute on every processor meanwhile, and each line that they write has to be
the one that arithmetic says.

This is run on a computer that is none of the servers, with `vx` and ssh to each of them."""

import json
import os
import random
import shlex
import socket
import threading
import time
from concurrent.futures import ThreadPoolExecutor

from goes_back import CHAIN, STEPS, as_it_is, chain, far
from held import BY_CLUSTER, keeps, middle
from servers import Machine, Server, Stops, asked, named, until, vx

PORT, CONNECTIONS, LINES = 7071, 4, 400
KEEPS = f"""
import os, socket, threading
def one(c):
    c.setsockopt(6, 1, 1)
    name = c.recv(8, socket.MSG_WAITALL).decode()
    path = "/var/tmp/told." + name
    file = os.open(path, os.O_CREAT | os.O_WRONLY | os.O_APPEND)
    count = os.path.getsize(path) // 9
    c.sendall(b"%08d" % count)
    while len(said := c.recv(8, socket.MSG_WAITALL)) == 8:
        os.write(file, said + b"\\n")
        os.fsync(file)
        c.sendall(said)
s = socket.create_server(("", {PORT}))
while True:
    threading.Thread(target=one, args=(s.accept()[0],), daemon=True).start()
"""
RELAY = f"""
import socket, threading
def copies(a, b):
    try:
        while some := a.recv(65536):
            b.sendall(some)
    except OSError:
        pass
    for one in (a, b):
        try:
            one.shutdown(2)
        except OSError:
            pass
def one(a):
    try:
        b = socket.create_connection(("ADDRESS", {PORT}), 2)
    except OSError:
        return a.close()
    b.settimeout(None)
    for line in (a, b):
        line.setsockopt(6, 1, 1)
    threading.Thread(target=copies, args=(a, b), daemon=True).start()
    copies(b, a)
s = socket.create_server(("", {PORT}))
while True:
    threading.Thread(target=one, args=(s.accept()[0],), daemon=True).start()
"""
BEGINS = """sudo sh -c 'printf "%s" "$1" > /etc/measure-relay.py; printf "[Service]\\nExecStart=/usr/bin/python3 /etc/measure-relay.py\\nRestart=always\\nRestartSec=0.2\\n[Install]\\nWantedBy=multi-user.target\\n" > /etc/systemd/system/measure-relay.service; systemctl daemon-reload; systemctl enable --now measure-relay; sync' sh """
ENDS = "sudo systemctl disable --now measure-relay; sudo rm -f /etc/systemd/system/measure-relay.service /etc/measure-relay.py"
# No journal is written out before, and nothing is told.
RESETS = "sudo sh -c 'echo 1 > /proc/sys/kernel/sysrq; echo b > /proc/sysrq-trigger'"


class Client:
    """One connection, made again each time that it ends, and every number that was confirmed on it."""

    def __init__(self, name, to):
        self.name, self.to, self.over = name, to, threading.Event()
        self.confirmed, self.fewer, self.wrong, self.made, self.times = 0, 0, 0, 0, []
        self.thread = threading.Thread(target=self.goes, daemon=True)
        self.thread.start()

    def goes(self):
        while not self.over.is_set():
            try:
                with socket.create_connection(self.to, 2) as line:
                    line.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
                    line.settimeout(3)
                    line.sendall(b"%08d" % self.name)
                    there = int(line.recv(8, socket.MSG_WAITALL) or b"-1")
                    if there < 0:
                        continue
                    self.made += 1
                    # What was under way may be there or not; what was confirmed has to be.
                    self.fewer += there < self.confirmed
                    number = there
                    while not self.over.is_set():
                        number += 1
                        line.sendall(b"%08d" % number)
                        said = line.recv(8, socket.MSG_WAITALL)
                        if len(said) < 8:
                            break
                        self.wrong += said != b"%08d" % number
                        self.confirmed = number
                        self.times.append(time.time())
            except OSError:
                time.sleep(0.1)

    def ends(self):
        self.over.set()
        self.thread.join(10)


def from_outside():
    """The workers of the cluster, and this is none of them."""
    members = [one for one in asked("node", "list")["members"] if one["kind"] == "worker"]
    down = [one["name"] for one in members if one["health"] != "alive"]
    if down:
        raise Stops(f"not every worker of the cluster is there: {', '.join(down)}")
    return sorted((Server(one, False) for one in members), key=lambda one: one.name)


def once(say, every, number, given, reference):
    # The relay is not at the machine's home: what is heard there is not held back.
    door, home, *_ = every
    machine = Machine(2 * home.cpus, given.memory, on=home, name=f"together-{number}", disk=named("disk", os.environ.get("PROGRAMS_DISK", "programs")))
    kept, other, relay, clients = None, None, None, []
    try:
        relay = Machine(1, "512M", on=door, name=f"relay-{number}", disk=named("disk", os.environ.get("PROGRAMS_DISK", "programs")), spreads=False, runs=("python3", "-c", RELAY.replace("ADDRESS", machine.address())))
        door.do(BEGINS + shlex.quote(RELAY.replace("ADDRESS", relay.address())), 20)
        until(120, lambda: len(machine.lent()) >= 1, "nobody lends to it", 0.3)
        machine.do("python3", "-c", "import sys; open('/program.py', 'w').write(sys.argv[1])", KEEPS)
        machine.do("sh", "-c", "setsid python3 /program.py > /answers.out 2>&1 < /dev/null &")
        for seed in reference:
            machine.do("sh", "-c", f"setsid perl -e '{CHAIN}' {seed} {LINES} {STEPS} > /var/tmp/chain.{seed} 2>&1 < /dev/null &")
        boot = machine.boot()
        kept = keeps(given, machine)
        until(60, kept.ready, "no point of it is ready", 0.2)
        clients = [Client(name, (door.at, PORT)) for name in range(CONNECTIONS)]
        until(60, lambda: all(one.confirmed for one in clients), "the client hears nothing of the machine", 0.2)
        time.sleep(random.uniform(10, 20))
        before = sum(one.confirmed for one in clients)
        with ThreadPoolExecutor(len(every)) as all_:
            list(all_.map(lambda one: one.do(RESETS, 5), every))
        at = time.time()
        # The machine is of use again once a client has a number confirmed that it had not.
        until(600, lambda: all(one.times and one.times[-1] > at + 1 for one in clients), "the machine does not answer again", 0.1)
        serves = max(min(when for when in one.times if when > at + 1) for one in clients) - at
        went, _ = kept.went_on(240)
        other = as_it_is(machine, went)
        other.up(120)
        time.sleep(10)
        for one in clients:
            one.ends()
        files = {one.name: other.do("cat", f"/var/tmp/told.{one.name:08d}")[0].split() for one in clients}
        missing = sum(files[one.name][: one.confirmed] != [f"{n:08d}" for n in range(1, one.confirmed + 1)] for one in clients)
        until(900, lambda: min(far(other) or [0]) == LINES, "the programs do not come to their end", 2)
        lines = {seed: other.do("cat", f"/var/tmp/chain.{seed}")[0].splitlines() for seed in reference}
        wrong = sum(one != two for seed, found in lines.items() for one, two in zip(found, reference[seed])) + sum(abs(len(found) - LINES) for found in lines.values())
        numbers = {"same": other.boot() == boot, "serves": serves, "answers": sum(one.confirmed for one in clients), "before": before, "missing": missing + sum(one.fewer for one in clients), "bad": sum(one.wrong for one in clients), "lines": wrong}
        say(f"  {number}: all {len(every)} servers lost their memory at once, with {before} numbers confirmed. {serves:.1f} s after, every client had an answer again, from the machine on {other.state()['on']}, "
            f"{'with the same boot of its kernel' if numbers['same'] else 'WITH ANOTHER BOOT'}. {numbers['answers']} numbers confirmed in all, {numbers['bad']} wrong, files with a confirmed one missing: {numbers['missing']}. Of {LINES * len(reference)} lines computed {wrong} wrong.")
        return numbers
    finally:
        for one in clients:
            one.over.set()
        if kept:
            kept.ends()
        door.do(ENDS, 20)
        if relay:
            relay.__exit__()
        if other:
            other.__exit__()
        machine.__exit__()
        for one in asked("point", "list")["points"]:
            if (one.get("name") or "").startswith("kept"):
                vx("point", "remove", one["id"], check=False)
        until(240, lambda: all(one["health"] == "alive" for one in asked("node", "list")["members"]), "not every server is back", 2)
        for one in every:
            if given.after:
                one.do(given.after, 120)


def together(given, say):
    every = from_outside()
    if len(every) < 2:
        raise Stops("it takes two servers")
    say(__doc__.split("\n\n", 1)[1].strip())
    if given.by_cluster:
        say(BY_CLUSTER)
    say(f"\nA point every {given.each_s:g} s. {len(every)} servers, and the cluster's own record is on {len(asked('node', 'list')['controls'])} of them.")
    reference = {seed: chain(seed, LINES) for seed in range(1, 2 * every[1].cpus + 1)}
    all_ = [once(say, every, number, given, reference) for number in range(1, (given.times or 5) + 1)]
    total = lambda what: sum(one[what] for one in all_)
    say.ends(all_servers_lost=len(all_), went_on=total("same"), answers=total("answers"), answers_wrong=total("bad"), confirmed_missing=total("missing"), lines_wrong=total("lines"), a_point_every_s=f"{given.each_s:g}",
             served_again_after_s_middle=f"{middle([one['serves'] for one in all_]):.1f}", served_again_after_s_most=f"{max(one['serves'] for one in all_):.1f}")
    return all(one["same"] and not (one["bad"] or one["missing"] or one["lines"]) for one in all_)
