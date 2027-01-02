"""What `./kill-it` does, once it is known that this computer can."""

import argparse
import contextlib
import fcntl
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import cluster
import deaths
from servers import IMAGE, IMAGE_SUM, Ends, Seeds, Server, Stops, fetched, free_port, ssh_config, store, switch, until

BEGAN = time.monotonic()
# The cluster itself calls a server dead after so many seconds. A client that hears nothing for longer has gained nothing.
SILENT_MOST = 30


def says(what):
    print(f"[{time.monotonic() - BEGAN:5.0f} s] {what}", flush=True)


def sums_up(found, too_soon):
    if too_soon:
        says(f"{'once' if too_soon == 1 else f'{too_soon} times'} a server that was well was taken for dead: that is not counted as a loss")
    print()
    for what, good, how in found:
        print(f"  {'as it should be' if good else 'NOT AS IT SHOULD BE'}   {what + ':':26}{how}")
    return all(good for _, good, _ in found)


def story(vx, servers, given, holds=lambda where: None):
    """One machine and one connection through two losses and a move, then a loss without `keep`. What came of each, for the end."""
    one, two, three = servers
    disk = vx.asked("disk", "from-image", "docker.io/library/python:3.13-slim", "--name", "python", seconds=300)["id"]
    vx("disk", "wait", disk, seconds=600)
    says("an ordinary image is a disk in the pool")
    network = vx.asked("network", "create", "--name", "between")["id"]
    small = deaths.made(vx, servers, disk, network, "client", 1, "256M", three, False)
    # Small, as it has to fit twice: another server needs room for the machine and for the point that it goes on from.
    machine = deaths.made(vx, servers, disk, network, "counts", 2 * given.cpus, "256M", one, True)
    machine.is_lent_by(two, 300)
    says(f"a machine of {machine.cpus} processors runs. Its home is {one.name}, which has {given.cpus}, and {two.name} lends it {machine.lent()[two.name]}")
    machine.begins(deaths.COUNTS, str(given.cpus))
    machine.has_programs(given.cpus)
    boot = machine.boot()
    until(60, lambda: machine.do("python3", "-c", f"import socket; socket.create_connection(('127.0.0.1', {deaths.PORT}), 2)")[1] == 0, "the program in the machine does not listen")
    client = deaths.Client(small, machine.address())
    client.goes_on(20, given.patience, "no number is confirmed")
    says(f"a client on {three.name} has one connection to it, and sends a number once the one before is on the machine's disk: {client.says()}")
    holds("lent")
    found = []

    # Its home. `keep` does not wait until it is sure that a home is dead, as going on too soon harms nobody: the connection goes
    # on all the same. But that is no loss of power, and on a computer with much to do it comes by itself. So it is said, and tried again.
    other = {one.name: two, two.name: one}
    too_soon = 0
    while True:
        home = machine.home()
        lends = other[home.name]
        machine.is_lent_by(lends, 300)
        kept = deaths.keeps(vx, machine)
        says(f"$ vx machine keep {machine.id} {kept.says}        (on {three.name})")
        away = []
        try:
            until(180, kept.is_ready, "no point of it is ready", 1)
            client.goes_on(20, given.patience, "it does not go on as it is kept", kept.is_over)
            away = machine.has_some_away(home, 20, kept.is_over)
        except Stops:
            # The machine that was asked may have been gone by then, as it went on elsewhere.
            if not kept.is_over():
                raise
        led = deaths.leader(vx)
        # From here on, and not from before: as `keep` begins, answers wait for the first points, and that is not the loss.
        before = client.begins_to_listen()
        if not kept.is_over():
            break
        too_soon += 1
        if too_soon > given.too_soon:
            raise Stops(f"{too_soon} times a server that is well was taken for dead: this computer has too much to do for three servers")
        kept.went_on(given.patience)
        now = client.goes_on(20, given.patience, "the client does not hear from it again")
        machine = kept.lets_go(given.patience).answers(given.patience, "the machine that went on does not answer")
        machine.computes(False)
        says(f"{home.name} IS WELL, and was taken for dead all the same: the machine went on, on {machine.home().name}, with the same connection ({now['confirmed']} confirmed). That is no loss of power, so once more from there")
    home.loses_power()
    says(f"{home.name}, ITS HOME, HAS NO POWER: kill -9 of its QEMU. {deaths.at_the(away, lends)}. {led} led the cluster{', and was on it' if led[-1] == home.name[-1] else ''}")
    kept.went_on(180)
    now = client.goes_on(20, given.patience, "the client does not hear from it again")
    silence = client.silence()
    machine = kept.lets_go(given.patience).answers(given.patience, "the machine that went on does not answer")
    machine.computes(False)
    same = machine.boot() == boot
    lacks = deaths.missing(machine, now["confirmed"])
    says(f"it went on, on {machine.home().name}: {'the same boot of its kernel' if same else 'ANOTHER BOOT'}, the same connection, silent for {silence:.2f} s. {now['confirmed']} confirmed, {before['confirmed']} of them before the loss, {lacks} missing")
    found.append(("its home died, kept", same and not lacks and not now["wrong"] and silence < SILENT_MOST, f"connection open, same boot, silent for {silence:.2f} s, {now['confirmed']} confirmed, {lacks} missing"))

    # One that lends: the server that was the home, once it is back.
    lends, home = home, machine.home()
    says(f"{lends.name} has its power back")
    deaths.is_back(lends, vx, given.patience)
    machine.is_lent_by(lends, 300)
    says(f"{lends.name} works again, and now it lends the machine {machine.lent()[lends.name]} processors")
    client.goes_on(20, given.patience, "it does not go on as it is lent processors")
    away = machine.has_some_away(home, 20)
    before = client.begins_to_listen()
    lends.loses_power()
    says(f"{lends.name}, WHICH LENDS, HAS NO POWER. {deaths.at_the(away, lends)}")
    until(120, lambda: machine.look(home).get("lenders") == 0, "its home does not see that the lender is gone", 1)
    machine.computes(False)
    now = client.goes_on(20, given.patience, "the client does not hear from it again")
    silence, same = client.silence(), machine.boot() == boot
    lacks = deaths.missing(machine, now["confirmed"])
    lines, wrong = machine.computed()
    says(f"it runs on, on {machine.home().name}: {'the same boot of its kernel' if same else 'ANOTHER BOOT'}, the same connection, silent for {silence:.2f} s. {now['confirmed']} confirmed, {before['confirmed']} of them before the loss, {lacks} missing. Its programs computed {lines} lines since they began, {wrong} wrong")
    found.append(("one that lends died", same and not lacks and not now["wrong"] and not wrong and silence < SILENT_MOST, f"connection open, same boot, silent for {silence:.2f} s, {now['confirmed']} confirmed, {lacks} missing, {lines} lines computed, {wrong} wrong"))

    # Nothing dies here: it moves to another server while it runs.
    says(f"{lends.name} has its power back")
    deaths.is_back(lends, vx, given.patience)
    until(180, lambda: vx.asked("node", "get", lends.name).get("health") == "alive", f"the cluster does not take {lends.name} for alive again", 1)
    client.goes_on(20, given.patience, "it does not go on")
    away, lent = machine.has_some_away(home, 20), list(machine.lent())
    before = client.begins_to_listen()
    says(f"$ vx machine move {machine.id} --to {lends.name} --wait        (from {home.name}, with its programs computing and the connection open. {deaths.at_the(away if lent else [], machine.servers[lent[0]] if lent else None)})")
    said, end = vx.tried("machine", "move", machine.id, "--to", lends.name, "--wait", seconds=given.patience)
    # Where it is, as the cluster has it, and not as the command says.
    now_on, arrived = machine.home(), end == 0 and machine.home() is lends
    machine.computes(False)
    now = client.goes_on(20, given.patience, "the client does not hear from it again", lambda: client.seen()["ended"])
    silence, same, ended = client.silence(), machine.boot() == boot, now["ended"]
    lacks = deaths.missing(machine, now["confirmed"])
    lines, wrong = machine.computed()
    came = f"{'the same boot of its kernel' if same else 'ANOTHER BOOT'}, {'the same connection' if not ended else f'THE CONNECTION ENDED: {ended}'}, its longest silence {silence:.2f} s by the client's own clock. {now['confirmed']} confirmed, {before['confirmed']} of them before, {lacks} missing. Its programs computed {lines} lines since they began, {wrong} wrong"
    if arrived:
        says(f"it runs on {now_on.name} now: {came}")
    else:
        why = " ".join(said.split())[-300:] or f"no answer within {given.patience} s"
        says(f"IT DID NOT MOVE and is on {now_on.name}. `vx machine move` ended with {end}: {why}. This release does not move a running machine here. {came}")
    found.append(("it moved while it ran", arrived and same and not ended and not lacks and not now["wrong"] and not wrong and silence < SILENT_MOST, f"{'' if arrived else 'THE MOVE DID NOT COME ABOUT; '}connection {'open' if not ended else 'ENDED'}, {'same' if same else 'ANOTHER'} boot, silent for {silence:.2f} s, {now['confirmed']} confirmed, {lacks} missing, {lines} lines computed, {wrong} wrong"))
    if ended:
        found.append(("its home died, not kept", False, "not tried, as there is no connection left to try it with"))
        return sums_up(found, too_soon)

    # As it is without `keep`.
    home = machine.home()
    says("as a control, the same machine with nobody to keep it")
    client.goes_on(20, given.patience, "it does not go on")
    client.begins_to_listen()
    ahead = client.is_ahead_by()
    home.loses_power()
    # Its QEMU is gone by now. On the client's clock that is this moment, or a little before it.
    lost = time.monotonic()
    gone = lost + ahead
    says(f"{home.name}, ITS HOME, HAS NO POWER")
    time.sleep(25)
    silent = not deaths.heard_after(client.seen(), gone)
    says(f"after 25 s the client {'has heard nothing' if silent else 'STILL HEARS FROM IT'}. {home.name} has its power back, as the machine waits for that server")
    deaths.is_back(home, vx, given.patience)
    machine.answers(300, "the machine does not start again on its home")
    anew = machine.boot() != boot
    # Nobody in the new boot knows the client's connection. It may hear so at its next try, which comes later each time, or not for
    # a long while: what counts is that no number was confirmed on it since the loss, by the time that the client noted with each.
    with contextlib.suppress(Stops):
        until(20, lambda: client.seen()["ended"], "it is open still, and nobody answers on it")
    now = client.seen()
    silent = not deaths.heard_after(now, gone)
    how = f"ended: {now['ended']}" if now["ended"] else "has nobody who answers on it"
    waited = time.monotonic() - lost
    says(f"the machine {'started anew, another boot' if anew else 'HAS THE SAME BOOT'}, and the client's connection {how}. {'No number was confirmed' if silent else 'A NUMBER WAS CONFIRMED'} in the {waited:.0f} s since the loss, by the client's own clock")
    found.append(("its home died, not kept", silent and anew, f"another boot, and the connection {how}: no number confirmed in {waited:.0f} s, as it is without `keep`" if silent and anew else f"{'another' if anew else 'THE SAME'} boot, {'no number' if silent else 'A NUMBER'} confirmed since the loss"))

    return sums_up(found, too_soon)


