"""A server is lost while programs of a machine compute on it: `lost` kills the
vmm that has the machine's part there, `reset` resets the server.

What is known of the machine is known from outside it: which files it had
confirmed, what a connection to it got back and when, what it wrote to its
serial port, and what each program said. From that follows what the loss cost:
nothing, some programs, or the machine."""

import itertools
import random
import re
import socket
import subprocess
import threading
import time

from servers import SSH, Looks, Machine, Stops, built, faults, is_on, run, said_by_vmm, tried, until, vmm_of, vx

PORT = 7007
# How long the programs run in each try, and the spans after their beginning out
# of which the moment of the loss is drawn, each in its turn: in the first
# second nothing of them has settled yet.
PORTS = itertools.cycle(range(PORT + 1, PORT + 400))
RUNS, MOMENTS = 16, ((0, 1), (1, 9))
KINDS = {
    "compute": "each program computes on memory of its own and says nothing until its end",
    "counts": "each program computes on memory of its own and says a running count twenty times a second",
    "mixed": "each program computes and writes a file twenty times a second",
    "kernel": "each program writes and reads files and pipes all the time, and is in the kernel most of it; it says a running count",
    "flood": "each program writes 32 MiB of its own over and over, more than goes over the line, and says a running count",
}
SAYS = {"counts", "kernel", "flood"}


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


def longest(times, since, to):
    """The longest time between two of these moments, from one to the other."""
    at = [since, *(one for one in times if since < one < to), to]
    return max(after - before for before, after in zip(at, at[1:]))


def in_order(numbers):
    """What is not as it should be of a count that goes up by one: a number that
    was said twice, was left out, or came before its turn."""
    wrong, last = [], 0
    for number in numbers:
        if number != last + 1:
            wrong.append(f"{number} after {last}")
        last = number
    return wrong


