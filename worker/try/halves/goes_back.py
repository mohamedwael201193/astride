"""What a machine loses with its home when points of it are taken: `measure goes-back`.

Nothing is lost with a server that lends. With the home all is, and `measure home` says so.
But a point of virtax is all of a machine at one instant, on however many servers it is, and
it lies in the pool, which outlives the server. `vx machine keep` takes points of a machine
that computes, one after another, and once the cluster says that its home is dead it has the
machine go on from the last of them with another home, and nobody does anything for it: with the same kernel, the same programs in
the middle of what they did, and the disk as it was then. What was computed since that point
is computed again. What was sent to the world since is not taken back, and connections end:
this is for computations.

Each program works out one long chain of numbers and appends one in so many to a file. Every
line has to be the one that arithmetic says without going through the steps, which this server's own run of the same
program is held against first."""

import json
import os
import random
import subprocess
import time

import known
from killed import is_back
from replaced import looks
from servers import SSH, Machine, Stops, asked, cut, named, run, tried, until, vx

# A line for each tenth of a second or so: a program that enters the kernel all the time stays at home.
LINES, STEPS = 3000, 2000000
CHAIN = ("$| = 1; use integer; my ($seed, $lines, $steps) = @ARGV; my $x = $seed; "
         "for my $line (1 .. $lines) { for (1 .. $steps) { $x = ($x * 1103515245 + 12345) & 0x7fffffff } print \"$line $x\\n\" }")
# Its virtax does not come back with the server: to the cluster it is as one without power for good. That is written
# down before the reset, and with it whatever its disk had to write; nothing of that disk is used after.
AWAY = "sudo systemctl disable virtax-worker virtax-storage; sudo sync -f /etc"
GONE = AWAY + "; sudo sh -c 'echo 1 > /proc/sys/kernel/sysrq; echo b > /proc/sysrq-trigger'"
BACK = "sudo systemctl enable --now virtax-storage virtax-worker"


def chain(seed, lines):
    """The lines of one program: so many steps of x * a + b at once are one such step with another a and b."""
    a, b, size = 1, 0, 1 << 31
    for _ in range(STEPS):
        a, b = a * 1103515245 % size, (b * 1103515245 + 12345) % size
    x, all_ = seed, []
    for line in range(1, lines + 1):
        x = (x * a + b) % size
        all_.append(f"{line} {x}")
    return all_


class Chains:
    """Our own programs, one on each processor, and every line that they write."""

    def __init__(self, reference):
        self.reference = reference

    def begin(self, machine):
        for seed in range(1, machine.processors + 1):
            machine.do("sh", "-c", f"setsid perl -e '{CHAIN}' {seed} {LINES} {STEPS} > /var/tmp/chain.{seed} 2>&1 < /dev/null &")

    def is_over(self, machine):
        return min(far(machine) or [0]) == LINES

    def so_far(self, machine):
        return f"its programs {{}} {far(machine)} lines"

    def ends(self, machine):
        lines = {seed: machine.do("cat", f"/var/tmp/chain.{seed}", seconds=60)[0].splitlines() for seed in range(1, machine.processors + 1)}
        wrong = sum(one != two for seed, all_ in lines.items() for one, two in zip(all_, self.reference[seed])) + sum(abs(len(all_) - LINES) for all_ in lines.values())
        return wrong, f"They came to their end by themselves: {sum(map(len, lines.values()))} lines, {wrong} of them wrong."


class Primes:
    """Debian's primesieve, which nobody here wrote, and the number that everybody can look up."""

    def begin(self, machine):
        machine.do("sh", "-c", f"rm -f /var/tmp/primes; setsid sh -c 'primesieve {known.BELOW} --count --quiet --threads={machine.processors} > /var/tmp/primes 2>&1; echo ended >> /var/tmp/primes; sync' > /dev/null 2>&1 < /dev/null &")

    def is_over(self, machine):
        return "ended" in machine.do("cat", "/var/tmp/primes", seconds=5)[0]

    def so_far(self, machine):
        out, code = machine.do("pgrep", "-c", "primesieve", seconds=5)
        return f"primesieve {{}} {'counting' if code == 0 and out.strip() != '0' else 'NOT THERE'}"

    def ends(self, machine):
        found = known.said(machine.do("cat", "/var/tmp/primes")[0].replace("ended", ""))
        return int(found != known.RIGHT), f"primesieve came to its end by itself and said {found if found is None else format(found, ',')}: {'right' if found == known.RIGHT else 'WRONG'}."


class Kept:
    """`vx machine keep`, as whoever has such a machine would run it: it takes the points, sees that the home is dead and
    has the machine go on. Nothing of that is done here."""

    def __init__(self, machine, every):
        self.machine = machine
        self.began = time.time()
        self.program = subprocess.Popen(["vx", "machine", "keep", machine.id, "--every", str(round(every)), "--once", "--json"], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)

    def ready(self):
        """Whether there is a point that it could go on from."""
        return any(one.get("name") == "kept" and one.get("of") == self.machine.id and one.get("ready") for one in asked("point", "list")["points"])

    def went_on(self, seconds):
        """What it says of the machine that went on, and when the point was taken."""
        try:
            out, said = self.program.communicate(timeout=seconds)
        except subprocess.TimeoutExpired:
            self.program.kill()
            raise Stops(f"`vx machine keep` did not have it go on within {seconds} s: {self.program.communicate()[1][-400:]}") from None
        now = time.time()
        if self.program.returncode or not out.strip():
            raise Stops(f"`vx machine keep` ended with {self.program.returncode}: {said[-400:]}")
        went = json.loads(out.strip().splitlines()[-1])
        return went, now - went["point_age_s"]

    def ends(self):
        if self.program.poll() is None:
            self.program.kill()
        self.program.wait()


