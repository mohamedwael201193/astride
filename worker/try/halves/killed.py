"""A server is lost while programs of a machine compute on it: `lost` kills the
vmm that has the machine's part there, `reset` resets the server.

What is known of the machine is known from outside it: which files it had
confirmed, what a connection to it got back and when, and which programs were
on the processors that the lost server ran."""

import random
import re
import socket
import subprocess
import threading
import time

from servers import SSH, Looks, Machine, Stops, built, faults, is_on, run, said_by_vmm, tried, until, vmm_of, vx

PORT = 7007
# How long the programs run in each try, how long the processors have to go
# over, and the span out of which the moment of the loss is drawn.
RUNS, GO_WITHIN, MOMENTS = 18, 8, (0.5, 6)
KINDS = {
    "compute": "each program computes on memory of its own",
    "mixed": "each program computes, and writes a file twenty times a second",
    "kernel": "each program writes and reads files and pipes all the time, and is in the kernel most of it",
}


class Lines:
    """What a program in the machine says, each line with when it came."""

    def __init__(self, process):
        self.process, self.lines = process, []
        self.thread = threading.Thread(target=self.hears, daemon=True)
        self.thread.start()

    def hears(self):
        for line in self.process.stdout:
            self.lines.append((time.time(), line.strip()))

    def ends(self, seconds):
        self.thread.join(seconds)
        if self.thread.is_alive():
            self.process.kill()
            self.thread.join(5)


