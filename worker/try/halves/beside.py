"""Two machines on the same servers, and a server lost under both: `measure beside`.

All else was measured with nothing beside it. Here two machines, each with as many processors
as all servers have, with homes on two servers, are on all of them at once, so that every
processor of every server has two to serve. Each program works out one long chain of numbers and
writes one line in so many to a file. How fast one machine is by itself is measured first, then
both; then a server that lends to both is reset, and at the end every line of every program has to be
the one that arithmetic says."""

import time

from goes_back import CHAIN, STEPS, chain, far
from killed import is_back
from replaced import RESETS
from servers import Machine, Stops, until


def begins_chains(machine, lines):
    for seed in range(1, machine.processors + 1):
        machine.do("sh", "-c", f"setsid perl -e '{CHAIN}' {seed} {lines} {STEPS} > /var/tmp/chain.{seed} 2>&1 < /dev/null &")


def a_second(machine, seconds):
    """How many lines a second all of its programs write together."""
    had, at = sum(far(machine) or [0]), time.time()
    time.sleep(seconds)
    now = far(machine)
    if now is None:
        raise Stops("the machine does not answer")
    return (sum(now) - had) / (time.time() - at)


def beside(given, say, every):
    if len(every) < 3:
        raise Stops("it takes three servers: two homes, and one that lends to both")
    say(__doc__.split("\n\n", 1)[1].strip())
    say()
    most, lines, numbers = sum(one.cpus for one in every), 12000, []
    reference = {seed: chain(seed, lines) for seed in range(1, most + 1)}
    for number in range(1, (given.times or 3) + 1):
        with Machine(most, given.memory, on=every[0], name="beside-1") as first:
            first.spread(len(every) - 1)
            begins_chains(first, lines)
            time.sleep(15)
            alone = a_second(first, 15)
            with Machine(most, given.memory, on=every[1], name="beside-2") as second:
                until(90, lambda: len(second.lent()) == len(every) - 1, "nobody lends to the second")
                begins_chains(second, lines)
                time.sleep(15)
                both = [a_second(one, 10) for one in (first, second)]
                boots = [one.boot() for one in (first, second)]
                lost, at = every[-1], time.time()
                lost.do(RESETS, 5)
                until(90, lambda: all(one.do("true", seconds=2)[1] == 0 for one in (first, second)) and all(lost.name not in one.lent() or time.time() - at > 45 for one in (first, second)), "one of them does not answer", 0.5)
                answered = time.time() - at
                is_back(lost, given.after)
                until(1500, lambda: all(min(far(one) or [0]) == lines for one in (first, second)), "the programs do not come to their end", 3)
                same = [one.boot() for one in (first, second)] == boots
                wrong = 0
                for one in (first, second):
                    for seed in range(1, most + 1):
                        said = one.do("cat", f"/var/tmp/chain.{seed}", seconds=60)[0].splitlines()
                        wrong += sum(a != b for a, b in zip(said, reference[seed])) + abs(len(said) - lines)
        numbers.append({"alone": alone, "both": sum(both), "same": same, "wrong": wrong})
        say(f"  {number}: one machine by itself wrote {alone:.0f} lines a second; two side by side {both[0]:.0f} and {both[1]:.0f}, together {sum(both) / alone:.2f} times that. {lost.name}, which lent to both, was reset: "
            f"both answered {answered:.1f} s after, {'neither started again' if same else 'ONE STARTED AGAIN'}, and of {2 * most * lines} lines {wrong} are wrong")
    middle = lambda what: sorted(one[what] for one in numbers)[len(numbers) // 2]
    say.ends(rounds=len(numbers), one_by_itself=f"{middle('alone'):.0f}", two_together=f"{middle('both'):.0f}", started_again=sum(not one["same"] for one in numbers), lines_wrong=sum(one["wrong"] for one in numbers), servers=len(every))
    return all(one["same"] and not one["wrong"] for one in numbers)
