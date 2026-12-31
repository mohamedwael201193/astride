"""A database while servers are lost: `measure postgres`.

PostgreSQL as its own project ships it, with nothing changed but how much memory it may use
and where it runs. By itself much of it stays at the machine's home, as it asks the kernel for
so much. Here all of it is bound to the processors that other servers run, so that whatever it
does is done on a server that will be lost. Its client is pgbench, which comes with it, outside
of the machine, on the server that is its home: sixteen connections that each move money
between accounts, one transaction after another. In the middle of that the one of those servers
is lost on which most of it runs at that moment. The database is not told and not started again.

What a client saw confirmed has to be there: each transaction leaves one row in a table of its
own, so there are as many rows as pgbench counted. And what was moved has to add up: the sums
of all accounts, tellers, branches and of that table are one number. At the end PostgreSQL's
own programs look through every table, index and checksum."""

import base64
import io
import os
import random
import re
import statistics
import subprocess
import tarfile
import tempfile
import time
from pathlib import Path

from killed import is_back
from replaced import RESETS, looks
from servers import SSH, Machine, Stops, cut, named, run, vx

CLIENTS, SCALE, LONG = 16, 16, 40
IMAGE = "docker.io/library/postgres:17-trixie"
BIN = "$(echo /usr/lib/postgresql/*/bin)"
BEGINS = f"""set -e; B={BIN}; install -d -o postgres -m 700 /data; install -d -o postgres /run/postgresql; as() {{ runuser -u postgres -- "$@"; }}
as $B/initdb -D /data --data-checksums --auth=trust > /dev/null; echo 'host all all all trust' >> /data/pg_hba.conf
as $B/pg_ctl -D /data -l /data/log -w -o "-c listen_addresses=* -c shared_buffers=512MB -c max_wal_size=4GB" start > /dev/null 2>&1 || {{ tail -3 /data/log; exit 1; }}
as $B/pgbench -i -q -s {SCALE} postgres > /dev/null 2>&1; as $B/psql -qAtc 'create extension amcheck' postgres; $B/postgres --version"""
SUMS = "select (select count(*) from pgbench_history), (select sum(abalance) from pgbench_accounts), (select sum(tbalance) from pgbench_tellers), (select sum(bbalance) from pgbench_branches), (select coalesce(sum(delta), 0) from pgbench_history)"
CONTROL = f"begin; delete from pgbench_history where ctid = (select ctid from pgbench_history limit 1); {SUMS}; rollback"
ENDS = f"""B={BIN}; as() {{ runuser -u postgres -- "$@"; }}; as $B/pg_amcheck --all --heapallindexed > /tmp/amcheck 2>&1; r=$?; tail -5 /tmp/amcheck; echo "amcheck $r"
as $B/pg_ctl -D /data -w stop > /dev/null; as $B/pg_checksums --check -D /data 2>&1 | grep -E 'Bad|bad|scanned'"""


def counted(out):
    """What pgbench says at its end, and for how many seconds in a row nothing was confirmed."""
    number = lambda pattern: next((float(found) for found in re.findall(pattern, out)), None)
    still = most = 0
    for tps in re.findall(r"^progress: [\d.]+ s, ([\d.]+) tps", out, re.M):
        still = still + 1 if float(tps) == 0 else 0
        most = max(most, still)
    return {"done": number(r"actually processed: (\d+)"), "failed": number(r"failed transactions: (\d+)"), "tps": number(r"^tps = ([\d.]+)") or number(r"\ntps = ([\d.]+)"),
            "broken": len(re.findall(r"aborted|could not|server closed|terminat", out)), "still": most}


def adds_up(line):
    """The rows of the history, and whether all four sums are one number."""
    words = line.strip().split("|")
    if len(words) != 5:
        return None, False
    rows, *sums = (int(word) for word in words)
    return rows, len(set(sums)) == 1


RAN_ON = 'for p in /proc/[0-9]*; do [ "$(cat $p/comm 2>/dev/null)" = postgres ] && cut -d" " -f39 $p/stat; done 2>/dev/null; true'