class Echo:
    """A connection from this server to a program in the machine: ten times a
    second a number goes in, and has to come back, each once and in its turn."""

    def __init__(self, machine, port=PORT):
        self.back, self.got, self.sent, self.broke, self.over, self.tunnel = [], b"", 0, None, False, None
        try:
            self.line = socket.create_connection((machine.address(), port), 3)
            self.how = "over the machine's net"
        except OSError:
            self.how = "through vx machine tunnel, for this server does not reach the machine's net"
            self.here = port + 10000
            self.tunnel = subprocess.Popen(["vx", "machine", "tunnel", machine.id, str(port), "--listen", f"127.0.0.1:{self.here}"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            self.line = None
            until(5, self.reaches, "nothing reaches the machine from outside")
        self.line.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        self.line.settimeout(30)
        for what in (self.asks, self.hears):
            threading.Thread(target=what, daemon=True).start()

    def reaches(self):
        try:
            self.line = socket.create_connection(("127.0.0.1", self.here), 1)
        except OSError:
            return False
        return True

    def asks(self):
        while not self.over:
            try:
                self.line.sendall(b"%08d" % (self.sent + 1))
                self.sent += 1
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
            self.got += got
            self.back.append(time.time())

    def silence(self, since, to):
        return longest(self.back, since, to)

    def wrong(self):
        """What came back and is not what went in."""
        whole = len(self.got) // 8 * 8
        return in_order(int(self.got[at:at + 8]) for at in range(0, whole, 8))

    def ends(self):
        self.over = True
        self.line.close()
        if self.tunnel:
            self.tunnel.kill()


def prepared(machine):
    """Once in each life of the machine: its kernel's words are kept out of the
    serial port, where they would come between what a program writes there."""
    machine.do("sh", "-c", "[ -e /dev/ttyS0 ] || mknod /dev/ttyS0 c 4 64; dmesg -n 1")


def answers(machine, port, processor, seconds):
    """A program on that processor that sends back what comes, and a connection."""
    listens = Lines(machine.start("/lives", "echo", port, processor, seconds))
    until(10, lambda: listens.lines, "nothing listens inside the machine")
    return Echo(machine, port)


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
    echo = answers(machine, PORT, 0, 30)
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
    load = Lines(machine.start("/lives", "repeats", 3))
    load.ends(15)
    said = Said(load.lines)
    orders, wrong = sum(map(len, said.wrong.values())), sum(said.misread.values())
    found = orders and wrong
    good &= bool(found)
    say(f"  {'found' if found else 'NOT FOUND'}: programs that say some numbers twice, leave some out and change a word of their memory: {orders} numbers out of their turn, {wrong} words wrong")
    serial = Serial(machine, "control")
    process = Lines(machine.start("/lives", "device", 0, 2, "control"))
    process.ends(10)
    time.sleep(0.5)
    serial.ends()
    many, wrong = len(serial.numbers()), in_order(serial.numbers())
    found = many > 5 and not wrong and in_order([*serial.numbers(), many])
    good &= bool(found)
    say(f"  {'found' if found else 'NOT FOUND'}: {many} numbers written to the serial port come out of it, each once and in its turn{f', BUT: {wrong[:3]}' if wrong else ''}; with the last one added once more that is seen")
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


class Said:
    """What the programs on the processors said, one on each: `count PROGRAM
    NUMBER`, and how each came to its end."""

    def __init__(self, lines):
        self.counts, self.when, self.ended, self.lived, self.misread, self.rounds = {}, {}, {}, {}, {}, {}
        for at, line in lines:
            if found := re.fullmatch(r"count (\d+) (\d+)", line):
                self.counts.setdefault(int(found[1]), []).append(int(found[2]))
                self.when.setdefault(int(found[1]), []).append(at)
            elif found := re.match(r"program (\d+) (?:was ended by|gave up with) (.*) after", line):
                self.ended[int(found[1])] = found[2]
            elif found := re.match(r"program (\d+) went on to its end: \d+ rounds, (\d+) wrong, said (\d+), longest round (\d+) ms", line):
                self.lived[int(found[1])], self.misread[int(found[1])], self.rounds[int(found[1])] = int(found[3]), int(found[2]), int(found[4]) / 1000
        self.wrong = {id: in_order(numbers) for id, numbers in self.counts.items()}
        for id, many in self.lived.items():
            if many != len(self.counts.get(id, [])):
                self.wrong.setdefault(id, []).append(f"{len(self.counts.get(id, []))} came of {many}")


class Serial:
    """What comes out of the machine's serial port, of what begins with a key."""

    def __init__(self, machine, key):
        self.key, self.text = key, ""
        self.process = subprocess.Popen(["vx", "machine", "console", machine.id], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        self.thread = threading.Thread(target=self.hears, daemon=True)
        self.thread.start()
        time.sleep(0.5)

    def hears(self):
        while got := self.process.stdout.read1(65536):
            self.text += got.decode(errors="replace")

    def numbers(self):
        return [int(one) for one in re.findall(rf"{self.key}:(\d+);", self.text)]

    def ends(self):
        self.process.kill()
        self.thread.join(5)


def foretold_as(what):
    """What the vmm said a loss would cost, in one word and in full."""
    if what is None:
        return "not said", "nothing is said"
    if "ends" in what:
        return "machine", f"the machine ends, for {what['ends']}"
    if what.get("nothing") or not what.get("programs"):
        return "nothing", "nothing is lost"
    return "programs", f"{what['programs']} programs are lost"


class Try:
    """One loss, and all that came of it."""

    def __init__(self, machine, kind, every, draw, number, resets, beside="everywhere"):
        self.machine, self.kind, self.draw, self.number = machine, kind, draw, number
        self.others = [one for one in every if not one.is_here]
        self.resets, self.beside = resets, beside
        self.bad, self.cost = [], None

    def loses(self, victim, pid):
        """When the server or its vmm was ended, by this server's clock."""
        self.foresees()
        at = time.time()
        if self.resets:
            subprocess.Popen(victim.words("sudo sh -c 'echo b > /proc/sysrq-trigger'"), stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        elif victim.do(f"sudo kill -9 {pid}")[1] != 0:
            raise Stops(f"the vmm on {victim.name} was gone before it was killed")
        return at

    def foresees(self):
        """What the last look before the loss says will come of it."""
        # A look at a moment when one of them was not there tells of fewer.
        look = next((look for look in reversed(self.looks.all) if len(look.get("if_lost", ())) == len(self.lent)), None)
        if look is None:
            raise Stops(f"nothing is said of the machine's halves: {self.looks.last}")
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
        away = sum(self.lent.values(), [])
        home = [cpu for cpu in range(machine.processors) if cpu not in away]
        directory, mark = f"/var/tmp/try-{self.number}", f"try {self.number} of {time.time_ns()}"
        boot = machine.boot()
        machine.marks(mark)
        # By order: whether they would go by themselves is for `speed` to say, and a server with nothing of the machine is no loss.
        machine.sent(away)
        self.victim = self.draw.choice(self.others)
        pid, ports = vmm_of(machine)
        log = run(["sudo", "readlink", f"/proc/{pid}/fd/1"])[0].strip()
        begins = int(run(["sudo", "stat", "-c", "%s", log])[0])
        far = pid_there(self.victim, ports.get(self.victim.at, ()))
        if self.resets:
            self.victim.do("sync")
        # The rest runs on a processor of each server, that of the lost one too.
        places = away if self.beside == "everywhere" else home
        self.on = {"echo at home": home[0], **{f"echo on {name}": cpus[0] for name, cpus in self.lent.items() if self.beside == "everywhere"}}
        self.echoes = {name: answers(machine, next(PORTS), cpu, RUNS + 20) for name, cpu in self.on.items()}
        self.on |= {"files": self.draw.choice(places), "serial port": self.draw.choice(places)}
        self.serial = Serial(machine, f"try{self.number}")
        self.files = Lines(machine.start("/lives", "files", directory, self.on["files"], RUNS))
        self.device = Lines(machine.start("/lives", "device", self.on["serial port"], RUNS, f"try{self.number}"))
        self.looks = Looks(machine, RUNS + 60, 50)
        until(5, lambda: self.looks.all and confirmed(self.files))
        self.load = Lines(machine.start("/lives", self.kind, RUNS))
        until(5, lambda: self.load.lines, "the programs do not begin")
        self.began = self.load.lines[0][0]
        time.sleep(self.draw.uniform(*MOMENTS[(self.number - 1) % len(MOMENTS)]))
        self.at = self.loses(self.victim, far)
        ended = None
        while time.time() < self.began + RUNS + 10:
            # The vmm has gone, or the programs have done what they had to do.
            if (self.looks.over or not self.load.thread.is_alive()) and machine.state()["phase"] != "running":
                ended = time.time()
                break
            if self.load.lines[-1][1] == "all ended":
                break
            time.sleep(0.1)
        self.vmm = [line for line in said_by_vmm(log, begins) if "WARN" in line or "ERROR" in line]
        word, in_full = foretold_as(self.foretold)
        said = (f"{self.number}, {self.kind}: {self.victim.name} {'is reset' if self.resets else 'loses its vmm'} {self.at - self.began:.2f} s after the programs began, with processors {self.there or 'NONE'} there. "
                f"Foretold {1000 * (self.at - self.seen_at):.0f} ms before: {in_full}. It cost ")
        if ended:
            self.cost = "machine"
            self.looks.ends()
            for one in (self.files, self.load, self.device):
                one.ends(3)
            said += self.did_end(ended, directory)
        else:
            said += self.did_go_on(boot, mark, directory)
            # A server that was reset is a worker again only after `is_back`.
            again = None if self.resets else self.is_again(90)
            self.looks.ends()
            if again:
                said += f"; on all servers again after {again - self.at:.1f} s"
            elif not self.resets:
                said += "; NOT ON ALL SERVERS AGAIN"
                self.bad.append("it is not on all servers again")
        self.closes()
        self.came_so = word == self.cost
        said += "".join(f"\n    the vmm at home: {line[:400]}" for line in self.vmm[-3:])
        said += f"\n    NOT AS IT SHOULD BE: {'; '.join(self.bad)}" if self.bad else ""
        return said

    def known(self):
        """What is known of a try that came to no end."""
        if not hasattr(self, "at"):
            return ""
        said = f"\n    before that: {self.victim.name} was lost {self.at - self.began:.2f} s after the programs began, with processors {self.there} there; foretold: {self.foretold}"
        state = self.machine.state()
        ended = (state.get("calledOff") or {}).get("why")
        said += f"\n    {time.time() - self.at:.0f} s after the loss the machine is {state['phase']}" + (f", as \"{ended}\"" if ended else "")
        return said + "".join(f"\n    the vmm at home: {line[:400]}" for line in getattr(self, "vmm", [])[-3:])

    def closes(self):
        for echo in self.echoes.values():
            echo.ends()
        self.serial.ends()

    def stands(self):
        """All that can be known of a machine that does not answer."""
        after = lambda at: f"{at - self.at:.1f} s after the loss"
        said = [f"{name}: {f'last answer {after(echo.back[-1])}' if echo.back else 'no answer'}, broke: {echo.broke}" for name, echo in self.echoes.items()]
        said += [f"last file confirmed {after(self.files.lines[-1][0])}"] if self.files.lines else []
        said += [f"the programs, {after(at)}: {line}" for at, line in self.load.lines[1:][-8:]]
        said += [f"its halves: {self.looks.last}"]
        said += [f"the vmm at home: {line[:600]}" for line in self.vmm[-6:]]
        said += [f"its console: {line[:200]}" for line in self.serial.text.splitlines()[-25:]]
        self.looks.ends()
        self.closes()
        return "".join(f"\n    {line}" for line in said)

    def files_are(self, directory):
        self.confirmed, missing, differ = reads_back(self.machine, directory, confirmed(self.files))
        self.gone = missing + differ
        if self.gone:
            self.bad.append("files it had confirmed are gone")
        self.machine.do("rm", "-rf", directory)
        return f"{self.confirmed} files it had confirmed: {missing} missing, {differ} differ"

    def did_end(self, ended, directory):
        why = self.machine.why()
        if "NOT SAID" in why:
            self.bad.append("it does not say why it ended")
        self.took = ended - self.at
        again = starts_again(self.machine)
        return f"THE MACHINE: it ended {self.took:.1f} s after, as \"{why}\"; started again in {again:.1f} s; {self.files_are(directory)}"

    def did_go_on(self, boot, mark, directory):
        machine = self.machine
        asked = time.time()
        until(20, machine.boot)
        now = machine.boot()
        if not now:
            raise Stops(f"{self.victim.name} lost its part {self.at - self.began:.1f} s after the programs began, with processors {self.there} there; foretold: {self.foretold}. "
                        f"The machine is said to be {machine.state()['phase']} and DOES NOT ANSWER within 20 s{self.stands()}")
        if time.time() - asked > 3:
            self.bad.append(f"it answered only after {time.time() - asked:.0f} s")
        if now != boot:
            self.bad.append("its kernel started anew")
        # What the programs beside had to do is over with those on the processors, or a moment later.
        for one in (self.load, self.files, self.device):
            one.ends(12)
        time.sleep(0.5)
        to = self.load.lines[-1][0]
        said = Said(self.load.lines)
        unheard = set(range(machine.processors)) - set(said.ended) - set(said.lived)
        if unheard:
            self.bad.append(f"nothing was heard of programs {sorted(unheard)}")
        # Which programs ended, by the processor each ran on.
        self.ended = {f"program {id}": id for id in said.ended}
        self.ended |= {name: self.on[name] for name, echo in self.echoes.items() if echo.broke and echo.broke[0] < to}
        self.ended |= {name: self.on[name] for name, one in (("files", self.files), ("serial port", self.device)) if one.process.poll() != 0}
        elsewhere = [name for name, cpu in self.ended.items() if cpu not in self.there]
        if elsewhere:
            self.bad.append(f"ended and ran elsewhere: {', '.join(elsewhere)}")
        self.cost = "programs" if self.ended else "nothing"
        # Each number once and in its turn, whatever became of who said it.
        numbers = self.serial.numbers()
        order = {**{f"program {id}": wrong for id, wrong in said.wrong.items()}, **{name: echo.wrong() for name, echo in self.echoes.items()}, "serial port": in_order(numbers)}
        order = {name: wrong for name, wrong in order.items() if wrong}
        self.out_of_turn, self.misread = sum(map(len, order.values())), sum(said.misread.values())
        for name, wrong in order.items():
            self.bad.append(f"{name}: numbers not each once and in their turn: {', '.join(wrong[:3])}")
        if len(numbers) < 5:
            self.bad.append(f"only {len(numbers)} numbers came out of the serial port")
        if self.misread:
            self.bad.append(f"{self.misread} words of memory found wrong")
        # How long each stood still: by what came of it out here, or by its own clock when it says nothing.
        self.still = {id: longest(said.when[id], self.at - 0.1, to - 0.3) if id in said.when else said.rounds[id] for id in said.lived}
        self.silence = max((echo.silence(self.at - 0.1, to) for name, echo in self.echoes.items() if name not in self.ended), default=0)
        calm = max(echo.silence(max(self.began - 1, echo.back[0]), self.at) for echo in self.echoes.values() if echo.back)
        kernel = machine.kernel_says(mark)
        wrong = faults(kernel)
        if wrong:
            self.bad.append("the machine's kernel speaks of a fault")
        cost = f"{len(self.ended)} PROGRAMS: {', '.join(f'{name} (processor {cpu})' for name, cpu in self.ended.items())}" if self.ended else "NOTHING"
        still = ", ".join(f"{id}: {seconds:.2f}" for id, seconds in sorted(self.still.items()))
        return (f"{cost}; {len(said.lived)} of {machine.processors} programs went on to their end, {self.misread} words wrong and {self.out_of_turn} numbers out of their turn; the longest each stood still, s: {still}; "
                f"longest silence of the connections that went on {self.silence:.2f} s ({calm:.2f} before the loss); {len(numbers)} numbers out of the serial port; {self.files_are(directory)}; "
                f"{len(wrong)} faults of its kernel" + "".join(f"\n    its kernel: {line}" for line in wrong[:6]))


def tries(given, say, every, resets):
    seed = given.seed if given.seed is not None else random.randrange(1 << 32)
    draw, done, good = random.Random(seed), [], True
    where_ = "on each server" if given.beside == "everywhere" else "AT HOME ALONE"
    say(f"One machine of {given.processors} processors on {len(every)} servers, a program on each processor. Beside them run a program {where_} that sends back what a connection from")
    say("outside says, ten times a second; one that writes files and says the number of each that is confirmed to be on the disk; and one that writes a running count to the")
    say("serial port, a device. All processors that may be away are sent there by order before. Which server is lost is drawn by lot, and when: in every other try in")
    say(f"the first second of the programs. The lots are those of seed {seed}.")
    if given.beside == "home":
        say("What runs beside the programs, runs on the processors at home: nothing on another server speaks to a device but the programs themselves.")
    say("What a loss cost: nothing, when every program, connection, file and number is there as if there had been none; or the programs that ended, which may only be")
    say("ones that ran on the lost server; or the machine, which then has to say why and start again with every file it had confirmed.")
    say("The vmm at home says all the time what the loss of each server would cost. What it said last is written down before each loss; the loss comes some")
    say("milliseconds after that look, so that the two can differ.")
    say()
    machine = Machine(given.processors, given.memory, files=built("lives"))
    try:
        prepared(machine)
        good = controls(say, machine, every)
        for kind in given.kinds:
            say(f"\nOn every processor a program of its own: {KINDS[kind]}.")
            for number in range(1, given.times + 1):
                one = Try(machine, kind, every, draw, number, resets, given.beside)
                try:
                    say("  " + one.run())
                except Stops as why:
                    if not hasattr(one, "at"):
                        # Nothing was lost yet: it is no try, and what is measured with does not work.
                        raise Stops(f"try {number}, before anything was lost: {why}") from why
                    # What stands still is as bad as can be: it counts, and the next try has a new machine.
                    say(f"  {number}, {kind}: NOT AS IT SHOULD BE: {why}{one.known()}")
                    one.bad.append(str(why))
                    one.cost = None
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
        cost = lambda what: [one for one in mine if one.cost == what]
        on = cost("nothing") + cost("programs")
        numbers |= {f"{kind}_losses": len(mine), f"{kind}_cost_nothing": len(cost("nothing")), f"{kind}_cost_programs": len(cost("programs")), f"{kind}_cost_the_machine": len(cost("machine")),
                    f"{kind}_not_known": len(cost(None)), f"{kind}_came_as_foretold": sum(one.came_so for one in on + cost("machine")),
                    f"{kind}_longest_a_program_stood_still_s": f"{max((max(one.still.values(), default=0) for one in on), default=0):.2f}",
                    f"{kind}_longest_silence_s": f"{max((one.silence for one in on), default=0):.2f}", f"{kind}_latest_end_s": f"{max((one.took for one in cost('machine')), default=0):.1f}"}
        say(f"{kind}: of {len(mine)} losses {len(cost('nothing'))} cost nothing, {len(cost('programs'))} programs, {len(cost('machine'))} the machine" + (f", and {len(cost(None))} left it not known: SEE ABOVE" if cost(None) else ""))
    whole = [one for one in done if hasattr(one, "gone")]
    say.ends(**numbers, beside_them=given.beside, words_wrong=sum(getattr(one, "misread", 0) for one in done), numbers_out_of_turn=sum(getattr(one, "out_of_turn", 0) for one in done),
             files_confirmed=sum(one.confirmed for one in whole), files_lost=sum(one.gone for one in whole), not_as_they_should_be=sum(bool(one.bad) for one in done), controls_found="all" if good else "NOT ALL", servers=len(every))
    return good and not any(one.bad for one in done)


def is_back(server, after):
    """The server that was reset runs again, and is a worker that lends."""
    run([*SSH, "-O", "exit", server.at])
    time.sleep(5)
    until(240, lambda: run([*SSH, server.at, "true"], 8)[1] == 0, f"{server.name} does not come back", 2)
    if after:
        server.do(after, 120)
    until(120, lambda: server.do("systemctl is-active -q virtax-worker")[1] == 0, f"the worker of {server.name} does not start", 1)
