"""measure answers: what an answer takes of a machine that is kept so that its connections outlive its home, beside the same
machine that nobody keeps.

A client on another server sends eight bytes and waits until they come back, again and again, on one connection and on
twenty at once. The machine does nothing else, and then it computes on all of its processors as well. Each of these is asked
three times by turns, with nobody to keep the machine and with `vx machine keep --hold`. The machine writes nothing to
its disk for an answer: `held` is the one where it does.
"""

import json
import os
import subprocess
import tempfile
import time
from pathlib import Path

from servers import Machine, Stops, named, until

PORT, SECONDS, ROUNDS = 7071, 8, 3
SAYS = f"""
import socket, threading
def one(c):
    c.setsockopt(6, 1, 1)
    while said := c.recv(8):
        c.sendall(said)
s = socket.create_server(("", {PORT}), backlog=64)
while True:
    threading.Thread(target=one, args=(s.accept()[0],), daemon=True).start()
"""
ASKS = f"""
import json, os, socket, sys, threading, time
took, wrong = [], []
def one(n):
    c = socket.create_connection((sys.argv[1], {PORT}), 20)
    c.setsockopt(6, 1, 1)
    c.settimeout(60)
    end = time.time() + {SECONDS}
    while time.time() < end:
        asked = os.urandom(8)
        began = time.perf_counter()
        c.sendall(asked)
        got = b""
        while len(got) < 8:
            got += c.recv(8 - len(got)) or sys.exit("it was closed")
        took.append(time.perf_counter() - began)
        wrong.extend([1] * (got != asked))
all_ = [threading.Thread(target=one, args=(n,)) for n in range(int(sys.argv[2]))]
[t.start() for t in all_]; [t.join() for t in all_]
took.sort()
at = lambda part: round(1000 * took[min(len(took) - 1, int(len(took) * part))], 3)
print(json.dumps([len(took), len(wrong), at(0.5), at(0.95), at(0.99), at(1)]))
"""
COMPUTES = "my $x = 1; while (1) { $x = ($x * 1103515245 + 12345) % 2147483648 }"


def asks(client, address, many):
    out, code = client.do("python3", "/asks.py", address, many, seconds=SECONDS + 90)
    if code:
        raise Stops(f"the client has no answer: {out.strip()[-200:]}")
    return json.loads(out.strip().splitlines()[-1])


def answers(given, say, every):
    say(__doc__.split("\n\n", 1)[1].strip())
    if len(every) < 3:
        raise Stops("it takes three servers: a home, one that follows it, and one with the client")
    here, home = every[0], every[1]
    found, kept = {}, None
    # An image with Python in it.
    disk = named("disk", os.environ.get("PROGRAMS_DISK", "programs"))
    with Machine(home.cpus, "1G", on=home, name="answers", disk=disk, spreads=False) as machine, Machine(1, "512M", on=here, name="asks", disk=disk, spreads=False) as client:
        for one, text, path in ((machine, SAYS, "/says.py"), (client, ASKS, "/asks.py")):
            file = Path(tempfile.mkdtemp()) / path[1:]
            file.write_text(text, encoding="utf-8")
            one.put(file)
        machine.do("sh", "-c", "setsid python3 /says.py > /dev/null 2>&1 < /dev/null &")
        address = machine.address()
        until(20, lambda: client.do("python3", "-c", f"import socket; socket.create_connection(('{address}', {PORT}), 2)")[1] == 0, "the machine's program does not listen")
        say(f"\nA machine with {home.cpus} processors and 1 GiB on {home.name}, its client on {here.name}.\n")
        for does in ("does nothing else", "computes on all processors"):
            if does.startswith("computes"):
                for _ in range(home.cpus):
                    machine.do("sh", "-c", f"setsid perl -e '{COMPUTES}' > /dev/null 2>&1 < /dev/null &")
                time.sleep(3)
            for number in range(ROUNDS):
                for is_kept in (False, True):
                    if is_kept:
                        kept = subprocess.Popen(["vx", "machine", "keep", machine.id, "--hold"], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                        time.sleep(8)
                    for many in (1, 20):
                        count, wrong, *ms = asks(client, address, many)
                        found.setdefault((does, is_kept, many), []).append((count, wrong, *ms))
                        say(f"  it {does}, {'kept' if is_kept else 'not kept'}, {many} at once: {count} answers, {wrong} wrong; ms at the middle {ms[0]:.2f}, 19 of 20 within {ms[1]:.2f}, 99 of 100 within {ms[2]:.2f}, at the most {ms[3]:.1f}")
                    if is_kept:
                        kept.send_signal(2)
                        kept.wait(60)
                        kept = None
                        time.sleep(12)
    middle = lambda does, is_kept, many, which=2: sorted(one[which] for one in found[(does, is_kept, many)])[ROUNDS // 2]
    still, busy = "does nothing else", "computes on all processors"
    total = lambda which: sum(one[which] for all_ in found.values() for one in all_)
    say.ends(answers=total(0), wrong=total(1), **{f"{name}_{'kept' if is_kept else 'not_kept'}_{many}_ms": f"{middle(does, is_kept, many):.2f}" for name, does in (("quiet", still), ("busy", busy)) for is_kept in (False, True) for many in (1, 20)})
    return total(1) == 0