class Echo:
    """A connection from this server into the machine: ten times a second a
    number goes in, and when it comes back is taken down."""

    def __init__(self, machine):
        self.back, self.broke, self.over, self.tunnel = [], None, False, None
        try:
            self.line = socket.create_connection((machine.address(), PORT), 3)
            self.how = "over the machine's net"
        except OSError:
            self.how = "through vx machine tunnel, for this server does not reach the machine's net"
            self.tunnel = subprocess.Popen(["vx", "machine", "tunnel", machine.id, str(PORT), "--listen", "127.0.0.1:17007"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            self.line = None
            until(5, self.reaches, "nothing reaches the machine from outside")
        self.line.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        self.line.settimeout(30)
        for what in (self.asks, self.hears):
            threading.Thread(target=what, daemon=True).start()

    def reaches(self):
        try:
            self.line = socket.create_connection(("127.0.0.1", 17007), 1)
        except OSError:
            return False
        return True

    def asks(self):
        number = 0
        while not self.over:
            number += 1
            try:
                self.line.sendall(b"%08d" % number)
            except OSError as error:
                self.broke = self.broke or (time.time(), str(error))
                return
            time.sleep(0.1)

    def hears(self):
        while not self.over:
            try:
                got = self.line.recv(4096)
            except OSError as error:
                got = None
                self.broke = self.broke or (time.time(), str(error))
            if not got:
                self.broke = self.broke or (time.time(), "it was closed")
                return
            self.back.append(time.time())

    def silence(self, since, to):
        """The longest time without an answer between the two."""
        at = [since, *(one for one in self.back if since < one < to), to]
        return max(after - before for before, after in zip(at, at[1:]))

    def ends(self):
        self.over = True
        self.line.close()
        if self.tunnel:
            self.tunnel.kill()


def prepared(machine):
    """The end of the connection inside, once in each life of the machine."""
    listens = Lines(machine.start("/lives", "echo", PORT, 0))
    until(10, lambda: listens.lines, "nothing listens inside the machine")


def reads_back(machine, directory, many):
    """Files, how many are missing and how many differ, read from the disk."""
    machine.do("sh", "-c", "echo 3 > /proc/sys/vm/drop_caches")
    out, _ = machine.do("/lives", "read", directory, many, seconds=90)
    found = re.search(r"(\d+) files read back, (\d+) missing, (\d+) differ", out)
    if not found:
        raise Stops(f"the files are not read back: {out.strip() or tried('machine', 'exec', machine.id, '--', 'true')}")
    return tuple(map(int, found.groups()))


def confirmed(files):
    return max((int(line) for _, line in files.lines if line.isdigit()), default=0)


def starts_again(machine):
    began = time.time()
    vx("machine", "start", machine.id)
    machine.up()
    prepared(machine)
    return time.time() - began


def pid_there(server, ports):
    """The vmm at the other end of the machine's connections to that server."""
    which = " or ".join(f"sport = :{port}" for port in ports)
    out, _ = server.do(f"sudo ss -tnpH state established '( {which} )'")
    pids = set(re.findall(r'"virtax-vmm",pid=(\d+)', out))
    if len(pids) != 1:
        raise Stops(f"{server.name} has {len(pids)} vmms at the machine's connections")
    return pids.pop()


def controls(say, machine, every):
    """Each way in which a loss would be seen is shown something to see."""
    say("Controls: each of these has to be found, or the tries below find nothing.")
    good = True
    echo = Echo(machine)
    say(f"  The connection from outside goes {echo.how}.")
    time.sleep(1)
    calm = echo.silence(time.time() - 0.9, time.time())
    began = time.time()
    vx("machine", "pause", machine.id, "--wait")
    time.sleep(1.5)
    vx("machine", "resume", machine.id, "--wait")
    time.sleep(1)
    held = echo.silence(began - 0.5, time.time())
    echo.ends()
    found = held >= 1.4
    good &= found
    say(f"  {'found' if found else 'NOT FOUND'}: the machine is held still for 1.5 s: the longest silence of the connection is {held:.2f} s, and {calm:.2f} s before")
    files = Lines(machine.start("/lives", "files", "/var/tmp/control", 0, 2))
    files.ends(10)
    many = confirmed(files)
    before = reads_back(machine, "/var/tmp/control", many)
    machine.do("sh", "-c", "printf x | dd of=/var/tmp/control/2 bs=1 seek=999 conv=notrunc 2>/dev/null; rm /var/tmp/control/3; sync")
    after = reads_back(machine, "/var/tmp/control", many)
    found = before == (many, 0, 0) and after == (many, 1, 1)
    good &= found
    say(f"  {'found' if found else 'NOT FOUND'}: of {many} confirmed files one byte of one is changed and another is removed: {after[2]} differ and {after[1]} missing, and {before[2]} and {before[1]} before")
    files = Lines(machine.start("/lives", "files", "/var/tmp/home", 0, 30))
    machine.spread(len(every) - 1)
    until(10, lambda: confirmed(files) > 20)
    pid, _ = vmm_of(machine)
    run(["sudo", "kill", "-9", str(pid)])
    at = time.time()
    found = until(20, lambda: machine.state()["phase"] != "running")
    took, why = time.time() - at, machine.why() if found else ""
    files.ends(5)
    if not found:
        raise Stops("the vmm at the machine's home is killed, and the machine is still said to run")
    starts_again(machine)
    many, missing, differ = reads_back(machine, "/var/tmp/home", confirmed(files))
    good &= not (missing or differ)
    say(f"  found: the vmm at the machine's home is killed: the machine ended {took:.1f} s after, as \"{why}\"; started again, {many} files it had confirmed: {missing} missing, {differ} differ")
    machine.do("rm", "-rf", "/var/tmp/control", "/var/tmp/home")
    return good


class Try:
    """One loss, and all that came of it."""

    def __init__(self, machine, kind, every, draw, number, resets):
        self.machine, self.kind, self.draw, self.number = machine, kind, draw, number
        self.others = [one for one in every if not one.is_here]
        self.resets = resets
        self.bad = []

    def loses(self, victim, ports):
        """When the server or its vmm was ended, by this server's clock."""
        if self.resets:
            victim.do("sync")
            subprocess.Popen(victim.words("sudo sh -c 'echo b > /proc/sysrq-trigger'"), stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            return time.time()
        pid = pid_there(victim, ports)
        self.foresees()
        at = time.time()
        if victim.do(f"sudo kill -9 {pid}")[1] != 0:
            raise Stops(f"the vmm on {victim.name} was gone before it was killed")
        return at

    def foresees(self):
        """What the last look before the loss says will come of it."""
        # A look at a moment when one of them was not there tells of fewer.
        look = next(look for look in reversed(self.looks.all) if len(look.get("if_lost", ())) == len(self.lent))
        self.there = [cpu for cpu in self.lent[self.victim.name] if cpu in look["away"]]
        self.foretold = dict(zip(self.lent, look["if_lost"])).get(self.victim.name)
        self.seen_at = look["at"]

    def is_again(self, seconds):
        """When the machine was on all servers again, once it was on fewer."""
        end, fewer = self.at + seconds, None
        while time.time() < end:
            for look in list(self.looks.all):
                if look["at"] > self.at and not is_on(look, len(self.others)):
                    fewer = fewer or look["at"]
                elif fewer and look["at"] > fewer:
                    return look["at"]
            if self.looks.over:
                self.looks = Looks(self.machine, end - time.time() + 1)
            time.sleep(0.3)
        return None

    def run(self):
        machine = self.machine
        machine.spread(len(self.others), 90)
        self.lent = machine.lent()
        at_home = [cpu for cpu in range(machine.processors) if cpu not in sum(self.lent.values(), [])]
        directory, mark = f"/var/tmp/try-{self.number}", f"try {self.number} of {time.time_ns()}"
        boot = machine.boot()
        machine.marks(mark)
        echo = Echo(machine)
        files = Lines(machine.start("/lives", "files", directory, at_home[-1], RUNS))
        load = Lines(machine.start("/lives", self.kind, RUNS))
        began = self.began = time.time()
        self.looks = Looks(machine, RUNS + 60, 50)
        until(5, lambda: load.lines)
        # By order: whether they would go by themselves is for `speed` to say, and a server with nothing of the machine is no loss.
        machine.sent(sum(self.lent.values(), []))
        until(GO_WITHIN, lambda: len(self.looks.last.get("away", ())) == sum(map(len, self.lent.values())))
        if not any(len(look.get("if_lost", ())) == len(self.lent) for look in self.looks.all):
            raise Stops(f"nothing is said of the machine's halves: {self.looks.last}")
        time.sleep(self.draw.uniform(*MOMENTS))
        self.victim = self.draw.choice(self.others)
        pid, ports = vmm_of(machine)
        log = run(["sudo", "readlink", f"/proc/{pid}/fd/1"])[0].strip()
        begins = int(run(["sudo", "stat", "-c", "%s", log])[0])
        self.foresees()
        self.at = self.loses(self.victim, ports.get(self.victim.at, ()))
        ended = None
        while time.time() < began + RUNS + 8:
            # The vmm has gone, or the programs have done what they had to do.
            if (self.looks.over or not load.thread.is_alive()) and machine.state()["phase"] != "running":
                ended = time.time()
                break
            if load.lines and load.lines[-1][1] == "all ended":
                break
            time.sleep(0.1)
        self.vmm = [line for line in said_by_vmm(log, begins) if "WARN" in line or "ERROR" in line]
        said = f"{self.number}, {self.kind}: {self.victim.name} {'is reset' if self.resets else 'loses its vmm'} {self.at - began:.1f} s after the programs began, with processors {self.there or 'NONE'} there; foretold {1000 * (self.at - self.seen_at):.0f} ms before: "
        said += f"it ends, for {self.foretold['ends']}. " if "ends" in self.foretold else f"it goes on without {self.foretold['programs']} programs. "
        said += "What came of it: "
        self.came_so = bool(ended) == ("ends" in self.foretold)
        if ended:
            self.looks.ends()
            self.went_on = False
            for one in (files, load):
                one.ends(3)
            echo.ends()
            said += self.did_end(ended, files, directory)
        else:
            self.went_on = True
            said += self.did_go_on(boot, mark, files, load, echo, directory)
            # A server that was reset is a worker again only after `is_back`.
            again = None if self.resets else self.is_again(90)
            self.looks.ends()
            if again:
                said += f"; on all servers again after {again - self.at:.1f} s"
            elif not self.resets:
                said += "; NOT ON ALL SERVERS AGAIN"
                self.bad.append("it is not on all servers again")
        said += "".join(f"\n    the vmm at home: {line[:400]}" for line in self.vmm[-3:])
        said += f"\n    NOT AS IT SHOULD BE: {'; '.join(self.bad)}" if self.bad else ""
        return said

    def stands(self, load, files, echo):
        """All that can be known of a machine that does not answer."""
        after = lambda at: f"{at - self.at:.1f} s after the loss"
        said = [f"the connection from outside: last answer {after(echo.back[-1])}" if echo.back else "the connection from outside: no answer", f"broke: {echo.broke}"]
        said += [f"last file confirmed {after(files.lines[-1][0])}"] if files.lines else []
        said += [f"the programs, {after(at)}: {line}" for at, line in load.lines[1:]]
        said += [f"its halves: {self.looks.last}"]
        said += [f"the vmm at home: {line[:600]}" for line in self.vmm[-6:]]
        console, _ = run(["timeout", "4", "vx", "machine", "console", self.machine.id], 8)
        said += [f"its console: {line[:200]}" for line in console.splitlines()[-25:]]
        echo.ends()
        self.looks.ends()
        return "".join(f"\n    {line}" for line in said)

    def files_are(self, files, directory):
        self.files, missing, differ = reads_back(self.machine, directory, confirmed(files))
        self.gone = missing + differ
        if self.gone:
            self.bad.append("files it had confirmed are gone")
        self.machine.do("rm", "-rf", directory)
        return f"{self.files} files it had confirmed: {missing} missing, {differ} differ"

    def did_end(self, ended, files, directory):
        why = self.machine.why()
        if "NOT SAID" in why:
            self.bad.append("it does not say why it ended")
        self.took = ended - self.at
        again = starts_again(self.machine)
        return f"the machine ENDED {self.took:.1f} s after, as \"{why}\"; started again in {again:.1f} s; {self.files_are(files, directory)}"

    def did_go_on(self, boot, mark, files, load, echo, directory):
        machine = self.machine
        files.ends(15)
        load.ends(15)
        to = min(time.time(), load.lines[-1][0] if load.lines else time.time())
        asked = time.time()
        until(20, machine.boot)
        now = machine.boot()
        if not now:
            raise Stops(f"{self.victim.name} lost its part {self.at - load.lines[0][0]:.1f} s after the programs began, with processors {self.there} there; foretold: {self.foretold}. "
                        f"The machine is said to be {machine.state()['phase']} and DOES NOT ANSWER within 20 s{self.stands(load, files, echo)}")
        if time.time() - asked > 3:
            self.bad.append(f"it answered only after {time.time() - asked:.0f} s")
        if now != boot:
            self.bad.append("its kernel started anew")
        told = "\n".join(line for _, line in load.lines)
        self.killed = sorted(int(found) for found in re.findall(r"program (\d+) was ended by signal", told))
        lived = {int(one): int(wrong) for one, wrong in re.findall(r"program (\d+) went on to its end: \d+ rounds, (\d+) wrong", told)}
        more, fewer = sorted(set(self.killed) - set(self.there)), sorted(set(self.there) - set(self.killed))
        self.exactly = not more and not fewer
        if more:
            self.bad.append(f"programs {more} ended and were not there")
        if fewer:
            self.bad.append(f"programs {fewer} were there and went on")
        if any(lived.values()):
            self.bad.append("a program that went on found its memory wrong")
        unheard = set(range(machine.processors)) - set(self.killed) - set(lived)
        if unheard:
            self.bad.append(f"nothing was heard of programs {sorted(unheard)}")
        self.silence = echo.silence(self.at - 0.5, to)
        calm = echo.silence(self.began, self.at)
        if echo.broke:
            self.bad.append(f"the connection from outside broke: {echo.broke[1]}")
        echo.ends()
        kernel = machine.kernel_says(mark)
        wrong = faults(kernel)
        if wrong:
            self.bad.append("the machine's kernel speaks of a fault")
        killed = sum("ran on a worker that is lost" in line for line in kernel)
        return (f"the machine goes on; programs {self.killed or 'none'} ended, {'just those that were there' if self.exactly else f'NOT JUST THOSE: {more} more and {fewer} fewer'}; "
                f"the {len(lived)} others went on to their end with {sum(lived.values())} wrong; longest silence of the connection {self.silence:.2f} s ({calm:.2f} s before the loss); "
                f"{self.files_are(files, directory)}; its kernel says that it killed {killed}, and {len(wrong)} faults" + "".join(f"\n    its kernel: {line}" for line in wrong[:6]))


def tries(given, say, every, resets):
    seed = given.seed if given.seed is not None else random.randrange(1 << 32)
    draw, done, good = random.Random(seed), [], True
    say(f"One machine of {given.processors} processors on {len(every)} servers, two of its programs at home: one writes files and says the number of each that is confirmed to be on")
    say("the disk, one sends back what a connection from outside says ten times a second. Which server is lost, and when, is drawn by lot;")
    say(f"the lots are those of seed {seed}. The processors that may be away are sent there by order before. A program that ran on a processor of the lost server has to end, every other has to go on.")
    say("The vmm at home says all the time what the loss of each server would cost. What it said last is written down before each loss; the loss comes some")
    say("milliseconds after that look, and in that time a program may have entered the machine's kernel or left it, so that the two can differ.")
    say()
    machine = Machine(given.processors, given.memory, files=built("lives"))
    try:
        prepared(machine)
        good = controls(say, machine, every)
        for kind in given.kinds:
            say(f"\nOn every processor a program of its own, and {KINDS[kind]}:")
            for number in range(1, given.times + 1):
                one = Try(machine, kind, every, draw, number, resets)
                try:
                    say("  " + one.run())
                except Stops as why:
                    # What stands still is as bad as can be: it counts, and the next try has a new machine.
                    say(f"  {number}, {kind}: NOT AS IT SHOULD BE: {why}")
                    one.bad.append(str(why))
                    one.went_on = None
                    machine.__exit__()
                    machine = Machine(given.processors, given.memory, files=built("lives"))
                    prepared(machine)
                done.append(one)
                if resets:
                    is_back(one.victim, given.after)
                    machine.spread(len(every) - 1, 180)
                    say(f"    {one.victim.name} runs again, and the machine is on all servers {time.time() - one.at:.0f} s after the reset")
    finally:
        machine.__exit__()
    say()
    numbers = {}
    for kind in given.kinds:
        mine = [one for one in done if one.kind == kind]
        on = [one for one in mine if one.went_on]
        ended = [one for one in mine if one.went_on is False]
        numbers |= {f"{kind}_losses": len(mine), f"{kind}_with_processors_there": sum(bool(getattr(one, "there", None)) for one in mine), f"{kind}_went_on": len(on), f"{kind}_ended": len(ended), f"{kind}_stood_still": len(mine) - len(on) - len(ended),
                    f"{kind}_exactly_those_programs": sum(one.exactly for one in on), f"{kind}_came_as_foretold": sum(one.came_so for one in on + ended), f"{kind}_longest_silence_s": f"{max((one.silence for one in on), default=0):.2f}",
                    f"{kind}_latest_end_s": f"{max((one.took for one in ended), default=0):.1f}"}
    whole = [one for one in done if hasattr(one, "gone")]
    bad = sum(bool(one.bad) for one in done)
    say.ends(**numbers, files_confirmed=sum(one.files for one in whole), files_lost=sum(one.gone for one in whole), not_as_they_should_be=bad, controls_found="all" if good else "NOT ALL", servers=len(every))
    return good and not bad


def is_back(server, after):
    """The server that was reset runs again, and is a worker that lends."""
    run([*SSH, "-O", "exit", server.at])
    time.sleep(5)
    until(240, lambda: run([*SSH, server.at, "true"], 8)[1] == 0, f"{server.name} does not come back", 2)
    if after:
        server.do(after, 120)
    until(120, lambda: server.do("systemctl is-active -q virtax-worker")[1] == 0, f"the worker of {server.name} does not start", 1)