def taken_away(work):
    """A run that was ended in a way that it could not clean up after: what is left of it goes now."""
    for pid in work.glob("*.pid"):
        with contextlib.suppress(OSError, ValueError):
            number = int(pid.read_text())
            # That number may be another program's by now.
            if str(work).encode() in Path(f"/proc/{number}/cmdline").read_bytes():
                os.kill(number, signal.SIGKILL)
    shutil.rmtree(work, ignore_errors=True)


def free_mib():
    return next(int(line.split()[1]) // 1024 for line in Path("/proc/meminfo").read_text().splitlines() if line.startswith("MemAvailable"))


def main():
    words = argparse.ArgumentParser(prog="kill-it", add_help=True, usage="kill-it [options]")
    words.add_argument("--version", default="latest", help="the release of this fork that is installed (%(default)s)")
    words.add_argument("--releases", default=cluster.RELEASES, help=argparse.SUPPRESS)
    words.add_argument("--local", type=Path, metavar="DIR", help="once that is installed, put this build in its place: a directory with virtax-worker, virtax-vmm, virtax-control, halves, vx, bzImage, virtax_guest.ko, guest-init/ and kmod/")
    words.add_argument("--memory", type=int, metavar="MIB", help="of the two servers that the machine runs on (3584, or less if less is free, and 3072 at the least); the third, with the client, has 2432")
    words.add_argument("--cpus", type=int, default=2, help="of each server (%(default)s); the machine has twice as many")
    words.add_argument("--patience", type=int, default=600, metavar="S", help="how long a server may take to be up (%(default)s)")
    words.add_argument("--too-soon", type=int, default=5, metavar="N", help="how often a server that is well may be taken for dead, on a computer with much to do, before this gives up (%(default)s)")
    words.add_argument("--cache", type=Path, default=Path(os.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache") / "kill-it", help="where the downloads stay (%(default)s)")
    words.add_argument("--keep", action="store_true", help="leave the directory of this run, with every log, there at the end")
    words.add_argument("--hold-at", choices=["servers", "installed", "lent", "over"], help="stop there and leave the servers running, until Ctrl-C")
    given = words.parse_args()
    given.cache.mkdir(parents=True, exist_ok=True)
    lock = (given.cache / "lock").open("w")
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        says("kill-it runs here already")
        return 2
    for old in given.cache.glob("run-*"):
        taken_away(old)
    third = 2432
    given.memory = given.memory or max(3072, min(3584, (free_mib() - 1024 - third) // 2))
    takes = 2 * given.memory + third + 1024
    if free_mib() < takes:
        says(f"three servers and the rest take {takes} MiB of memory, and {free_mib()} are free")
        return 2
    if shutil.disk_usage(given.cache).free < 20 << 30:
        says(f"it takes 20 GiB of disk, and {given.cache} has {shutil.disk_usage(given.cache).free >> 30} free")
        return 2
    ending, work, servers, good = Ends(), Path(tempfile.mkdtemp(prefix="run-", dir=given.cache)), [], False
    for stops in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
        signal.signal(stops, signal.default_int_handler)

    def holds(where):
        if given.hold_at == where:
            says(f"it stops here, as it was told. The servers run: ssh -F {work}/ssh_config server-3. Ctrl-C ends them")
            signal.pause()

    try:
        says(f"three servers on this computer, {given.cpus} processors each, with {given.memory}, {given.memory} and {third} MiB of memory; its logs are in {work}")
        image = fetched(IMAGE, IMAGE_SUM, given.cache / "ubuntu-26.04.img")
        if given.version == "latest":
            given.version = cluster.latest(given.releases)
        cluster.programs(work, given.cache, given.version, given.releases)
        says(f"a Linux for them, and the release {given.version} of this fork: each is the file whose sum is written down")
        subprocess.run(["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-C", "kill-it", "-f", str(work / "key")], check=True)
        port = free_port()
        authority, seeds = store(work, ending, port), Seeds(ending)
        Server.lines = tempfile.mkdtemp(prefix="kill-it-")
        ending.all.append(lambda: shutil.rmtree(Server.lines, ignore_errors=True))
        switch(work, Server.lines, ending)
        servers += [Server(number, work, seeds, ending, third if number == 3 else given.memory, given.cpus, port, authority) for number in (1, 2, 3)]
        ssh_config(work, servers)
        for one in servers:
            # A worker keeps 20 GiB free, so the disk is large. Only what is written takes room here.
            subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-b", str(image), "-F", "qcow2", str(work / f"{one.name}.qcow2"), "64G"], check=True)
            one.begins()
        with ThreadPoolExecutor(3) as all_:
            list(all_.map(lambda one: until(given.patience, one.is_up, f"{one.name} does not come up: {one.log}", 2), servers))
        says(f"three servers run, each with Linux {servers[0].do('uname -r', check=True)[0].strip()} of its own")
        holds("servers")
        (work / "cluster.toml").write_text(cluster.cluster_file(servers, given.version, given.releases, port))
        says("$ ./virtax-install up cluster.toml")
        cluster.installs(work, servers, work / "install.log", 3 * given.patience)
        if given.local:
            cluster.puts(given.local, work, servers)
            says(f"the build in {given.local} is in the place of the release")
        vx = cluster.Vx(work, servers, servers[2])
        until(180, lambda: sum(line.count(" alive ") for line in vx.tried("node", "list")[0].splitlines()) == 3, "the three workers do not all serve", 2)
        says("it is installed: three control nodes, three workers, and a pool for the disks outside of all of them")
        holds("installed")
        good = story(vx, servers, given, holds)
        holds("over")
        return 0 if good else 1
    except Stops as why:
        says(f"IT STOPS: {why}")
        with contextlib.suppress(KeyboardInterrupt):
            holds("over")
        return 2
    except KeyboardInterrupt:
        says("interrupted")
        return 130
    finally:
        if not good:
            for one in servers:
                with contextlib.suppress(Exception):
                    (work / f"{one.name}.journal").write_text(one.do("sudo journalctl -b --no-pager -p info -u 'virtax*' -n 4000", 30)[0])
        ending.now()
        for large in [*work.glob("*.qcow2"), work / "pool"]:
            shutil.rmtree(large, ignore_errors=True) if large.is_dir() else large.unlink(missing_ok=True)
        for secret in [*work.glob("*.key"), work / "key", work / "cluster.toml", work / ".virtax-state"]:
            shutil.rmtree(secret, ignore_errors=True) if secret.is_dir() else secret.unlink(missing_ok=True)
        if good and not given.keep:
            shutil.rmtree(work, ignore_errors=True)
        elif servers:
            says(f"its logs are left in {work}")


if __name__ == "__main__":
    sys.exit(main())
