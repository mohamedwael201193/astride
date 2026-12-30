"""What is not kept: the power of the machine's own home is cut, `measure home`.

A machine survives the loss of any server that it borrows. It does not survive that of its
home, where its memory, its disks and its network are. Here that is done on purpose, again
and again, and what comes of it is written down as it is: how long until the cluster says
so, what the servers that lent to it do, when the machine runs again and by whose doing, and
which of the files that it had confirmed to be on its disk are there then. The programs that
ran in it are gone each time. `measure replaced` is what one does instead, before a home's
power goes."""

import json
import time

from killed import PORTS, Lines, answers, confirmed, is_back, prepared, reads_back
from replaced import RESETS, looks
from servers import Machine, Stops, built, until, vx

WATCHES = 420


def once(say, every, number, lives, given):
    _, home, *_ = every
    machine = Machine(home.cpus * (len(every) - 1), given.memory, on=home, files=[lives], name=f"home-{number}")
    numbers = {}
    try:
        until(120, lambda: looks(home, machine).get("lenders", 0) >= 1, "nobody lends to it", 0.3)
        prepared(machine)
        boot, lent = machine.boot(), machine.lent()
        load = Lines(machine.start("/lives", "counts", 1000000, machine.processors))
        files = Lines(machine.start("/lives", "files", "/var/tmp/home", 0, 600))
        echo = answers(machine, next(PORTS), 0, 600)
        time.sleep(4 + number % 5)
        many = confirmed(files)
        # The one that says so gets no answer, so the moment is that before it is told.
        at, seen, said = time.time(), [], None
        home.do(RESETS, 5)
        since = lambda: time.time() - at
        after = {"unwell": None, "stopped": None, "runs": None}
        # What the cluster says of it, each time that it says something else.
        while since() < WATCHES:
            state = machine.state()
            health = next((one["health"] for one in json.loads(vx("node", "list", "--json"))["members"] if one["name"] == home.name), "?")
            now = (state["phase"], health, (state.get("calledOff") or {}).get("why") or state.get("waiting"))
            if now != said:
                seen.append((since(), now))
                said = now
            if after["unwell"] is None and health != "alive":
                after["unwell"] = since()
            # A server that is back soon was never said to be gone. The kernel of the machine knows.
            other, code = machine.do("cat", "/proc/sys/kernel/random/boot_id", seconds=3) if state["phase"] == "running" else ("", None)
            if code == 0 and other.strip() != boot.strip():
                after["runs"] = since()
                break
            if since() > 60 and health == "alive" and state["phase"] in ("stopped", "failed"):
                after["stopped"] = since()
                break
            time.sleep(1)
        many = max(many, confirmed(files))
        for when, (phase, health, why) in seen:
            say(f"  {when:6.1f} s  the machine is {phase}, its home is {health}{f': {why}' if why else ''}")
        is_back(home, given.after)
        by_itself = after["runs"] is not None
        if by_itself:
            machine.up(120)
        if not by_itself:
            began = time.time()
            if machine.state()["phase"] != "running":
                vx("machine", "start", machine.id, check=False)
            machine.up(120)
            after["runs"] = time.time() - at
            say(f"  it is started by hand and answers {time.time() - began:.1f} s after")
        prepared(machine)
        _, missing, differ = reads_back(machine, "/var/tmp/home", many)
        other = machine.boot() != boot
        numbers = {"confirmed": many, "missing": missing, "differ": differ, "by_itself": by_itself, "runs_after": after["runs"], "said_after": after["unwell"] or 0, "other_boot": other}
        last = max(echo.back, default=at) - at
        say(f"  {number}: the power of {home.name} is cut, with {len(sum(lent.values(), []))} processors of the machine at {', '.join(lent)}. The last answer of a connection came {max(last, 0):.2f} s after. "
            f"THE MACHINE AND ITS {machine.processors} PROGRAMS ARE GONE; it runs again {after['runs']:.0f} s after the cut, {'by itself' if by_itself else 'started by hand'}, {'with a new boot of its kernel' if other else 'AS THE SAME BOOT'}. "
            f"Of {many} files that it had confirmed {missing} are missing and {differ} differ")
        echo.ends()
        for one in (load, files):
            one.process.kill()
    finally:
        machine.__exit__()
    return numbers


def home(given, say, every):
    if len(every) < 3:
        raise Stops("it takes three servers: this one, which looks on, a home and a lender")
    lives = built("lives")[0]
    say(__doc__.split("\n\n", 1)[1].strip())
    say()
    all_, times = [], given.times or 20
    for number in range(1, times + 1):
        say(f"cut {number}:")
        all_.append(once(say, every, number, lives, given))
    middle = lambda what: sorted(one[what] for one in all_)[len(all_) // 2]
    say()
    say(f"{times} cuts: the machine and what ran in it were lost {times} times. It ran again after {middle('runs_after'):.0f} s at the middle and {max(one['runs_after'] for one in all_):.0f} s at the most,")
    say(f"{sum(one['by_itself'] for one in all_)} times by itself. Of {sum(one['confirmed'] for one in all_)} files confirmed {sum(one['missing'] for one in all_)} were missing and {sum(one['differ'] for one in all_)} differed.")
    say.ends(cuts=times, machines_lost=times, ran_again_by_themselves=sum(one["by_itself"] for one in all_), ran_again_after_s_middle=f"{middle('runs_after'):.0f}", ran_again_after_s_most=f"{max(one['runs_after'] for one in all_):.0f}",
             files_confirmed=sum(one["confirmed"] for one in all_), files_missing=sum(one["missing"] for one in all_), files_differ=sum(one["differ"] for one in all_))
    return True
