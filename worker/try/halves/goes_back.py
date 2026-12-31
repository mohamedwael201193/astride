"""What a machine loses with its home when points of it are taken: `measure goes-back`.

Nothing is lost with a server that lends. With the home all is, and `measure home` says so.
But a point of virtax is all of a machine at one instant, on however many servers it is, and
it lies in the pool, which outlives the server. So points are taken of a machine that
computes, one after another, and when the cluster says that its home is dead, the machine
goes on from the last of them with another home: with the same kernel, the same programs in
the middle of what they did, and the disk as it was then. What was computed since that point
is computed again. What was sent to the world since is not taken back, and connections end:
this is for computations.

Each program works out one long chain of numbers and appends one in so many to a file. Every
line has to be the one that arithmetic says without going through the steps, which this server's own run of the same
program is held against first."""

import json
import os
import random
import threading
import time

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


class Points:
    """Points of a machine, one after another: the newest that is ready is known, and the one before it is kept until then."""

    def __init__(self, machine, every):
        self.machine, self.every, self.ready, self.took, self.failed, self.over = machine, every, [], [], 0, False
        self.thread = threading.Thread(target=self.takes, daemon=True)
        self.thread.start()

    def takes(self):
        while not self.over:
            began = time.time()
            out, code = tried("machine", "capture", self.machine.id, "--name", f"back-{self.machine.id[-6:]}", "--json")
            if code == 0:
                point = json.loads(out)["id"]
                _, code = tried("point", "wait", point, seconds=240)
                if code == 0 and not self.over:
                    self.ready.append((began, point))
                    self.took.append(time.time() - began)
                    for _, old in self.ready[:-2]:
                        tried("point", "remove", old)
                    self.ready = self.ready[-2:]
            self.failed += code != 0
            while not self.over and time.time() < began + self.every:
                time.sleep(0.2)

    def ends(self):
        self.over = True
        self.thread.join(1)


def far(machine):
    """How many lines each program has written, as the machine's own files say."""
    out, code = machine.do("sh", "-c", "wc -l /var/tmp/chain.* | grep chain", seconds=5)
    return [int(line.split()[0]) for line in out.splitlines()] if code == 0 else None


def taken_over(machine, points):
    """The machine from its newest point, on whichever server has room. The one that was is told to stop, so that its
    server, should it come back, does not start it."""
    asked_at, point = points.ready[-1]
    tried("machine", "stop", machine.id, "--force", seconds=20)
    frozen = next(one["disk"] for one in asked("point", "get", point)["disks"] if one["name"] == "boot")
    copy = asked("disk", "copy", frozen, "--name", f"measure-{random.randrange(1 << 30)}")["id"]
    vx("disk", "wait", copy)
    other = Machine.__new__(Machine)
    other.processors, other.disk = machine.processors, copy
    other.id = json.loads(vx("machine", "create", copy, "--point", point, "--name", "went-back", "--net", f"eth0={named('network', os.environ['NETWORK'])}", "--json", seconds=120))["id"]
    return other, asked_at


def once(say, every, number, given, reference):
    _, home, *_ = every
    # With two servers in all, the other one has to have room for all of it when the home is gone.
    pair = len(every) == 2
    machine = Machine(home.cpus * (1 if pair else len(every) - 1), given.memory, on=home, name=f"goes-back-{number}")
    other, points = None, None
    try:
        if pair:
            vx("machine", "lend", machine.id, home.cpus // 2)
        until(120, lambda: looks(home, machine).get("lenders", 0) >= 1, "nobody lends to it", 0.3)
        boot, began = machine.boot(), time.time()
        for seed in range(1, machine.processors + 1):
            machine.do("sh", "-c", f"setsid perl -e '{CHAIN}' {seed} {LINES} {STEPS} > /var/tmp/chain.{seed} 2>&1 < /dev/null &")
        points = Points(machine, given.each_s)
        until(240, lambda: points.ready, "no point of it is ready")
        time.sleep(random.uniform(1, given.each_s))
        was, at = far(machine), time.time()
        if given.cut:
            home.do(AWAY, 20)
            at = time.time()
        cut(home, given, GONE)
        since = lambda: time.time() - at
        until(180, lambda: next((one["health"] for one in asked("node", "list")["members"] if one["name"] == home.name), "") == "dead", "the cluster does not say that the home is dead", 0.5)
        dead = since()
        points.ends()
        other, asked_at = taken_over(machine, points)
        other.up(120)
        runs = since()
        now, same = far(other), other.boot() == boot
        if not pair:
            until(120, lambda: len(other.lent()) >= 1, "nobody lends to it again", 0.5)
        until(1200, lambda: (far(other) or [0]) and min(far(other) or [0]) == LINES, "the programs do not come to their end", 2)
        took = time.time() - began
        lines = {seed: other.do("cat", f"/var/tmp/chain.{seed}", seconds=60)[0].splitlines() for seed in range(1, machine.processors + 1)}
        wrong = sum(one != two for seed, all_ in lines.items() for one, two in zip(all_, reference[seed])) + sum(abs(len(all_) - LINES) for all_ in lines.values())
        numbers = {"dead": dead, "runs": runs, "back": at - asked_at, "same": same, "wrong": wrong, "point": max(points.took), "took": took}
        say(f"  {number}: {home.name} is gone for good, with the machine's memory, disks and {home.cpus} of its {machine.processors} processors; its programs had written {was} lines. The last point was asked for {at - asked_at:.1f} s before. "
            f"The cluster said so after {dead:.1f} s, and {runs:.1f} s after the loss the machine answered on {other.state()['on']}, {'with the same boot of its kernel' if same else 'WITH ANOTHER BOOT'}, its programs at {now} lines. "
            f"They came to their end by themselves: {sum(map(len, lines.values()))} lines, {wrong} of them wrong. A point took {max(points.took):.1f} s at the longest until it was ready, {points.failed} failed")
        return numbers
    finally:
        if points:
            points.ends()
        if other:
            other.__exit__()
        run([*SSH, "-O", "exit", home.at])
        until(240, lambda: run([*SSH, home.at, "true"], 8)[1] == 0, f"{home.name} does not come back", 2)
        home.do(BACK, 60)
        is_back(home, given.after)
        machine.__exit__()
        for one in asked("point", "list")["points"]:
            if (one.get("name") or "").startswith("back-"):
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
    all_ = [once(say, every, number, given, reference) for number in range(1, (given.times or 10) + 1)]
    good = all(one["same"] and not one["wrong"] for one in all_)
    middle = lambda what: sorted(one[what] for one in all_)[len(all_) // 2]
    say.ends(homes_lost=len(all_), went_on_from_a_point=sum(one["same"] for one in all_), lines_wrong=sum(one["wrong"] for one in all_), a_point_every_s=f"{given.each_s:g}",
             went_back_s_middle=f"{middle('back'):.1f}", went_back_s_most=f"{max(one['back'] for one in all_):.1f}", said_dead_after_s=f"{middle('dead'):.1f}", ran_again_after_s_middle=f"{middle('runs'):.1f}", ran_again_after_s_most=f"{max(one['runs'] for one in all_):.1f}")
    return good
