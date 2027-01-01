"""measure memory --lose N: a machine with more memory than any server, whose home has on its disk what the
others hold of it, is filled and read back, and one of them is reset in the middle of that. Each time with a
new machine, as one that has lost a server takes no other in its place for as long as it runs."""

import json
import os
import random
import re
import time

import killed
from servers import Looks, Machine, Stops, built, cut, faults, run, said_by_vmm, until, vmm_of, vx

MIB, GIB = 1 << 20, 1 << 30
RESETS = "sudo sh -c 'echo 1 > /proc/sys/kernel/sysrq; echo b > /proc/sysrq-trigger'"
PHASE = re.compile(r"round (\d+), (.+?): ([\d.]+) GiB/s, wrong (\d+)(?:, the longest MiB took ([\d.]+) s)?")
ALL_READ = "each reads the next one's"


def has_away():
    """What this server's host module has: in memory, in the file, and the room left there."""
    out, code = run(["sudo", os.environ.get("LOOK", "virtax-module-look"), "held"])
    try:
        return json.loads(out)
    except ValueError as error:
        raise Stops(f"the host module does not say what it holds ({code}): {out.strip()}") from error


def has_disk():
    held = has_away()
    return held["put_away"] + held["room"] > 0


class Phase:
    def __init__(self, ended, began, line):
        found = PHASE.search(line)
        self.ended, self.began, self.line = ended, began, line
        self.round, self.what, self.speed = int(found[1]), found[2], float(found[3])
        self.wrong, self.longest = int(found[4]), float(found[5] or 0)

    @property
    def took(self):
        return self.ended - self.began


def phases(lines, began):
    """What `large` said, each part with when it began: as the one before it ended."""
    found = []
    for at, line in lines:
        if PHASE.search(line):
            found.append(Phase(at, found[-1].ended if found else began, line))
    return found


def moment(draw, number, calm, began):
    """How long after the beginning a server is lost: in the middle of the first filling, or while that is checked, by turns."""
    writes = calm[0].ended - began
    reads = next(one for one in calm if one.what == ALL_READ).ended - began
    return draw.uniform(0.1, 0.9) * writes if number % 2 else writes + draw.uniform(0.05, 0.9) * (reads - writes)


def reads_all(found, lost_at):
    """The first time that all of it was read from its beginning to its end after the loss."""
    return next((one for one in found if one.what == ALL_READ and one.began >= lost_at), None)


class Run:
    """One machine, filled and read back, without a loss or with one."""

    def __init__(self, given, say, every, size, fill, draw):
        self.given, self.say, self.every, self.size, self.fill, self.draw = given, say, every, size, fill, draw
        self.others = [one for one in every if not one.is_here]
        self.most = every[0].cpus * len(every)

    def fills(self, machine, after=None):
        """With `after` a server is lost so many seconds after it began. Whether all was as it should be."""
        machine.spread(len(self.others), 90)
        boot, bad = machine.boot(), []
        pid, _ = vmm_of(machine)
        log = run(["sudo", "readlink", f"/proc/{pid}/fd/1"])[0].strip()
        begins = int(run(["sudo", "stat", "-c", "%s", log])[0])
        seconds = self.given.each * 60
        echo = killed.answers(machine, next(killed.PORTS), 0, seconds)
        looks = Looks(machine, seconds, 100)
        until(10, lambda: looks.all, "its vmm says nothing of its halves")
        self.victim, self.at, self.away = None, None, 0
        self.began = time.time()
        load = killed.Lines(machine.start("/large", self.fill, self.most, self.given.times))
        if after is not None:
            time.sleep(max(0, self.began + after - time.time()))
            self.victim = self.draw.choice(self.others)
            last = looks.last
            ends = [one["ends"] for one in last.get("if_lost", ()) if "ends" in one]
            if ends or len(last.get("if_lost", ())) != len(self.others):
                bad.append(f"its home foretells that it ends: {ends or last}")
            self.away = has_away()["put_away"]
            if load.process.poll() is not None:
                bad.append("the program was over before anything was lost")
            self.at = cut(self.victim, self.given, RESETS)
        most = self.away
        while load.thread.is_alive() and time.time() < self.began + seconds:
            load.thread.join(2)
            most = max(most, has_away()["put_away"])
            if looks.over and machine.state()["phase"] != "running":
                break
        self.most_away = most
        ended = time.time()
        load.ends(1)
        looks.ends()
        self.found = phases(load.lines, self.began)
        out = "\n".join(line for _, line in load.lines)
        last = re.search(r"WRONG (\d+)", out)
        self.wrong = int(last[1]) if last else None
        if self.wrong is None:
            bad.append(f"the program came to no end: the machine is {machine.state()['phase']}, {machine.why()}")
        elif self.wrong:
            bad.append(f"{self.wrong} words are wrong")
        self.silence = echo.silence((self.at or self.began) - 0.1, ended)
        echo.ends()
        said = [line for line in said_by_vmm(log, begins) if "WARN" in line or "ERROR" in line]
        goes_on = next((line for line in said if "go on here" in line), "")
        took = re.search(r"took=([\d.]+)(ms|µs|us|s)\b", goes_on)
        self.seen_to = float(took[1]) * {"s": 1, "ms": 1e-3}.get(took[2], 1e-6) if took else None
        if self.wrong is not None:
            if machine.boot() != boot:
                bad.append("the machine was started again")
            for line in faults(machine.do("dmesg", seconds=60)[0].splitlines()):
                bad.append(f"the machine's kernel: {line}")
        if after is not None and not goes_on:
            bad.append("its home does not say that it goes on without a server")
        self.tells(said)
        for one in bad:
            self.say(f"    NOT AS IT SHOULD BE: {one}")
        return not bad

    def tells(self, said):
        at = self.at and self.at - self.began
        lost = False
        for one in self.found:
            if self.at and not lost and one.ended > self.at:
                lost = True
                self.say(f"  {at:6.1f} s  {self.victim.name} IS RESET, with {self.away / MIB:.0f} MiB on the disk of the machine's home")
            self.say(f"  {one.ended - self.began:6.1f} s  {one.line}")
        for line in said[-4:]:
            self.say(f"    the vmm at home: {line[:400]}")


