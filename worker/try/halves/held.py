"""A machine's home dies with connections open to it: `measure held`.

`vx machine keep --hold` keeps a machine that runs on several servers. What it sends to others
waits at its home until another server has written down what the machine was at then. So nobody has
heard what is not there, and when the home is gone for good the machine goes on at that server,
under its own address, with nothing to take back.

A client on another server has connections open to a program in the machine. Each number that it
sends is written to a file there, the file is made to reach the disk, and only then the number
comes back, with how many it is. The client sends the next one after that. So a connection that
ends, an answer that is lost, comes twice or says another count, and a number that was confirmed
and is not in the file are all seen. Meanwhile programs compute on every processor of the machine,
the borrowed ones too, and each line that they write has to be the one that arithmetic says.

Nothing is brought home for that, nor for the points between, where what was written down begins. How much of the
time some of its processors were at other servers is looked at for a while, and the home is lost
while they are."""

import json
import os
import random
import select
import subprocess
import time

from goes_back import AWAY, BACK, CHAIN, GONE, STEPS, Kept, as_it_is, chain, far
from killed import is_back
from replaced import looks
from servers import SSH, Machine, Stops, asked, cut, named, run, tried, until

PORT, CONNECTIONS, LINES = 7070, 4, 400
# Nothing that the server sends leaves it for so long.
SILENT = "D=$(ip -o route get 1.1.1.1 | sed 's/.* dev \\([^ ]*\\).*/\\1/'); sudo setsid sh -c \"tc qdisc replace dev $D root netem loss 100%; sleep {:g}; tc qdisc del dev $D root\" > /dev/null 2>&1 < /dev/null &"
ANSWERS = f"""
import os, socket, threading
def one(c):
    c.setsockopt(6, 1, 1)
    name = c.recv(8, socket.MSG_WAITALL).decode()
    file, count = os.open("/var/tmp/said." + name, os.O_CREAT | os.O_WRONLY | os.O_APPEND), 0
    while len(said := c.recv(8, socket.MSG_WAITALL)) == 8:
        count += 1
        os.write(file, said + b"\\n")
        os.fsync(file)
        c.sendall(said + b"%08d" % count)
s = socket.create_server(("", {PORT}))
while True:
    threading.Thread(target=one, args=(s.accept()[0],), daemon=True).start()
"""
# It ends when it is told to by a file, and says all in one line.
ASKS = f"""
import json, os, socket, sys, threading, time
all_ = []
def one(name):
    did = dict(name=name, answers=0, wrong=0, longest=0.0, ended=None, took=[], at=[])
    all_.append(did)
    try:
        # What listens there may have begun only a moment ago.
        for tries in range(300):
            try:
                c = socket.create_connection((sys.argv[1], {PORT}), 30)
                break
            except ConnectionRefusedError:
                time.sleep(0.1)
        c.setsockopt(6, 1, 1)
        c.settimeout(300)
        c.sendall(b"%08d" % name)
        while not os.path.exists("/over"):
            n, began, got = did["answers"] + 1, time.time(), b""
            c.sendall(b"%08d" % n)
            while len(got) < 16:
                more = c.recv(16 - len(got))
                if not more:
                    raise OSError("it was closed")
                got += more
            took = time.time() - began
            did["wrong"] += got != b"%08d%08d" % (n, n)
            did["answers"] = n
            did["longest"] = max(did["longest"], took)
            did["took"].append(round(took, 5))
            did["at"].append(round(time.time(), 4))
    except OSError as why:
        did["ended"] = str(why)
threads = [threading.Thread(target=one, args=(i,)) for i in range({CONNECTIONS})]
[t.start() for t in threads]
[t.join() for t in threads]
print(json.dumps(all_))
"""


class Holds(Kept):
    """The product, as whoever has such a machine would run it. Nothing of its work is done here. With `goes_on` it
    keeps the machine that went on too, so what that one says first waits for another server as well."""

    def __init__(self, machine, every, goes_on=False, outside=False, rehearse=False):
        self.machine, self.began, self.goes_on = machine, time.time(), goes_on
        self.program = subprocess.Popen(["vx", "machine", "keep", machine.id, "--hold", *(["--outside"] if outside else []), *(["--rehearse"] if rehearse else []), "--every", f"{every:g}", *([] if goes_on or rehearse else ["--once"]), "--json"], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL if goes_on else subprocess.PIPE, text=True)

    def went_on(self, seconds):
        if not self.goes_on:
            return super().went_on(seconds)
        if not select.select([self.program.stdout], [], [], seconds)[0]:
            raise Stops(f"`vx machine keep` did not have it go on within {seconds} s")
        went = json.loads(self.program.stdout.readline())
        return went, time.time() - went["point_age_s"]