def there(machine, processors):
    """How many of the database's processes ran last on these processors, and how many there are."""
    ran = [int(word) for word in machine.do("sh", "-c", RAN_ON, seconds=10)[0].split() if word.isdigit()]
    return sum(one in processors for one in ran), len(ran)


class Client:
    """pgbench from the same image, with the libraries it is linked to, as a program of this server."""

    def __init__(self, machine):
        self.into = tempfile.TemporaryDirectory(prefix="pgbench-")
        out, _ = machine.do("sh", "-c", f"B={BIN}; tar chf - $B/pgbench $(ldd $B/pgbench | grep -o '/[^ ]*') 2>/dev/null | base64 -w 0", seconds=120)
        with tarfile.open(fileobj=io.BytesIO(base64.b64decode(out.strip()))) as files:
            files.extractall(self.into.name, filter="data")
        there = Path(self.into.name)
        self.words = [str(next(there.rglob("ld-linux*"))), "--library-path", ":".join(sorted({str(one.parent) for one in there.rglob("*.so*")})), str(next(there.rglob("pgbench")))]

    def begins(self, at):
        # Without -n it empties the table that has a row for each transaction.
        words = [*self.words, "-h", at, "-U", "postgres", "-c", str(CLIENTS), "-j", "2", "-T", str(LONG), "-P", "1", "-n", "postgres"]
        return subprocess.Popen(words, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)


class Database:
    """PostgreSQL in a machine, and the rows that it has to have."""

    def __init__(self, machine, only=()):
        self.machine, self.rows = machine, 0
        out, end = machine.do("sh", "-c", BEGINS, seconds=300)
        if end:
            raise Stops(f"PostgreSQL does not begin: {out.strip()[-300:]}; is POSTGRES_DISK made of {IMAGE}?")
        if only:
            # Each process of it is begun by its first one, and is bound as that is.
            out_, end = machine.do("sh", "-c", f"taskset -apc {','.join(map(str, only))} $(head -1 /data/postmaster.pid)")
            if end:
                raise Stops(f"PostgreSQL cannot be bound: {out_.strip()[-200:]}")
        self.version, self.at = out.strip().splitlines()[-1], machine.do("hostname", "-I")[0].split()[0]
        self.began = self.asks("select pg_postmaster_start_time()")

    def asks(self, words):
        return self.machine.do("sh", "-c", f"runuser -u postgres -- {BIN}/psql -qAtc \"$0\" postgres", words, seconds=60)[0].strip()

    def is_the_same(self):
        return self.asks("select pg_postmaster_start_time()") == self.began


def once(say, number, home, database, client, lost, given):
    """Forty seconds of transactions, with the loss of a server in them or none."""
    machine = database.machine
    if lost:
        machine.spread(given.lenders)
        lent = machine.lent()
        if not lent.get(lost.name):
            lost = next(one for one in given.others if lent.get(one.name))
    boot, began = machine.boot(), time.time()
    program = client.begins(database.at)
    words = "no loss"
    if lost:
        time.sleep(random.uniform(8, 18))
        if program.poll() is not None:
            say(f"  {number}: IT ENDED before the loss: {program.communicate()[0].strip()[-200:]!r}")
            return None
        before = looks(home, machine)
        # Where the kernel of the machine puts them is not known before.
        found = {name: there(machine, set(processors)) for name, processors in lent.items()}
        lost = max((one for one in given.others if one.name in found), key=lambda one: (found[one.name][0], one is lost), default=lost)
        ran, all_ = found[lost.name]
        at = time.time() - began
        cut(lost, given, RESETS)
        time.sleep(3)
        words = f"{lost.name} {'without power' if getattr(given, 'cut', None) else 'reset'} {at:.1f} s after it began with {ran} of its {all_} processes there (lenders {before.get('lenders')}, then {looks(home, machine).get('lenders')})"
    out, _ = program.communicate(timeout=LONG + 120)
    did = counted(out)
    if did["done"] is None:
        say(f"  {number}: NO END: {out.strip()[-300:]!r}")
        return None
    database.rows += int(did["done"])
    rows, is_even = adds_up(database.asks(SUMS))
    same = machine.boot() == boot and database.is_the_same()
    good = rows == database.rows and is_even and not did["failed"] and not did["broken"] and same
    say(f"  {number}: {words}: {int(did['done']):,} transactions confirmed, {did['tps']:.0f} in a second, none for {did['still']} s at the longest; {rows:,} rows of {database.rows:,}{'' if rows == database.rows else ' NOT AS MANY'}, "
        f"{'all sums are one' if is_even else 'THE SUMS DIFFER'}, {did['broken']} connections broken, {int(did['failed'] or 0)} failed, {'the same start of the database' if same else 'IT STARTED AGAIN'}")
    return {**did, "good": good, "lost": bool(lost), "ran": ran if lost else 0}


