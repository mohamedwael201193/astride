"""One machine, one connection to it, and three servers that lose their power.

The machine has as many processors as two servers, so it runs on both. In it a program counts: each number
that it is sent goes to a file, the file is made to reach the disk, and only then the number is confirmed. The client is a small
machine on the third server and sends the next number only after that. So a connection that ends and a confirmed number that is
not in the file are both seen, and the client's own clock says for how long it heard nothing."""

import json
import select
import subprocess
import time

from cluster import Vx
from servers import Stops, until

PORT = 7070
COUNTS = f"""
import os, socket, sys, threading
# On the home's own processors, as the disk and the network are there.
os.sched_setaffinity(0, range(int(sys.argv[1])))
def one(c):
    c.setsockopt(6, 1, 1)
    file = os.open("/counted", os.O_CREAT | os.O_WRONLY | os.O_APPEND)
    while len(said := c.recv(8, socket.MSG_WAITALL)) == 8:
        os.write(file, said + b"\\n")
        os.fsync(file)
        c.sendall(said)
s = socket.create_server(("", {PORT}))
while True:
    threading.Thread(target=one, args=(s.accept()[0],), daemon=True).start()
"""
# What it has seen is in a file of its own, a whole one at any moment. Silences under a twentieth of a second are not listed.
ASKS = f"""
import json, os, socket, sys, time
did = dict(confirmed=0, last_at=0, wrong=0, silences=[], ended=None)
def says():
    with open("/seen.new", "w") as file:
        json.dump(did, file)
    os.rename("/seen.new", "/seen")
c = socket.create_connection((sys.argv[1], {PORT}), 60)
c.setsockopt(6, 1, 1)
# Once it hears nothing for so long, all that it knows is written down.
c.settimeout(0.2)
last = said = time.monotonic()
try:
    while True:
        n = b"%08d" % (did["confirmed"] + 1)
        c.sendall(n)
        got = b""
        while len(got) < 8:
            try:
                more = c.recv(8 - len(got))
            except TimeoutError:
                if said < last:
                    says()
                    said = time.monotonic()
                continue
            if not more:
                raise OSError("the other side closed it")
            got += more
        now = time.monotonic()
        did["wrong"] += got != n
        did["confirmed"] += 1
        did["last_at"] = now
        if now - last > 0.05:
            did["silences"].append(round(now - last, 3))
            # Written down at once, so that what came before a loss is there before it.
            said = 0
        last = now
        if now - said > 0.2:
            says()
            said = now
except OSError as why:
    did["ended"] = str(why)
    did["silences"].append(round(time.monotonic() - last, 3))
says()
"""


# One program for each processor that the home has not, in its own memory: a line for so many steps of arithmetic, each from
# the one before. So a processor or a page that is not what it was shows in every line after it. They stand still, and cost
# nothing, but for the moments around a loss.
STEPS = 1_000_000
CHAIN = ("$| = 1; use integer; my ($x, $n) = ($ARGV[0], 0); "
         f"while (1) {{ for (1 .. {STEPS}) {{ $x = ($x * 1103515245 + 12345) & 0x7fffffff }} $n++; print \"$n $x\\n\" }}")


def chain(seed, lines):
    """The same lines, by another way: so many steps of x * a + b at once are one such step with another a and b."""
    a, b, size = 1, 0, 1 << 31
    for _ in range(STEPS):
        a, b = a * 1103515245 % size, (b * 1103515245 + 12345) % size
    x, all_ = seed, []
    for line in range(1, lines + 1):
        x = (x * a + b) % size
        all_.append(f"{line} {x}")
    return all_


