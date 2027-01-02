"""measure postgres-home: a database whose home is taken away for good while its clients work.

PostgreSQL as its own project ships it runs in a machine that is on several servers and is kept with
`vx machine keep --hold`. pgbench, which comes with it, moves money between accounts over sixteen connections from a machine on
another server. Beside them one more client has begun a transaction, written a row in it, and not said that it is to
count. In the middle of that the machine's home is gone for good, and the machine goes on at another server.

What a client saw confirmed has to be there: as many rows as pgbench counted, and the sums of all accounts, tellers,
branches and rows one number. No connection may break, and the transaction that was open all the time is ended after the
loss, by the same client on the same connection. Then PostgreSQL's own programs look through every table, index and
checksum. Each round has a new machine."""

import os
import random
import statistics
import time

import postgres
from goes_back import BACK, GONE, as_it_is
from held import BY_CLUSTER, keeps
from killed import is_back
from replaced import looks
from servers import SSH, Stops, asked, cut, named, run, tried, until

LONG = 70
OPENS = """rm -f /go /said; (echo 'create table open_ (n int); begin; insert into open_ values (1); select count(*) from open_;'; while [ ! -e /go ]; do sleep 0.2; done; echo 'insert into open_ values (2); commit; select sum(n) from open_;') |
{bin}/psql -h {at} -U postgres -qAt postgres > /said 2>&1"""


def once(say, every, number, disk, given):
    here, home = every[0], every[1]
    client = machine = other = kept = None
    try:
        machine = postgres.made_soon(home.cpus * 2, given.memory, on=home, disk=disk, name=f"bank-{number}")
        client = postgres.made_soon(1, "1G", on=here, disk=disk, name=f"clients-{number}", spreads=False)
        database = postgres.Database(machine)
        boot = machine.boot()
        opened = client.start("sh", "-c", OPENS.format(bin=postgres.BIN, at=database.at))
        until(20, lambda: client.do("cat", "/said")[0].strip() == "1", "the open transaction does not begin")
        kept = keeps(given, machine)
        until(60, kept.ready, "no point of it is ready", 0.2)
        time.sleep(3)
        began = time.time()
        program = client.start("sh", "-c", f"{postgres.BIN}/pgbench -h {database.at} -U postgres -c {postgres.CLIENTS} -j 2 -T {LONG} -P 1 -n postgres 2>&1")
        time.sleep(random.uniform(15, 30))
        away = looks(home, machine).get("away", [])
        at = cut(home, given, GONE)
        went, _ = kept.went_on(240)
        other = as_it_is(machine, went)
        other.up(120)
        out, _ = program.communicate(timeout=LONG + 200)
        client.do("touch", "/go")
        opened.wait(60)
        said = client.do("cat", "/said")[0].split()
        did = postgres.counted(out)
        if did["done"] is None:
            raise Stops(f"pgbench came to no end: {out.strip()[-300:]}")
        database.machine, database.rows = other, int(did["done"])
        rows, is_even = postgres.adds_up(database.asks(postgres.SUMS))
        same = other.boot() == boot and database.is_the_same()
        control, clean = postgres.ends(lambda *_: None, database)
        # 1 as it began, 3 as both rows of it count.
        is_ended = said == ["1", "3"]
        good = rows == database.rows and is_even and is_ended and same and clean and not did["broken"] and not did["failed"]
        say(f"  {number}: {home.name} is gone for good {at - began:.0f} s after it began, with {len(away)} of the machine's {machine.processors} processors at other servers. It went on at {other.state()['on']}: {database.rows:,} transactions confirmed, "
            f"none for {did['still']} s at the longest; {rows:,} rows{'' if rows == database.rows else ' NOT AS MANY'}, {'all sums are one' if is_even else 'THE SUMS DIFFER'}, {did['broken']} connections broken, {int(did['failed'] or 0)} failed, "
            f"the transaction that was open {'ended as it should' if is_ended else f'DID NOT END: {said}'}, {'the same start of the database' if same else 'IT STARTED AGAIN'}, pg_amcheck and pg_checksums: {'nothing wrong' if clean else 'NOT CLEAN'}")
        return {**did, "good": good, "rows": rows, "control": control, "open": is_ended, "away": len(away)}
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
        if machine:
            machine.__exit__()
        for one in asked("point", "list")["points"]:
            if (one.get("name") or "").startswith("kept"):
                until(20, lambda one=one: tried("point", "remove", one["id"])[1] == 0, every=1)


def bank(given, say, every):
    if len(every) < 3:
        raise Stops("it takes three servers: a home, one with the clients, and one where the machine goes on")
    say(__doc__.split("\n\n", 1)[1].strip() + "\n" + (BY_CLUSTER + "\n" if given.by_cluster else "") + f"\nA point every {given.each_s:g} s.\n")
    disk = named("disk", os.environ.get("POSTGRES_DISK", "postgres"))
    rows = [once(say, every, number, disk, given) for number in range(1, (given.times or 5) + 1)]
    total = lambda what: int(sum(row[what] or 0 for row in rows))
    say.ends(homes_lost=len(rows), right_after_a_loss=sum(row["good"] for row in rows), confirmed_transactions=total("done"), rows=total("rows"), connections_broken=total("broken"), open_transactions_ended=total("open"),
             not_a_transaction_for_s_most=max(row["still"] for row in rows), tps_middle=f"{statistics.median(row['tps'] for row in rows):.0f}", processors_away=total("away"), control="found" if all(row["control"] for row in rows) else "NOT FOUND", servers=len(every))
    return all(row["good"] and row["control"] for row in rows)
