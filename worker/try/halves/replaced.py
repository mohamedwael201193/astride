"""Every server under a running machine is replaced, one after the other, and each of
those that it leaves has its power cut: `measure replaced`.

The machine begins on two servers, home and lender. `vx node drain` empties the lender,
and the cluster has another server lend in its place; then the lender is reset. `vx node
drain` empties the home, and the machine moves with all it is lent; then that one is
reset. What runs then has none of the servers that it began on, and has never stopped:
programs that compute, a connection from outside, files confirmed to be on the disk, and
the machine's own kernel, which says that it is the same boot.

What a home's death costs is another matter, and measured elsewhere (`measure home`): the
home is moved before its power goes, not after."""

import json
import sys
import time

from killed import PORTS, Echo, Said, confirmed, is_back, prepared, reads_back, without_a_loss
from servers import Machine, Stops, built, faults, run, tried, until, vx

ROUNDS = 1200
RESETS = "sudo sh -c 'echo 1 > /proc/sys/kernel/sysrq; echo b > /proc/sysrq-trigger'"


class Inside:
    """A program that runs in the machine by itself, as a service does, and what it says there in
    a file. `vx machine exec` holds a connection to the machine's worker: when the machine moves
    that is closed, and virtax's init ends the command that it was for."""

    def __init__(self, machine, name, *words):
        self.machine, self.file = machine, f"/dev/shm/{name}"
        machine.do("sh", "-c", f'setsid "$0" "$@" > {self.file} 2>&1 < /dev/null &', *words)

    @property
    def lines(self):
        return [(0, line) for line in self.machine.do("cat", self.file)[0].splitlines()]

    def is_over(self, many):
        """Whether each of so many programs came to its end, or was ended."""
        return sum(line.startswith("program ") for _, line in self.lines) >= many


def looks(server, machine):
    out, _ = server.do(f"sudo halves look {machine.id}", 15)
    return json.loads(out) if out.startswith("{") else {}