class Machine:
    def __init__(self, vx, id_, servers):
        self.vx, self.id, self.servers = vx, id_, {one.name: one for one in servers}

    def as_now(self, id_):
        """The same machine once it went on: another name of its own, and the rest as it was."""
        other = Machine(self.vx, id_, self.servers.values())
        other.cpus, other.seeds = self.cpus, self.seeds
        return other

    def do(self, *words, seconds=30):
        return self.vx.tried("machine", "exec", self.id, "--", *words, seconds=seconds)

    def begins(self, program, *words):
        out, end = self.do("python3", "-c", "import subprocess, sys; open('/program.py', 'w').write(sys.argv[1]); subprocess.Popen(['python3', '/program.py', *sys.argv[2:]], stdin=subprocess.DEVNULL, stdout=open('/said', 'w'), stderr=subprocess.STDOUT, start_new_session=True)", program, *words)
        if end:
            raise Stops(f"a program does not begin in the machine: {out.strip()[-300:]}")

    def computes(self, on):
        out, end = self.do("sh", "-c", f"kill -{'CONT' if on else 'STOP'} $(cat /var/tmp/chain.*.pid)")
        if end:
            raise Stops(f"the programs in the machine are not told to {'go on' if on else 'stand still'}: {out.strip()[-200:]}")

    def has_programs(self, home_cpus):
        """Begins them, each on a processor of its own that the home has not, where they stand still."""
        self.seeds = range(home_cpus, self.cpus)
        for seed in self.seeds:
            out, end = self.do("sh", "-c", f"taskset -c {seed} setsid perl -e '{CHAIN}' {seed} > /var/tmp/chain.{seed} 2>&1 < /dev/null & echo $! > /var/tmp/chain.{seed}.pid")
            if end:
                raise Stops(f"a program does not begin in the machine: {out.strip()[-200:]}")
        self.computes(False)

    def computed(self):
        """How many lines its programs have computed, and how many of those are wrong."""
        lines, wrong = 0, 0
        for seed in self.seeds:
            out, end = self.do("cat", f"/var/tmp/chain.{seed}", seconds=60)
            if end:
                raise Stops(f"what a program computed is not read out of the machine: {out.strip()[-200:]}")
            # The last one may be half written.
            found = out.split("\n")[:-1]
            lines += len(found)
            wrong += sum(one != two for one, two in zip(found, chain(seed, len(found))))
        return lines, wrong

    def has_some_away(self, home, seconds, is_over=lambda: False):
        """Has its programs compute, and says what `halves look` says on its home once processors are at a lender, or
        after so long what it says then."""
        self.computes(True)
        end = time.monotonic() + seconds
        while not (now := self.look(home).get("away", [])) and time.monotonic() < end and not is_over():
            time.sleep(0.1)
        return now

    def state(self):
        return self.vx.asked("machine", "get", self.id)

    def boot(self):
        return self.do("cat", "/proc/sys/kernel/random/boot_id", seconds=10)[0].strip()

    def answers(self, seconds, why):
        until(seconds, lambda: len(self.boot()) == 36, why, 1)
        return self

    def address(self):
        return next(one["address"] for one in self.state()["shape"]["devices"] if one["kind"] == "net")

    def home(self):
        return self.servers[self.state()["on"]]

    def lent(self):
        return {one["by"]: one["cpus"] for one in self.state().get("lent") or []}

    def look(self, home=None):
        out, _ = (home or self.home()).do(f"sudo halves look {self.id}", 15)
        return json.loads(out) if out.startswith("{") else {}

    def is_lent_by(self, server, seconds):
        """Has that server, and no other, lend it all that its home has not."""
        many, tries = self.cpus - self.home().cpus, []

        def is_it():
            if self.lent() != {server.name: many}:
                tries.append(self.vx.tried("machine", "lend", self.id, many, "--from", server.name)[0].strip()[-200:])
                return False
            return self.look().get("lenders", 0) == 1

        until(seconds, is_it, lambda: f"{server.name} does not lend to it: {self.lent()} {tries[-1:]}", 2)


def made(vx, servers, disk, network, name, cpus, memory, on, spreads):
    copy = vx.asked("disk", "copy", disk, "--name", f"disk-of-{name}")["id"]
    vx("disk", "wait", copy, seconds=120)
    spread = ["--env", "VIRTAX_SPREAD=1"] if spreads else []
    machine = Machine(vx, vx.asked("machine", "create", copy, "--name", name, "--cpus", cpus, "--memory", memory, "--on", on.name, "--net", f"eth0={network}", *spread, "--", "sleep", "infinity", seconds=120)["id"], servers)
    machine.cpus = cpus
    vx("machine", "wait", machine.id, "running", seconds=240)
    return machine.answers(240, f"the machine {name} does not answer")


class Client:
    def __init__(self, machine, address):
        self.machine, self.heard = machine, 0
        machine.begins(ASKS, address)

    def seen(self):
        """What the client has seen so far. One that is not read has not seen nothing: it is asked again, and that is said."""
        for _ in range(20):
            out, _ = self.machine.do("cat", "/seen")
            if out.startswith("{"):
                return json.loads(out)
            time.sleep(0.5)
        raise Stops(f"what the client saw is not read: {out.strip()[-200:]}")

    def goes_on(self, many, seconds, why, is_over=lambda: False):
        """Waits until so many more numbers are confirmed, or until something else is over."""
        began = self.seen()["confirmed"]
        return until(seconds, lambda: (now := self.seen()) and (now["ended"] is None and now["confirmed"] >= began + many or is_over()) and now, lambda: f"{why}: {self.says()}", 0.5)

    def says(self):
        now = self.seen()
        return f"{now['confirmed']} confirmed, {'open' if now['ended'] is None else 'ended: ' + now['ended']}"

    def begins_to_listen(self):
        """From here on the silences are of what comes now."""
        now = self.seen()
        self.heard = len(now["silences"])
        return now

    def is_ahead_by(self):
        """By how much the client's clock is ahead of this computer's. What is said is more by the time that it takes to ask, never less."""
        began = time.monotonic()
        out, end = self.machine.do("python3", "-c", "import time; print(time.monotonic())")
        if end:
            raise Stops(f"the client's clock is not read: {out.strip()[-200:]}")
        return float(out) - began

    def silence(self):
        return max(self.seen()["silences"][self.heard:], default=0)