def far(machine):
    """How many lines each program has written, as the machine's own files say."""
    out, code = machine.do("sh", "-c", "wc -l /var/tmp/chain.* | grep chain", seconds=5)
    return [int(line.split()[0]) for line in out.splitlines()] if code == 0 else None


def as_it_is(machine, went):
    """The machine that went on, as this looks at machines."""
    other = Machine.__new__(Machine)
    other.processors, other.id = machine.processors, went["now"]
    other.disk = next(one["disk"] for one in asked("machine", "get", went["now"])["shape"]["devices"] if one["name"] == "boot")
    return other


def once(say, every, number, given, programs):
    _, home, *_ = every
    # With two servers in all, the other one has to have room for all of it when the home is gone.
    pair = len(every) == 2
    machine = Machine(home.cpus * (1 if pair else len(every) - 1), given.memory, on=home, name=f"goes-back-{number}", disk=named("disk", os.environ.get("PROGRAMS_DISK", "programs")) if given.primes else None)
    other, kept = None, None
    try:
        if pair:
            vx("machine", "lend", machine.id, home.cpus // 2)
        until(120, lambda: looks(home, machine).get("lenders", 0) >= 1, "nobody lends to it", 0.3)
        boot, began = machine.boot(), time.time()
        programs.begin(machine)
        kept = Kept(machine, given.each_s)
        until(240, kept.ready, "no point of it is ready", 0.5)
        time.sleep(random.uniform(1, given.each_s))
        if given.primes and programs.is_over(machine):
            raise Stops("the programs came to their end before the loss")
        was, at = programs.so_far(machine).format("had written" if not given.primes else "was"), time.time()
        if given.cut:
            home.do(AWAY, 20)
        cut(home, given, GONE)
        if given.cut:
            # Whoever takes the power needs some seconds for it: the server is lost once it is silent.
            at = time.time()
        since = lambda: time.time() - at
        until(180, lambda: next((one["health"] for one in asked("node", "list")["members"] if one["name"] == home.name), "") == "dead", "the cluster does not say that the home is dead", 0.5)
        dead = since()
        went, taken_at = kept.went_on(180)
        other = as_it_is(machine, went)
        other.up(120)
        runs = since()
        now, same = programs.so_far(other).format("at" if not given.primes else "is"), other.boot() == boot
        if not pair:
            until(120, lambda: len(other.lent()) >= 1, "nobody lends to it again", 0.5)
        until(1200, lambda: programs.is_over(other), "the programs do not come to their end", 2)
        took = time.time() - began
        wrong, end = programs.ends(other)
        numbers = {"dead": dead, "runs": runs, "back": at - taken_at, "same": same, "wrong": wrong, "took": took}
        say(f"  {number}: {home.name} is gone for good, with the machine's memory, disks and {home.cpus} of its {machine.processors} processors, {at - began:.1f} s after they began; {was}. The last point was asked for {at - taken_at:.1f} s before. "
            f"The cluster said so after {dead:.1f} s, and {runs:.1f} s after the loss the machine answered on {other.state()['on']}, {'with the same boot of its kernel' if same else 'WITH ANOTHER BOOT'}, {now}. "
            f"{end} {took:.1f} s in all.")
        return numbers
    finally:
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


def goes_back(given, say, every):
    if len(every) < 4 and len(every) != 2:
        raise Stops("it takes two servers, or four: this one, which looks on, a home, and others that still have room for all of the machine when that is gone")
    say(__doc__.split("\n\n", 1)[1].strip())
    most = every[0].cpus * (1 if len(every) == 2 else len(every) - 1)
    reference = {seed: chain(seed, LINES) for seed in range(1, most + 1)}
    run_here = {seed: run(["perl", "-e", CHAIN, str(seed), "50", str(STEPS)], 300, check=True)[0].splitlines() for seed in reference}
    if any(lines != reference[seed][:50] for seed, lines in run_here.items()):
        raise Stops("this server's own run of the programs says other lines than arithmetic does")
    say(f"\nA point every {given.each_s:g} s.")
    programs = Primes() if given.primes else Chains(reference)
    all_ = [once(say, every, number, given, programs) for number in range(1, (given.times or 10) + 1)]
    good = all(one["same"] and not one["wrong"] for one in all_)
    middle = lambda what: sorted(one[what] for one in all_)[len(all_) // 2]
    say.ends(homes_lost=len(all_), went_on_from_a_point=sum(one["same"] for one in all_), lines_wrong=sum(one["wrong"] for one in all_), a_point_every_s=f"{given.each_s:g}",
             went_back_s_middle=f"{middle('back'):.1f}", went_back_s_most=f"{max(one['back'] for one in all_):.1f}", said_dead_after_s=f"{middle('dead'):.1f}", ran_again_after_s_middle=f"{middle('runs'):.1f}", ran_again_after_s_most=f"{max(one['runs'] for one in all_):.1f}",
             in_all_s_middle=f"{middle('took'):.1f}", in_all_s_most=f"{max(one['took'] for one in all_):.1f}", programs="primesieve" if given.primes else "ours")
    return good
