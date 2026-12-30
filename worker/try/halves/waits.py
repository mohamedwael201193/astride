"""What programs wait for that lose by being on several servers: `measure waits`.

A program with its own memory should lose nothing. Here the last of the servers that
lend writes down each page that a processor there waited for, and for how long, while a
queue of real programs runs on all of them for its first seconds; and the machine's own
kernel then says what each of these pages is. Writing that down makes all of it slower,
so the shares are what counts and no time of a program is taken from here."""

import collections
import os
import re
import tempfile
import time
from pathlib import Path

from servers import HERE, Machine, Stops, built, named

CONF = "/etc/systemd/system/virtax-worker.service.d/waits.conf"
SAYS = "[Service]\\nEnvironment=VIRTAX_LOG=info,virtax_vmm::vm::halves::memory=trace"
QUEUES = ["python-jobs", "zstd-jobs", "7zip-jobs", "povray-jobs"]
# The pages waited for most are enough: the rest is said as such.
MOST = 6000
OWN = "each processor's own"
WORDS = {
    "free": "pages without use: what one program gave back is given to the next, on another server",
    OWN: "what the kernel keeps for each processor: its queue of threads, its counts, its timers",
    "slab": "small things of the kernel's: threads, files, sockets",
    "programs": "the programs' own memory",
    "files": "files that are in memory: the programs' code, and what they read and write",
}


def starts_again(server, logs):
    """The worker of that server, with these words in its log or none: the spare vmms, begun
    with those of before, go with it."""
    writes = f"printf '{SAYS}\\n' | sudo tee {CONF} > /dev/null" if logs else f"sudo rm -f {CONF}"
    out, code = server.do(f"sudo mkdir -p $(dirname {CONF}); {writes}; sudo systemctl daemon-reload; sudo systemctl stop virtax-worker; sudo pkill -x virtax-vmm; sleep 1; sudo systemctl start virtax-worker", 60)
    if code != 0:
        raise Stops(f"the worker of {server.name} does not start again: {out}")
    time.sleep(8)


def waited(last):
    """For each page how often it was waited for there and for how many ms in all: from the
    log of the vmm there that wrote most since this machine was made."""
    out, _ = last.do("sudo find /run/virtax/vmm -name '*.log' -newer /tmp/waits-from -printf '%s %p\\n' | sort -rn | head -1 | cut -d' ' -f2 | xargs -r sudo cat", 120)
    pages = collections.defaultdict(lambda: [0, 0.0])
    for page, took in re.findall(r" came page=(\d+) need=\w+ took=(\d+)", re.sub(r"\x1b\[[0-9;]*m", "", out)):
        pages[int(page)][0] += 1
        pages[int(page)][1] += int(took) / 1000
    return pages


def of(program, given, say, every):
    last, most = every[-1], every[0].cpus * len(every)
    is_real = program != "control"
    last.do("touch /tmp/waits-from")
    files = [HERE / "programs", HERE / "pages_inside.py"] if is_real else built("rate")
    with Machine(most, given.memory, on=every[0], disk=named("disk", os.environ.get("PROGRAMS_DISK", "programs")), files=files) as machine:
        machine.spread(len(every) - 1)
        if is_real:
            machine.do("sh", "/programs", "touch", seconds=600)
        before = waited(last)
        words = ["sh", "/programs", program, most] if is_real else ["/rate", most, given.each]
        machine.do("timeout", given.each, *words, seconds=given.each + 30)
        pages = waited(last)
        for page, (times, ms) in before.items():
            pages[page][0] -= times
            pages[page][1] -= ms
        all_ = sum(ms for _, ms in pages.values())
        if not is_real:
            return all_, {}
        chosen = sorted(pages, key=lambda page: -pages[page][1])[:MOST]
        asks = Path(tempfile.mkdtemp()) / "waited"
        asks.write_text("".join(f"{page:x}\n" for page in chosen))
        machine.put(asks)
        out, code = machine.do("python3", "/pages_inside.py", "/waited", seconds=120)
        if code != 0:
            raise Stops(f"the machine does not say what its pages are: {out[-300:]}")
        kinds = collections.Counter()
        for page, kind in (line.split(" ", 1) for line in out.splitlines()):
            kinds[kind] += pages[int(page, 16)][1]
        kinds["not looked at"] = all_ - sum(kinds.values())
        return all_, kinds


def waits(given, say, every):
    last, programs = every[-1], given.only or QUEUES
    say(__doc__.split("\n\n", 1)[1].strip())
    say(f"\nThe first {given.each} s of each; what {last.name} waited for, all of its processors together. The control is a program that computes on 16 KiB of its own.\n")
    numbers, shares = {}, collections.Counter()
    starts_again(last, True)
    try:
        least, _ = of("control", given, say, every)
        say(f"control: {least / 1000 / given.each:.3f} s of waiting in a second")
        for program in programs:
            # What the machine before had is given back a few seconds after it is gone.
            time.sleep(15)
            all_, kinds = of(program, given, say, every)
            say(f"{program}: {all_ / 1000 / given.each:.2f} s of waiting in a second, of {last.cpus} at the most")
            for kind, ms in kinds.most_common():
                say(f"    {100 * ms / (all_ or 1):5.1f}%  {kind}{f' ({WORDS[kind]})' if kind in WORDS else ''}")
                shares[kind] += ms / (all_ or 1)
            numbers[f"{program}_waits_s_in_a_second"] = f"{all_ / 1000 / given.each:.2f}"
    finally:
        starts_again(last, False)
    kernel = 100 * (len(programs) - shares["programs"] - shares["files"] - shares["not looked at"]) / len(programs)
    say(f"\nOf all waiting {kernel:.0f}% is for what the machine's kernel shares among its processors, and {100 * shares['programs'] / len(programs):.0f}% for memory of the programs.")
    good = least / 1000 / given.each < 0.25 * min(map(float, numbers.values()))
    say(f"The control is {'found' if good else 'NOT FOUND'}: what computes on memory of its own waits for next to nothing.")
    say.ends(**numbers, kernel_percent=f"{kernel:.0f}", programs_percent=f"{100 * shares['programs'] / len(programs):.0f}", free_percent=f"{100 * shares['free'] / len(programs):.0f}",
             own_percent=f"{100 * shares[OWN] / len(programs):.0f}", control="found" if good else "NOT FOUND")
    return good