def heard_after(seen, moment):
    """Whether a number was confirmed after that moment of the client's own clock, which it notes with each."""
    return seen["last_at"] > moment


def missing(machine, confirmed):
    """How many of the numbers that the client saw confirmed are not in the machine's file, each in its place."""
    out, end = machine.do("python3", "-c", "import sys; n = int(sys.argv[1]); f = open('/counted').read().split()[:n]; print(n - sum(int(a) == i for i, a in enumerate(f, 1)))", confirmed, seconds=60)
    if end or not out.strip().isdigit():
        raise Stops(f"the file is not read out of the machine: {out.strip()[-200:]}")
    return int(out)


def leader(vx):
    """The control node that leads the cluster, and so the server that it is on."""
    return vx.asked("node", "list").get("leader") or "no control node"


def at_the(away, lender):
    """What `halves look` said a moment before, and no more than that."""
    return f"A moment before, `halves look` said that processors {', '.join(map(str, away))} were at {lender.name}" if away else "A moment before, `halves look` said that all of its processors were at home"


class Kept:
    """`vx machine keep --hold`, on a server that is not the home."""

    says = "--hold"

    def __init__(self, vx, machine):
        self.vx, self.machine = vx, machine
        self.program = vx.on.start(vx.words("machine", "keep", machine.id, "--hold", "--once", "--json") + " 2>&1")

    def is_over(self):
        return self.program.poll() is not None

    def is_ready(self):
        return self.is_over() or any("kept-point" in (one.get("labels") or {}) and one.get("of") == self.machine.id and one.get("ready") for one in self.vx.asked("point", "list")["points"])

    def went_on(self, seconds):
        try:
            out, _ = self.program.communicate(timeout=seconds)
        except subprocess.TimeoutExpired:
            self.program.kill()
            raise Stops(f"`vx machine keep` did not have it go on within {seconds} s") from None
        last = (out.strip().splitlines() or [""])[-1]
        if self.program.returncode or not last.startswith("{"):
            raise Stops(f"`vx machine keep` ended with {self.program.returncode}: {out.strip()[-400:]}")
        self.now = self.machine.as_now(json.loads(last)["now"])
        return self.now

    def lets_go(self, seconds):
        """It has ended, as it was told to once the machine went on."""
        return self.now


class KeptByCluster:
    """`vx machine keep --hold --by-cluster`: the control node that leads keeps it, and no command of ours runs. The machine that
    it is after a loss has the same name and is kept as well."""

    says = "--hold --by-cluster"

    def __init__(self, vx, machine):
        self.vx, self.machine = vx, machine
        # It ends once another server follows the machine, or as the machine went on already, under another name of its own.
        out, end = vx.tried("machine", "keep", machine.id, "--hold", "--by-cluster", seconds=240)
        if end and not self.other():
            raise Stops(f"the cluster does not keep the machine: {out.strip()[-300:]}")

    def other(self):
        all_ = self.vx.tried("machine", "list", "--json")[0]
        if not all_.startswith("{"):
            # No control node leads for the moment.
            return None
        return next((one["id"] for one in json.loads(all_)["machines"] if one.get("name") == "counts" and one["id"] != self.machine.id), None)

    def is_over(self):
        return self.other() is not None

    def is_ready(self):
        return True

    def went_on(self, seconds):
        return self.machine.as_now(until(seconds, self.other, "the cluster did not have it go on", 0.2))

    def lets_go(self, seconds):
        """The machine that it is now, kept no more: so it stays this one while it is looked at. Only once the client heard from
        it again, as it is the cluster's keeper that lets its answers out."""
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            now = self.other()
            if not now or self.vx.tried("machine", "keep", now, "--let-go")[1]:
                time.sleep(0.5)
                continue
            # The control node that kept it takes the rest off. If the lead went to another one just then, that one never had it: it is told anew.
            for _ in range(30):
                if not any(label.startswith("kept-held") for label in self.machine.as_now(now).state().get("labels") or {}):
                    return self.machine.as_now(now)
                time.sleep(0.5)
            self.vx.tried("machine", "keep", now, "--hold", "--by-cluster", seconds=240)
        raise Stops(f"the cluster keeps it still (waited {seconds} s)")


def keeps(vx, machine):
    by_cluster = "--by-cluster" in vx.tried("machine", "keep", "--help")[0]
    return (KeptByCluster if by_cluster else Kept)(vx, machine)


def is_back(server, vx, seconds):
    """The power is back, its Linux is up, and the cluster knows both of its nodes again."""
    server.begins()
    until(seconds, server.is_up, f"{server.name} does not come up again", 2)
    until(seconds, lambda: vx.tried("machine", "list")[1] == 0 and server.do("systemctl is-active virtax-control virtax-worker")[1] == 0, f"{server.name} does not work again", 2)