class ByCluster:
    """The cluster keeps it: one command tells it to and ends, and from then on nothing runs for it but the control nodes. That it went on
    is seen as anybody would see it: a machine is there that says it was this one."""

    def __init__(self, machine, outside=False):
        self.machine, self.began, self.now = machine, time.time(), machine.id
        self.program = subprocess.Popen(["vx", "machine", "keep", machine.id, "--hold", "--by-cluster", *(["--outside"] if outside else []), "--json"], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)

    def ready(self):
        if self.program.poll() is None:
            return False
        if self.program.returncode:
            raise Stops(f"`vx machine keep --by-cluster` ended with {self.program.returncode}: {self.program.communicate()[1][-400:]}")
        return Kept.ready(self)

    def went_on(self, seconds):
        end = time.time() + seconds
        while time.time() < end:
            out, code = tried("machine", "list", "--label", f"kept-from={self.machine.id}", "--json")
            try:
                there = json.loads(out)["machines"] if code == 0 else []
            except ValueError:
                # A word beside it, as that a control node does not answer just now.
                there = []
            if there:
                self.now = there[0]["id"]
                return {"now": self.now}, time.time()
            time.sleep(0.1)
        raise Stops(f"the cluster did not have it go on within {seconds} s")

    def ends(self):
        if self.program.poll() is None:
            self.program.kill()
        self.program.wait()
        tried("machine", "keep", self.now, "--let-go")


def keeps(given, machine, goes_on=False, outside=False, rehearse=False):
    """Whoever keeps the machine: the cluster itself, or a command that runs."""
    if getattr(given, "by_cluster", False):
        return ByCluster(machine, outside)
    return Holds(machine, given.each_s, goes_on, outside, rehearse)


BY_CLUSTER = "\nThe cluster itself keeps the machine: `vx machine keep --hold --by-cluster` tells it to and ends. Nothing runs for it after that but the three control nodes, and the home that is lost has one of them."


