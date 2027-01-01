"""The servers of a cluster and a machine on them, for `measure`: what is asked
of either, and the file that says what came of it."""

import json
import os
import random
import re
import shlex
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
SSH = ["ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=5", "-o", "ServerAliveInterval=2", "-o", "ServerAliveCountMax=2",
       "-o", "ControlMaster=auto", "-o", "ControlPath=/tmp/measure-%C", "-o", "ControlPersist=120"]


class Stops(Exception):
    """What was to be measured cannot be, and why."""


def run(words, seconds=60, check=False, text=None):
    """What a command prints, and its end; none when it takes too long."""
    try:
        ran = subprocess.run(words, input=text, stdin=subprocess.DEVNULL if text is None else None, capture_output=True, text=True, errors="replace", timeout=seconds)
    except subprocess.TimeoutExpired as late:
        if check:
            raise Stops(f"{shlex.join(map(str, words[:6]))}: no end within {seconds} s") from late
        return (late.stdout or b"").decode(errors="replace") if isinstance(late.stdout, bytes) else late.stdout or "", None
    if check and ran.returncode:
        raise Stops(f"{shlex.join(map(str, words[:6]))}: {ran.stderr.strip() or ran.stdout.strip()}")
    return ran.stdout, ran.returncode


def vx(*words, seconds=60, check=True):
    return run(["vx", *map(str, words)], seconds, check)[0]


def asked(*words, **more):
    return json.loads(vx(*words, "--json", **more))


def tried(*words, seconds=120):
    """What vx says and its end, a refusal too."""
    try:
        ran = subprocess.run(["vx", *map(str, words)], stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=seconds)
    except subprocess.TimeoutExpired:
        return f"no end within {seconds} s", None
    return (ran.stdout + ran.stderr).strip(), ran.returncode


def begins(machine, say, seconds=30):
    """Starts a machine that was stopped. The one before it may still have its place
    for a moment after its stop has come back, and is then waited for: that is said."""
    end = time.time() + seconds
    refused = 0
    while True:
        out, code = tried("machine", "start", machine)
        if code == 0:
            break
        if "no worker has room" not in out or time.time() > end:
            raise Stops(f"vx machine start {machine}: {out}")
        refused += 1
        time.sleep(0.5)
    if refused:
        say(f"  (a machine was refused {refused} times, as the one before it still had its place, and was then begun)")


def until(seconds, what, otherwise=None, every=0.1):
    """Whether it came to be; or why not, for what cannot go on without."""
    end = time.time() + seconds
    while time.time() < end:
        if what():
            return True
        time.sleep(every)
    if otherwise:
        raise Stops(otherwise)
    return False


class Result:
    """What is said goes to whoever runs this and into a file. The file has its
    name only once all of it is there: one that was broken off is kept beside
    it, as .unfinished, with why."""

    def __init__(self, path):
        self.path, self.part = path, path.with_name(path.name + ".unfinished")
        path.parent.mkdir(parents=True, exist_ok=True)
        self.file = self.part.open("w", newline="\n")

    def __call__(self, text=""):
        print(text, flush=True)
        self.file.write(text + "\n")
        self.file.flush()

    def ends(self, **numbers):
        """The last line, which `told` reads: every number with its name."""
        self("In numbers: " + "; ".join(f"{name.replace('_', ' ')}: {number}" for name, number in numbers.items()))
        self.file.close()
        self.part.replace(self.path)

    def breaks(self, why):
        self(f"BROKEN OFF: {why}")
        self.file.close()