def loses(given, say, every, size, fill):
    seed = given.seed if given.seed is not None else random.randrange(1 << 32)
    draw, largest = random.Random(seed), max(one.memory for one in every)
    if not has_disk():
        raise Stops("this server puts no memory away: give it `put_away` in its configuration, or a machine larger than it ends with each server that it loses")
    most = every[0].cpus * len(every)
    say(f"A machine with {size} MiB, and no server has more than {largest // MIB}. What its home has no room for of what the others hold is on its home's disk, where the host")
    say(f"module puts memory away. A thread on each of its {most} processors fills its part of {fill} MiB, reads it back, and reads that of the next, {given.times} rounds of it. In each of")
    say(f"{given.lose} runs another server is reset, drawn by lot, in the middle of the first filling and while that is read, by turns. The lots are those of seed {seed}. Each run has a")
    say("new machine. Beside the threads a program on the first processor answers a connection from outside ten times a second: its longest silence is how long the machine")
    say("stood still. And each thread says how long its slowest MiB took. The control is the same program that leaves one word out in each part, which has to be found.\n")
    runs, good, found = [], True, None
    memory = f"{size}M"
    files = built("large", "lives")
    with Machine(most, memory, files=files) as machine:
        machine.spread(len(every) - 1, 90)
        record = machine.state()
        say(f"as the cluster has it: {json.dumps(record['lent'])}, kept at home at the most {json.dumps(record.get('kept'))}")
        if not record.get("kept"):
            raise Stops("its home has room for all of it: this shows nothing")
        out, _ = machine.do("/large", 256, most, 1, "wrong", seconds=120)
        found = re.search(r"WRONG ([1-9]\d*)", out)
        say(f"control: {'found' if found else 'NOT FOUND'}: {out.strip().splitlines()[-1] if out.strip() else 'it said nothing'}\n")
        calm = Run(given, say, every, size, fill, draw)
        say("with no loss:")
        good &= calm.fills(machine)
        say(f"    the longest silence of the connection was {calm.silence:.2f} s; at the most {calm.most_away / MIB:.0f} MiB were on the disk\n")
        if not any(one.what == ALL_READ for one in calm.found):
            raise Stops("it is not filled and read even with no loss")
    for number in range(1, given.lose + 1):
        one = Run(given, say, every, size, fill, draw)
        with Machine(most, memory, files=files) as machine:
            after = moment(draw, number, calm.found, calm.began)
            say(f"run {number}:")
            one.good = one.fills(machine, after)
        good &= one.good
        again = reads_all(one.found, one.at)
        one.read_back = again.took if again else None
        slowest = max((phase.longest for phase in one.found if phase.ended > one.at), default=0)
        say(f"    {one.victim.name} was reset {one.at - one.began:.1f} s after the beginning. " + (f"Home had seen to it in {one.seen_to:.2f} s. " if one.seen_to is not None else "")
            + f"The machine's connection was silent for {one.silence:.2f} s at the longest, and the slowest MiB of any thread took {slowest:.2f} s. "
            + (f"The next time that all {fill} MiB were read took {one.read_back:.0f} s" if again else "All of it was not read again from the beginning")
            + f"; {one.wrong if one.wrong is not None else 'NO ANSWER, how many'} words wrong; at the most {one.most_away / MIB:.0f} MiB on the disk\n")
        runs.append(one)
        killed.is_back(one.victim, given.after)
    first = reads_all(calm.found, calm.began)
    back = [one.read_back for one in runs if one.read_back is not None]
    say.ends(machine_mib=size, largest_server_mib=largest // MIB, filled_mib=fill, rounds=given.times, losses=len(runs), went_on=sum(one.wrong is not None for one in runs),
             wrong=sum(one.wrong or 0 for one in runs) if all(one.wrong is not None for one in runs) else "NO ANSWER", longest_silence_s=f"{max((one.silence for one in runs), default=0):.2f}",
             longest_silence_with_no_loss_s=f"{calm.silence:.2f}", longest_seen_to_s=f"{max((one.seen_to or 0 for one in runs), default=0):.2f}",
             read_back_s=f"{max(back):.0f}" if back else "NOT READ", read_with_no_loss_s=f"{first.took:.0f}", most_on_the_disk_mib=f"{max(one.most_away for one in [calm, *runs]) / MIB:.0f}",
             not_as_they_should_be=sum(not one.good for one in runs), control="found" if found else "NOT FOUND", servers=len(every))
    return good and bool(found)