def middle(all_):
    return sorted(all_)[len(all_) // 2]


def leader():
    """The control node that leads the cluster, by its name. `vx` says it at once, and each new one as it comes."""
    asks = subprocess.Popen(["vx", "cluster", "leader", "--json"], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
    try:
        said = asks.stdout.readline() if select.select([asks.stdout], [], [], 30)[0] else ""
    finally:
        asks.kill()
        asks.wait()
    if not said.strip():
        raise Stops("no control node leads the cluster")
    return json.loads(said)["leader"]["name"]


def leads(home, every):
    """Has the control node on the home lead the cluster before the machine is kept: another one that leads is started again
    until it is the home's. On which server each of them is, by its name."""
    nodes = {one["name"]: one["at"].split(":")[0] for one in asked("node", "list")["controls"]}
    if len(nodes) < 3:
        raise Stops("with fewer than three control nodes the cluster is gone with the one that leads")
    has = {name: next(one for one in every if at in one.do("hostname -I", 10)[0].split()) for name, at in nodes.items()}
    for _ in range(40):
        if has[leader()] is home:
            return has
        # For longer than the others wait before they choose another one.
        has[leader()].do("sudo systemctl stop virtax-control; sleep 4; sudo systemctl start virtax-control", 40)
        time.sleep(3)
    raise Stops(f"the control node on {home.name} does not come to lead")


def reads(say, machine, path):
    """The words of a file in the machine. A command that is refused has read nothing, which is not an empty file: it is given again, and
    said."""
    for _ in range(50):
        out, end = machine.do("cat", path)
        if not end:
            return out.split()
        say(f"    a command into the machine was refused ({end}), and is given again")
        time.sleep(0.2)
    raise Stops(f"{path} is not read out of the machine")


def is_short(say, client, words):
    """Whether the file has not every number that this client saw confirmed, each once and in its place: if so, what it has there is said."""
    confirmed = [f"{n:08d}" for n in range(1, client["answers"] + 1)]
    if words[: len(confirmed)] == confirmed:
        return False
    at = next((n for n, (one, other) in enumerate(zip(words, confirmed)) if one != other), min(len(words), len(confirmed)))
    say(f"    NOT AS IT SHOULD BE: client {client['name']} saw {len(confirmed)} confirmed, the file has {len(words)}; the first that differs is number {at + 1}: {' '.join(words[max(0, at - 2): at + 3]) or 'nothing'}")
    return True


def once(say, every, number, given, reference):
    here, *homes = every
    home = homes[(number - 1) % len(homes) if getattr(given, "by_turns", False) else 0]
    disk = named("disk", os.environ.get("PROGRAMS_DISK", "programs"))
    machine = Machine(2 * home.cpus, given.memory, on=home, name=f"held-{number}", disk=disk)
    client, kept, other = None, None, None
    try:
        client = Machine(1, "512M", on=here, name=f"asks-{number}", disk=disk, spreads=False)
        until(120, lambda: looks(home, machine).get("lenders", 0) >= 1, "nobody lends to it", 0.3)
        for one, program in ((machine, ANSWERS), (client, ASKS)):
            one.do("python3", "-c", "import sys; open('/program.py', 'w').write(sys.argv[1])", program)
        machine.do("sh", "-c", "setsid python3 /program.py > /answers.out 2>&1 < /dev/null &")
        for seed in reference:
            machine.do("sh", "-c", f"setsid perl -e '{CHAIN}' {seed} {LINES} {STEPS} > /var/tmp/chain.{seed} 2>&1 < /dev/null &")
        # Before anything is open: what goes through a control node ends with it.
        controls = leads(home, every) if getattr(given, "leads", False) else None
        boot, address = machine.boot(), machine.address()
        asks = client.start("python3", "/program.py", address)
        # What an answer takes with nobody to keep the machine.
        time.sleep(6)
        tries = getattr(given, "rehearse", False)
        kept = keeps(given, machine, getattr(given, "kept_on", False), rehearse=tries)
        until(60, kept.ready, "no point of it is ready", 0.2)
        time.sleep(4)
        from_here = time.time()
        # One that tries it goes on by itself ten seconds after it began.
        seen, end = [], time.time() + (1 if tries else max(20, 4 * given.each_s) + random.uniform(0, given.each_s))
        while time.time() < end:
            seen.append(len(looks(home, machine).get("away", [])))
            time.sleep(0.2)
        away, spread = [], sum(map(bool, seen)) / max(len(seen), 1)
        end = time.time() + 3 * given.each_s + 5
        away = looks(home, machine).get("away", []) if tries else away
        while not away and not tries and time.time() < end:
            away = looks(home, machine).get("away", [])
        if given.cut:
            home.do(AWAY, 20)
        silent = getattr(given, "silent", 0)
        if controls:
            led = leader()
            say(f"  {led} leads the cluster, and is on {controls[led].name}{', the home that is lost now' if controls[led] is home else '. It was on the home when the machine began to be kept'}.")
        if tries:
            went, taken_at = kept.went_on(240)
            at = time.time() - went["went_on_after_s"]
        else:
            at = cut(home, given, SILENT.format(silent) if silent else GONE)
            went, taken_at = kept.went_on(240)
        other = as_it_is(machine, went)
        other.up(120)
        runs = time.time() - at
        time.sleep(15 + silent)
        two = None
        if silent or tries:
            # It is back, and nobody asked it to run what goes on elsewhere by now.
            until(60, lambda: run([*SSH, home.at, "true"], 8)[1] == 0, f"{home.name} does not speak again", 1)
            two = not until(30, lambda: not looks(home, machine), every=1)
        client.do("touch", "/over")
        said, _ = asks.communicate(timeout=330)
        all_ = json.loads(said.strip().splitlines()[-1])
        files = {one["name"]: reads(say, other, f"/var/tmp/said.{one['name']:08d}") for one in all_}
        missing = sum(is_short(say, one, files[one["name"]]) for one in all_)
        until(900, lambda: min(far(other) or [0]) == LINES, "the programs do not come to their end", 2)
        lines = {seed: other.do("cat", f"/var/tmp/chain.{seed}")[0].splitlines() for seed in reference}
        wrong = sum(one != two for seed, found in lines.items() for one, two in zip(found, reference[seed])) + sum(abs(len(found) - LINES) for found in lines.values())
        answers, ended = sum(one["answers"] for one in all_), [one["ended"] for one in all_ if one["ended"]]
        # The client is on this server and has its clock. After the loss nobody takes points any more, so nothing waits.
        before = sorted(took for one in all_ for took, when in zip(one["took"], one["at"]) if from_here < when < at) or [0]
        alone = middle([took for one in all_ for took, when in zip(one["took"], one["at"]) if when < kept.began] or [0])
        sealed, late = middle(before), before[len(before) * 95 // 100]
        # When exactly the home was gone nobody here can say. So each client's own clock does: the longest that it had no answer
        # around that time, from its last one to its next.
        heard = sorted(max((after - before for before, after in zip(one["at"], one["at"][1:]) if at - 2 < after and before < at + 5), default=999) for one in all_)
        numbers = {"open": CONNECTIONS - len(ended), "answers": answers, "bad": sum(one["wrong"] for one in all_), "missing": missing, "lines": wrong, "same": other.boot() == boot,
                   "address": other.address() == address, "waited": max(one["longest"] for one in all_), "each": sealed, "late": late, "alone": alone, "runs": runs, "two": two, "heard": heard[0], "heard_all": heard[-1], "back": at - taken_at, "away": len(away), "spread": 100 * spread}
        gone = f"says nothing to anybody for {silent:g} s and is back{', WHERE THE MACHINE STILL RUNS' if two else ', without the machine'}" if silent else f"is well and was only taken for dead{', AND STILL RUNS IT' if two else ', without the machine now'}" if tries else "is gone for good"
        say(f"  {number}: {home.name} {gone}, with {len(away)} of the machine's {machine.processors} processors at other servers, as {100 * spread:.0f}% of the time before, and {CONNECTIONS} connections open. {runs:.1f} s after, the machine answered on {other.state()['on']}, "
            f"{'with the same boot of its kernel' if numbers['same'] else 'WITH ANOTHER BOOT'} and {'the same address' if numbers['address'] else 'ANOTHER ADDRESS'}. The first client had its next answer after {heard[0]:.2f} s, and every one after {heard[-1]:.2f} s. "
            f"{numbers['open']} connections went on{'' if not ended else ' (ENDED: ' + '; '.join(ended) + ')'}: {answers} answers, {numbers['bad']} wrong, the longest after {numbers['waited']:.1f} s, and before the loss one at the middle after {1000 * sealed:.1f} ms, 19 of 20 within {1000 * late:.1f} ms, where it took {1000 * alone:.1f} ms with nobody to keep the machine; "
            f"files with a confirmed number missing: {missing}. Of {LINES * len(reference)} lines computed {wrong} wrong.")
        return numbers
    finally:
        if kept:
            kept.ends()
        for one in (client, other):
            if one:
                one.__exit__()
        run([*SSH, "-O", "exit", home.at])
        until(240, lambda: run([*SSH, home.at, "true"], 8)[1] == 0, f"{home.name} does not come back", 2)
        home.do(BACK, 60)
        is_back(home, given.after)
        machine.__exit__()
        for one in asked("point", "list")["points"]:
            if (one.get("name") or "").startswith("kept"):
                until(20, lambda one=one: tried("point", "remove", one["id"])[1] == 0, every=1)


def held(given, say, every):
    if len(every) < 2:
        raise Stops("it takes two servers: a home, and another with the client and with room for the machine once the home is gone")
    say(__doc__.split("\n\n", 1)[1].strip())
    if len(every) == 2:
        say("\nWith two servers in all, the other one lends, has the client, and is where the machine goes on.")
    if getattr(given, "kept_on", False):
        say("\nIt is kept after that too, so what it says first at the other server waits until yet another one has it.")
    if getattr(given, "rehearse", False):
        say("\nThe home loses nothing here and answers all the while: `vx machine keep --hold --rehearse` takes it for dead, to try it.")
    if getattr(given, "silent", 0):
        say("\nThe home loses nothing here: all that it sends is dropped for a while, and it goes on with the machine, as it does not know. Whoever keeps the machine takes it for gone. Then it is heard again.")
    if getattr(given, "by_turns", False):
        say(f"\nThe home is another server each time: {', '.join(one.name for one in every[1:])}, and from the beginning again. The client is on {every[0].name}.")
    if getattr(given, "by_cluster", False):
        say(BY_CLUSTER)
    say(f"\nA point every {given.each_s:g} s.")
    reference = {seed: chain(seed, LINES) for seed in range(1, 2 * every[1].cpus + 1)}
    all_ = [once(say, every, number, given, reference) for number in range(1, (given.times or 10) + 1)]
    total = lambda what: sum(one[what] for one in all_)
    good = all(one["open"] == CONNECTIONS and one["same"] and one["address"] and not one["two"] and not (one["bad"] or one["missing"] or one["lines"]) for one in all_)
    say.ends(homes_lost=len(all_), went_on=sum(one["same"] and one["address"] for one in all_), connections_open=len(all_) * CONNECTIONS, connections_went_on=total("open"), answers=total("answers"), answers_wrong=total("bad"), confirmed_missing=total("missing"),
             lines_wrong=total("lines"), a_point_every_s=f"{given.each_s:g}", an_answer_after_ms_middle=f"{1000 * middle([one['each'] for one in all_]):.1f}", not_kept_an_answer_after_ms=f"{1000 * middle([one['alone'] for one in all_]):.1f}", an_answer_after_ms_19_of_20=f"{1000 * middle([one['late'] for one in all_]):.1f}", first_heard_again_after_s_middle=f"{middle([one['heard'] for one in all_]):.2f}", all_heard_again_after_s_middle=f"{middle([one['heard_all'] for one in all_]):.2f}", all_heard_again_after_s_most=f"{max(one['heard_all'] for one in all_):.2f}", ran_again_after_s_middle=f"{middle([one['runs'] for one in all_]):.1f}",
             waited_s_middle=f"{middle([one['waited'] for one in all_]):.1f}", waited_s_most=f"{max(one['waited'] for one in all_):.1f}", processors_away=total("away"), spread_percent_middle=f"{middle([one['spread'] for one in all_]):.0f}")
    return good