def once(say, every, number, lives, right, memory):
    # This server looks on from outside, over the machine's network. It lends a processor for a
    # while and is never the machine's home: a connection of a server to a machine that moves
    # to that same server is closed by virtax, with halves or without.
    here, home, lender = every[:3]
    name = lambda one: one.name
    # Told at the machine's home, which moves: over ssh, for the words and not for a moment.
    say(f"round {number}: it begins at {name(home)} and is lent a processor by {name(lender)}; the others have no part of it")
    machine = Machine(2, memory, on=home, files=[lives], name=f"replaced-{number}")
    bad, steps = [], []
    try:
        prepared(machine)

        def lent_by(server, at):
            vx("machine", "lend", machine.id, 1, "--from", server.name)
            until(90, lambda: list(machine.lent()) == [server.name] and looks(at, machine).get("lenders") == 1 and looks(at, machine).get("parted"),
                  f"{server.name} does not lend to it", 0.3)

        lent_by(lender, home)
        boot, seconds = machine.boot(), 300
        machine.marks(f"round {number}")
        port = next(PORTS)
        listens = Inside(machine, "echo", "/lives", "echo", port, 0, seconds)
        until(10, lambda: listens.lines, "nothing listens inside the machine")
        echo = Echo(machine, port)
        files = Inside(machine, "files", "/lives", "files", "/var/tmp/replaced", 0, seconds)
        load = Inside(machine, "counts", "/lives", "counts", ROUNDS, 2)
        began = time.time()
        time.sleep(5)

        def step(what, does):
            at = time.time()
            does()
            took = time.time() - at
            time.sleep(4)
            until(60, lambda: echo.back and echo.back[-1] > time.time() - 1, f"the connection is silent after: {what}")
            steps.append((what, took, echo.silence(at, time.time())))
            say(f"  {time.time() - began:5.0f} s  {what}: {took:.1f} s; the connection's longest silence {steps[-1][2]:.2f} s")

        def drained(server):
            """The server has no part of the machine any more, and others have all of it."""
            # The server that was lost a moment ago may have had the control node that led: then it is said again, as vx asks for.
            until(30, lambda: tried("node", "drain", server.name)[1] == 0, f"{server.name} is not drained", 1)

            def is_empty():
                on = next(one for one in every if one.name == machine.state()["on"])
                return server.name not in (on.name, *machine.lent()) and looks(on, machine).get("lenders") == 1 and looks(on, machine).get("parted")

            until(90, is_empty, f"{server.name} is not emptied", 0.3)
            if machine.state()["on"] == here.name:
                raise Stops(f"the cluster chose {here.name} for its home, from where this looks on")

        step(f"{name(lender)} is drained, and another lends in its place", lambda: drained(lender))
        step(f"{name(lender)} is reset", lambda: lender.do(RESETS, 5))
        step(f"{name(home)} is drained, and the machine moves away from it", lambda: drained(home))
        step(f"{name(home)} is reset", lambda: home.do(RESETS, 5))
        now = {machine.state()["on"], *machine.lent()}
        old = {home.name, lender.name}
        say(f"  {time.time() - began:5.0f} s  it is on {', '.join(sorted(now))}: {'NONE' if not now & old else 'STILL ' + ', '.join(now & old)} of the servers it began on")
        if now & old:
            bad.append("an old server has a part of it")
        until(seconds, lambda: load.is_over(2), "the programs do not end", 1)
        said = Said(load.lines)
        differs, wrong = said.differs(right), echo.wrong()
        many = confirmed(files)
        echo.ends()
        machine.do("sh", "-c", "pkill -f '/lives files'")
        many, missing, other = reads_back(machine, "/var/tmp/replaced", many)
        same = machine.boot() == boot
        kernel = faults(machine.kernel_says(f"round {number}"))
        say(f"  the programs said {sum(map(len, said.counts.values()))} lines, {len(differs)} of them other than with no server replaced; the connection {'never broke' if not echo.broke else 'BROKE: ' + echo.broke[1]}, {len(wrong)} numbers out of turn;")
        say(f"  {many} files confirmed, {missing} missing, {other} differ; the machine's kernel is {'the same boot' if same else 'ANOTHER BOOT'} and logged {len(kernel)} faults")
        bad += [text for text, is_so in (("programs differ", differs), ("the connection broke", echo.broke), ("numbers out of turn", wrong), ("files", missing or other), ("another boot", not same), ("kernel faults", kernel)) if is_so]
        if len(said.lived) != 2:
            bad.append(f"{len(said.lived)} of 2 programs came to their end")
    finally:
        machine.__exit__()
        if bad or not steps or sys.exc_info()[0]:
            for one in (home, lender):
                until(60, lambda one=one: tried("node", "undrain", one.name)[1] == 0, f"{one.name} does not serve again", 2)
    if bad:
        say(f"  NOT AS IT SHOULD BE: {'; '.join(bad)}")
    return steps, bad, many


def replaced(given, say, every):
    if len(every) < 4:
        raise Stops("it takes four servers: two to begin on, and two others")
    lives = built("lives")[0]
    say(__doc__.split("\n\n", 1)[1].strip())
    say()
    right = without_a_loss("counts", 2, ROUNDS, [str(lives)])
    say(f"The programs, on this server itself, in no machine: {ROUNDS} rounds each, {sum(map(len, right.counts.values()))} lines.")
    all_steps, bad, files = [], 0, 0
    for number in range(1, (given.times or 3) + 1):
        steps, wrong, many = once(say, every, number, lives, right, given.memory)
        all_steps += steps
        bad += bool(wrong)
        files += many
        for one in (every[1], every[2]):
            is_back(one, given.after)
            vx("node", "undrain", one.name)
    say()
    rounds = given.times or 3
    moves = [silence for what, _, silence in all_steps if "the machine moves" in what]
    rest = [silence for what, _, silence in all_steps if "the machine moves" not in what]
    middle = lambda numbers: sorted(numbers)[len(numbers) // 2]
    say(f"{rounds} rounds: {rounds - bad} times the machine ran on with none of the servers it began on, and nothing of it was lost.")
    say.ends(rounds=rounds, whole=rounds - bad, not_as_they_should_be=bad, servers_replaced=2 * rounds, files_confirmed=files, longest_silence_as_it_moves_s=f"{max(moves):.2f}", middle_silence_as_it_moves_s=f"{middle(moves):.2f}",
             longest_silence_otherwise_s=f"{max(rest):.2f}")
    return not bad