def cut(server, given, order):
    """The server is lost: by an order on it that has nothing written out first, or from outside, by a command of whoever can
    take its power. That one is given the server's address, and the server is silent when it comes back. When it was lost, by the
    clock here: at the last answer that came before the silence, which is a little too early."""
    by = getattr(given, "cut", None)
    heard = [time.time()]
    # One question each 20 ms, and no answer is waited for before the next one.
    asks = subprocess.Popen(["ping", "-n", "-i", "0.02", server.at], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
    def hears():
        for line in asks.stdout:
            if " time=" in line:
                heard[0] = time.time()
    threading.Thread(target=hears, daemon=True).start()
    try:
        if by:
            run([*by.split(), server.at], 60, check=True)
        else:
            # Nobody answers this one: it is not waited for.
            threading.Thread(target=server.do, args=(order, 5), daemon=True).start()
        until(60, lambda: time.time() - heard[0] > 0.5, f"{server.name} still answers after it was to be lost", 0.02)
    finally:
        asks.kill()
        asks.wait()
    return heard[0]


class Server:
    def __init__(self, member, is_here):
        self.name, self.at, self.cpus, self.memory, self.is_here = member["name"], member["at"], member["cpus"], member["memoryTotal"], is_here

    def words(self, command):
        return ["bash", "-c", command] if self.is_here else [*SSH, self.at, command]

    def do(self, command, seconds=30):
        return run(self.words(command), seconds)

    def start(self, command):
        return subprocess.Popen(self.words(command), stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, errors="replace")


def servers():
    """The workers of the cluster, this one first: a machine's home is where
    this runs."""
    here = run(["hostname", "-I"])[0].split()
    members = [one for one in asked("node", "list")["members"] if one["kind"] == "worker"]
    down = [one["name"] for one in members if one["health"] != "alive"]
    if down:
        # On fewer servers it would be another measurement.
        raise Stops(f"not every worker of the cluster is there: {', '.join(down)}")
    every = [Server(one, one["at"] in here) for one in members]
    if sum(one.is_here for one in every) != 1:
        raise Stops("this is run on a worker of the cluster, the one that is to be the machine's home")
    return sorted(every, key=lambda one: (not one.is_here, one.name))


# The most that a server may have to do before anything is measured on it, as
# the kernel says it of the last minute.
QUIET = 0.3


def quiet(every, stops, seconds=420):
    """Nothing else runs on the servers: the load of each, by its name. A
    machine that does nothing costs its servers something too."""
    running = [one for one in asked("machine", "list")["machines"] if one["phase"] not in ("stopped", "hibernated")]
    if running and not stops:
        raise Stops(f"other machines run here: {', '.join(one['name'] for one in running)}; stop them, or say --stop-others")
    for one in running:
        vx("machine", "stop", one["id"], "--force", "--wait")

    def loads():
        return {one.name: float((one.do("cut -d' ' -f1 /proc/loadavg")[0].strip() or "99")) for one in every}

    # A server without memory swaps its programs out of the cache, and is taken for dead before long.
    for one in every:
        free = int(one.do("awk '/MemAvailable/{print $2}' /proc/meminfo")[0].strip() or 0) / (1 << 20)
        if free < one.memory / (1 << 30) / 4:
            raise Stops(f"{one.name} has {free:.1f} GiB of memory left with no machine running: something was left behind there")
    now = loads()
    end = time.time() + seconds
    while max(now.values()) > QUIET:
        if time.time() > end:
            raise Stops(f"the servers have something else to do: their loads are {now}, and more than {QUIET} is no measurement")
        # What was measured last is in the load for some minutes.
        time.sleep(10)
        now = loads()
    return now


ASKS = """grep -m1 'model name' /proc/cpuinfo | cut -d: -f2; uname -r; sha256sum "$(command -v virtax-vmm)" | cut -c1-16
cat /sys/module/virtax_host/srcversion 2>/dev/null || echo ?; cat /sys/module/kvm_amd/parameters/avic 2>/dev/null || echo ?"""


def where(say, every, stops=False):
    """What it ran on, the head of every result."""
    loads = quiet(every, stops)
    say(f"# {time.strftime('%Y-%m-%d %H:%M:%S', time.gmtime())} UTC, on {len(every)} servers")
    found = []
    for one in every:
        out, _ = one.do(ASKS)
        model, kernel, vmm, module, avic = (out.splitlines() + ["?"] * 5)[:5]
        found.append((vmm, module))
        say(f"# {one.name}{', the home' if one.is_here else ''}: {one.cpus} processors of an{model}, {one.memory / (1 << 30):.1f} GiB, Linux {kernel}, AVIC {avic}, load before {loads[one.name]:.2f}")
    trips = []
    for at, one in enumerate(every):
        for other in every[at + 1:]:
            out, _ = one.do(f"ping -c 50 -i 0.02 -q {other.at}")
            trip = re.search(r"= [\d.]+/([\d.]+)/", out)
            trips.append(f"{one.name} {other.name} {trip[1] if trip else '?'}")
    say(f"# there and back, ms: {', '.join(trips)}")
    # Of the sources and not of a commit: it is the same in every commit that leaves them as they are.
    tree = os.environ.get("TREE") or run(["git", "-C", str(HERE), "rev-parse", "HEAD:worker/vmm"])[0].strip() or "NOT SAID"
    same = "on every server" if len(set(found)) == 1 else "NOT THE SAME ON EVERY SERVER: " + ", ".join(f"{vmm} {module}" for vmm, module in found)
    say(f"# worker/vmm is the git tree {tree}; virtax-vmm has the sha256 {found[0][0]}, the host module the srcversion {found[0][1]}, {same}")
    say("# no other machine of the cluster runs")
    say(f"# made by: worker/try/halves/measure {shlex.join(sys.argv[1:])}")
    say()


def left_behind(every):
    """The parts of machines that have ended, still in the host module of a
    server: how many, and how many bytes, by server."""
    left = {}
    for one in every:
        out, code = one.do(f"sudo {os.environ.get('LOOK', 'virtax-module-look')} regions")
        if code != 0:
            raise Stops(f"{one.name} does not say what its host module holds: is virtax-module-look there?")
        dead = [region for region in json.loads(out)["regions"] if region["own"].startswith("half-") and not region["taken"]]
        left[one.name] = (len(dead), sum(region["held"] for region in dead))
    return left


def named(kind, name):
    for one in asked(kind, "list")[f"{kind}s"]:
        if name in (one.get("name"), one.get("id")):
            return one["id"]
    raise Stops(f"no {kind} is named {name}")


def built(*names):
    """The small programs beside this one, for the inside of a machine."""
    made = Path(tempfile.mkdtemp(prefix="measure-"))
    for name in names:
        run(["cc", "-O2", "-static", "-pthread", "-o", str(made / name), str(HERE / f"{name}.c")], check=True)
    return [made / name for name in names]


def is_on(look, many):
    """Whether so many other servers have a part of the machine."""
    return bool(look.get("parted")) and look.get("lenders") == many


FORGETS = re.compile(r"\x1b\[[0-9;]*m")


class Looks:
    """What the machine's vmm says of its halves, again and again, from one
    program that runs as long: a new one for each look would take this server's
    processors away from the machine."""

    def __init__(self, machine, seconds, every_ms=100):
        self.all, self.over = [], False
        self.process = subprocess.Popen(["sudo", "halves", "look", machine.id, "--for", str(seconds), "--every", str(every_ms)], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        self.thread = threading.Thread(target=self.hears, daemon=True)
        self.thread.start()

    def hears(self):
        for line in self.process.stdout:
            if line.startswith("{"):
                self.all.append({"at": time.time(), **json.loads(line)})
        said = self.process.stderr.read()
        self.over = True
        if "unexpected argument" in said:
            self.all.append({"at": time.time(), "too_old": True})

    @property
    def last(self):
        return self.all[-1] if self.all else {}

    def ends(self):
        if self.process.poll() is None:
            # It runs as root under sudo, which passes this on to it.
            run(["sudo", "kill", str(self.process.pid)])
        self.thread.join(5)

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.ends()


class Machine:
    """A machine whose home is this worker, unless it is said to go on another."""

    def __init__(self, processors, memory="2G", on=None, more=(), disk=None, name=None, files=(), spreads=True, runs=("sleep", "infinity")):
        # Told to spread, its programs see all of its processors; if not, those of its home alone.
        self.processors, self.id, self.runs = processors, None, runs
        more = [*more, *(["--env", "VIRTAX_SPREAD=1"] if spreads else [])]
        source = disk or named("disk", os.environ["DISK"])
        self.disk = asked("disk", "copy", source, "--name", f"measure-{random.randrange(1 << 30)}")["id"]
        try:
            vx("disk", "wait", self.disk)
            on = [] if on is None else ["--on", on.name]
            self.id = self.made(name, processors, memory, on, more)
            self.up()
            self.put(*files)
            self.do("sync")
        except BaseException:
            self.__exit__()
            raise

    def made(self, name, processors, memory, on, more):
        words = ["machine", "create", self.disk, "--name", name or f"measured-{processors}", "--cpus", processors, "--memory", memory,
                 "--net", f"eth0={named('network', os.environ['NETWORK'])}", *on, *more, "--json", "--", *self.runs]
        # What the machine before had is free a moment after that is gone, and the cluster hears of it later still.
        end = time.time() + 60
        while True:
            try:
                return json.loads(vx(*words))["id"]
            except Stops as error:
                if '"exhausted"' not in str(error) or time.time() > end:
                    raise
            time.sleep(2)

    def up(self, seconds=60):
        vx("machine", "wait", self.id, "running", seconds=seconds)
        until(seconds, lambda: self.do("true", seconds=3)[1] == 0, "the machine does not answer")

    def __enter__(self):
        return self

    def __exit__(self, *_):
        if self.id:
            vx("machine", "stop", self.id, "--force", check=False)
            run(["vx", "machine", "wait", self.id, "stopped"], 30)
            vx("machine", "remove", self.id, check=False)
        until(20, lambda: run(["vx", "disk", "remove", self.disk])[1] == 0, every=0.5)

    def do(self, *words, seconds=30):
        return run(["vx", "machine", "exec", self.id, "--", *map(str, words)], seconds)

    def start(self, *words):
        return subprocess.Popen(["vx", "machine", "exec", self.id, "--", *map(str, words)], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)

    def put(self, *files):
        for file in files:
            to = f"/{Path(file).name}"
            with open(file, "rb") as bytes_:
                subprocess.run(["vx", "machine", "fs", "write", self.id, to], stdin=bytes_, stdout=subprocess.DEVNULL, check=True, timeout=60)
            self.do("chmod", "755", to)

    def look(self):
        out, _ = run(["sudo", "halves", "look", self.id], 10)
        return json.loads(out) if out.startswith("{") else {}

    def away(self):
        return self.look().get("away", [])

    def order(self, what, processors):
        """Sends processors over, or fetches them: what the vmm says after."""
        out, end = run(["sudo", "halves", what, self.id, *map(str, processors)], 40)
        return json.loads(out) if end == 0 else None

    def sees(self, seconds, what):
        """Waits until a look at its halves is such a one: whether it came."""
        end = time.time() + seconds
        while time.time() < end:
            with Looks(self, max(1, round(end - time.time()))) as looks:
                while not looks.over:
                    if looks.all and what(looks.last):
                        return True
                    if time.time() > end:
                        return False
                    time.sleep(0.05)
                if looks.last.get("too_old"):
                    raise Stops("the `halves` of this server does not look again and again: it is of an older build")
            # The machine is not there yet, or starts anew.
            time.sleep(0.5)
        return False

    def state(self):
        return asked("machine", "get", self.id)

    def lent(self):
        """The processors that each other server may run, by its name: the last
        ones the machine has, those of the first lender before the others."""
        lent = self.state().get("lent") or []
        at, each = self.processors - sum(one["cpus"] for one in lent), {}
        for one in lent:
            each[one["by"]] = list(range(at, at + one["cpus"]))
            at += one["cpus"]
        return each

    def spread(self, many, seconds=60):
        """Waits until so many other servers have a part of it."""
        if not self.sees(seconds, lambda look: is_on(look, many)):
            raise Stops(f"the machine is not on {many} other servers within {seconds} s: {self.state().get('waiting') or self.look()}")

    def sent(self, processors):
        """These processors are at the other servers, by order: from the first
        order on, one for no processor too, the vmm sends and fetches none itself."""
        self.order("send", [])
        for _ in range(20):
            here = sorted(set(processors) - set(self.away()))
            if not here:
                return
            self.order("send", here)
            time.sleep(0.5)
        raise Stops(f"processors {processors} do not all go: {self.away()} are away")

    def fetched(self):
        """All of them are at home, by order, and none goes by itself."""
        self.sent(sum(self.lent().values(), []))
        for _ in range(20):
            away = self.away()
            if not away:
                return
            self.order("fetch", away)
            time.sleep(0.2)
        raise Stops(f"processors {self.away()} do not come home")

    def why(self):
        """What the machine's record says of its end."""
        return (self.state().get("calledOff") or {}).get("why") or "NOT SAID WHY"

    def boot(self):
        return self.do("cat", "/proc/sys/kernel/random/boot_id", seconds=5)[0].strip()

    def address(self):
        return next(one["address"] for one in self.state()["shape"]["devices"] if one["kind"] == "net")

    def marks(self, text):
        """A line in the log of the machine's kernel, to read on from."""
        self.do("sh", "-c", f"echo 'measure: {text}' > /dev/kmsg")

    def kernel_says(self, since):
        """What the machine's kernel said since that line."""
        out, _ = self.do("dmesg", seconds=10)
        lines = out.splitlines()
        marks = [at for at, line in enumerate(lines) if f"measure: {since}" in line]
        return lines[marks[-1] + 1:] if marks else ["THE LOG DOES NOT GO BACK SO FAR"]


FAULT = re.compile(r"bug:|bad page|\bstall|lockup|corrupt|watchdog|oops|warning: cpu|ext4-fs error|i/o error|hung task|general protection|segfault|DOES NOT GO BACK", re.I)


def faults(lines):
    return [line for line in lines if FAULT.search(line)]


def vmm_of(machine):
    """The vmm that is the machine's home, and for each other server the ports
    at which it is spoken to there. A worker has other vmms too, so each is
    asked alone whether the machine is its own."""
    pid = None
    for one in run(["pgrep", "-x", "virtax-vmm"])[0].split():
        orders = re.search(r"--orders\0([^\0]+)", run(["sudo", "cat", f"/proc/{one}/cmdline"])[0])
        if not orders:
            continue
        with tempfile.TemporaryDirectory() as alone:
            os.symlink(orders[1], f"{alone}/one.sock")
            if run(["sudo", "halves", "--vmms", alone, "look", machine.id], 10)[1] == 0:
                pid = int(one)
                break
    if pid is None:
        raise Stops(f"no vmm here has the machine {machine.id}")
    ports = {}
    for line in run(["sudo", "ss", "-tnpH", "state", "established"])[0].splitlines():
        found = re.search(r"\S+:\d+\s+\[?(?:::ffff:)?([\d.]+)\]?:(\d+)\s+users:", line)
        if found and f"pid={pid}," in line:
            ports.setdefault(found[1], set()).add(int(found[2]))
    return pid, ports


def said_by_vmm(log, begins):
    """What the vmm at home wrote about halves from byte `begins` on."""
    out, _ = run(["sudo", "tail", "-c", f"+{begins + 1}", log])
    return [FORGETS.sub("", line) for line in out.splitlines() if "halves" in line]