def ends(say, database):
    """The control, and PostgreSQL's own look at all it has."""
    rows, _ = adds_up(database.asks(CONTROL))
    control = rows == database.rows - 1
    say(f"\ncontrol: {'found' if control else 'NOT FOUND'}: with one row taken out by hand there are {rows:,}, one too few")
    out, _ = database.machine.do("sh", "-c", ENDS, seconds=600)
    clean = re.search(r"^amcheck 0$", out, re.M) is not None and re.search(r"[Bb]ad checksums: +0$", out, re.M) is not None
    say(f"pg_amcheck --heapallindexed and pg_checksums: {'nothing wrong' if clean else 'NOT CLEAN'}\n{out.strip()}")
    return control, clean


def made_soon(*words, seconds=40, **more):
    """A machine of all processors: the servers have room for it a moment after the one before is gone."""
    end = time.time() + seconds
    while True:
        try:
            return Machine(*words, **more)
        except Stops:
            if time.time() > end:
                raise
            time.sleep(2)


def postgres(given, say, every):
    home, given.others = every[0], every[1:]
    given.lenders, disk = len(every) - 1, named("disk", os.environ.get("POSTGRES_DISK", "postgres"))
    say(__doc__.split("\n\n", 1)[1].strip())
    one = all_ = None
    rows = []
    try:
        one = Machine(home.cpus, given.memory, on=home, disk=disk, name="pg-one")
        client, database = Client(one), Database(one)
        say(f"\n{database.version}\n\n{home.name} alone, {one.processors} processors:")
        alone = once(say, "alone", home, database, client, None, given)
        one.__exit__()
        one, all_ = None, made_soon(home.cpus * len(every), given.memory, on=home, disk=disk, name="pg-all")
        all_.spread(given.lenders)
        away = sorted(sum(all_.lent().values(), []))
        database = Database(all_, away)
        say(f"\nOne machine of {all_.processors} processors on {len(every)} servers, the database bound to {away}, which other servers run, {given.times} losses:")
        calm = once(say, "before", home, database, client, None, given)
        for number in range(1, given.times + 1):
            lost = given.others[(number - 1) % len(given.others)]
            try:
                rows.append(once(say, number, home, database, client, lost, given))
            finally:
                for server in given.others:
                    # It may run again by now, and be no worker yet.
                    if server is lost or run([*SSH, server.at, "true"], 8)[1]:
                        is_back(server, given.after)
        control, clean = ends(say, database)
    finally:
        for machine in (one, all_):
            if machine:
                machine.__exit__()
    losses = [row for row in rows if row]
    middle = lambda what: f"{statistics.median(row[what] for row in losses):.0f}" if losses else "none"
    say.ends(servers_lost=len(losses), processes_that_ran_there=sum(row["ran"] for row in losses), right_after_a_loss=sum(row["good"] for row in losses), confirmed_transactions=database.rows, connections_broken=sum(row["broken"] for row in losses), not_a_transaction_for_s_most=max((row["still"] for row in losses), default=0),
             alone_tps=f"{alone['tps']:.0f}" if alone else "none", without_a_loss_tps=f"{calm['tps']:.0f}" if calm else "none", with_a_loss_tps_middle=middle("tps"), clean="yes" if clean else "NO", control="found" if control else "NOT FOUND", servers=len(every))
    return bool(control and clean and alone and alone["good"] and calm and calm["good"] and len(losses) == given.times and all(row["good"] for row in losses))
