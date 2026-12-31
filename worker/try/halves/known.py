"""A number that everybody can look up, counted while a server is lost: `measure known`.

The programs that `measure lost` and `measure reset` watch are ours, and so are their checks.
This one is neither: primesieve, as Debian ships it, counts the primes below 10^12 on all
processors of the machine. There are 37,607,912,018 (https://oeis.org/A006880). While it
counts, one of the servers that it runs on is reset. It is not told, it has no points that it
could go on from, and it is not begun again. One wrong word in its memory, or one thread that
does not come back, and it says another number or none."""

import os
import random
import re
import statistics
import time

from killed import is_back
from replaced import RESETS, looks
from servers import SSH, Machine, Stops, cut, named, run, vx

BELOW, RIGHT = 10**12, 37607912018


def said(out):
    """The number that primesieve says."""
    numbers = re.findall(r"^\D*?(\d+)$", out.replace(",", ""), re.M)
    return int(numbers[-1]) if numbers else None


def counts(machine, below, threads):
    """The program, begun, as somebody at a terminal would."""
    return machine.start("primesieve", str(below), "--count", "--quiet", f"--threads={threads}")


def once(say, number, home, machine, lost, given):
    """One count, with the loss of `lost` in it or none; how long it took."""
    if lost:
        machine.spread(given.lenders)
    boot, lent = machine.boot(), machine.lent()
    if lost and not lent.get(lost.name):
        lost = next(one for one in given.others if lent.get(one.name))
    began, program, at, after = time.time(), counts(machine, BELOW, machine.processors), None, None
    if lost:
        time.sleep(random.uniform(5, 15))
        if program.poll() is not None:
            say(f"  {number}: IT ENDED before the loss")
            return None
        before, at = looks(home, machine), time.time() - began
        ran = sorted(set(before.get("away", [])) & set(lent[lost.name]))
        cut(lost, given, RESETS)
        time.sleep(3)
        after = looks(home, machine)
    out, _ = program.communicate(timeout=900)
    took, found = time.time() - began, said(out)
    same, sees = machine.boot() == boot, machine.do("nproc")[0].strip()
    good = found == RIGHT and same and sees == str(machine.processors)
    words = f"  {number}: {found:,}" if found is not None else f"  {number}: NO NUMBER ({out.strip()[-200:]!r})"
    if lost:
        words += f", with {lost.name} {'without power' if getattr(given, "cut", None) else 'reset'} {at:.1f} s after it began, on which its processors {ran} ran (lenders {before.get('lenders')}, then {after.get('lenders')})"
    say(f"{words}: {'right' if found == RIGHT else 'WRONG'}, {took:.1f} s, {'the same boot' if same else 'ANOTHER BOOT'}, nproc says {sees}")
    return {"took": took, "good": good, "lost": bool(lost), "ran": len(ran) if lost else 0}


def known(given, say, every):
    home, given.others = every[0], every[1:]
    given.lenders, disk = len(every) - 1, named("disk", os.environ.get("PROGRAMS_DISK", "programs"))
    say(__doc__.split("\n\n", 1)[1].strip())
    one, all_, rows = None, None, []
    try:
        one = Machine(home.cpus, given.memory, on=home, disk=disk, name="known-one")
        out, _ = counts(one, BELOW + 1000, one.processors).communicate(timeout=900)
        if said(out) is None:
            raise Stops("primesieve says no number: is it on the disk that PROGRAMS_DISK names?")
        control = said(out) != RIGHT
        say(f"\n{one.do('sh', '-c', 'primesieve --version | head -1')[0].strip()}\ncontrol: {'found' if control else 'NOT FOUND'}: asked for the primes below 10^12 + 1000 it says {said(out):,}, which is not the number")
        say(f"\n{home.name} alone, {one.processors} processors:")
        alone = once(say, "alone", home, one, None, given)
        vx("machine", "stop", one.id, "--wait")
        all_ = Machine(home.cpus * len(every), given.memory, on=home, disk=disk, name="known-all")
        say(f"\nOne machine of {all_.processors} processors on {len(every)} servers, without a loss and then with one, {given.times} times:")
        for number in range(1, given.times + 1):
            all_.spread(given.lenders)
            rows.append(once(say, f"{number}, no loss", home, all_, None, given))
            lost = given.others[(number - 1) % len(given.others)]
            try:
                rows.append(once(say, f"{number}, a loss", home, all_, lost, given))
            finally:
                for server in given.others:
                    # It may run again by now, and be no worker yet.
                    if server is lost or run([*SSH, server.at, "true"], 8)[1]:
                        is_back(server, given.after)
    finally:
        for machine in (one, all_):
            if machine:
                machine.__exit__()
    losses, calm = [row for row in rows if row and row["lost"]], [row for row in rows if row and not row["lost"]]
    good = control and alone["good"] and len(losses) == given.times and all(row and row["good"] for row in rows)
    middle = lambda all_: f"{statistics.median(row['took'] for row in all_):.1f}" if all_ else "none"
    say.ends(servers_lost=len(losses), processors_that_ran_there=sum(row["ran"] for row in losses), right_after_a_loss=sum(row["good"] for row in losses), right_without=sum(row["good"] for row in calm), alone_s=f"{alone['took']:.1f}", without_a_loss_s_middle=middle(calm), with_a_loss_s_middle=middle(losses),
             with_a_loss_s_most=f"{max((row['took'] for row in losses), default=0):.1f}", control="found" if control else "NOT FOUND", servers=len(every))
    return good
