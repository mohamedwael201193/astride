"""What `./kill-it` does, once it is known that this computer can."""

import argparse
import contextlib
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
from servers import IMAGE, IMAGE_SUM, Ends, Seeds, Server, Stops, fetched, free_port, ssh_config, store, until

BEGAN = time.monotonic()


def says(what):
    print(f"[{time.monotonic() - BEGAN:5.0f} s] {what}", flush=True)


def story(vx, servers, given):
    """One machine and one connection through two losses, then the same without `keep`. What came of each, for the end."""
    one, two, three = servers
    disk = vx.asked("disk", "from-image", "docker.io/library/python:3.13-slim", "--name", "python", seconds=300)["id"]
    vx("disk", "wait", disk, seconds=600)
    says("an ordinary image is a disk in the pool")
    network = vx.asked("network", "create", "--name", "between")["id"]
    small = deaths.made(vx, servers, disk, network, "client", 1, "256M", three, False)
    machine = deaths.made(vx, servers, disk, network, "counts", 2 * given.cpus, "512M", one, True)
    machine.is_lent_by(two, 300)
    says(f"a machine of {machine.cpus} processors runs. Its home is {one.name}, which has {given.cpus}, and {two.name} lends it {machine.lent()[two.name]}")
    machine.begins(deaths.COUNTS)
    machine.computes()
    boot = machine.boot()
    until(60, lambda: machine.do("python3", "-c", f"import socket; socket.create_connection(('127.0.0.1', {deaths.PORT}), 2)")[1] == 0, "the program in the machine does not listen")
    client = deaths.Client(small, machine.address())
    client.goes_on(50, 60, "no number is confirmed")
    says(f"a client on {three.name} has one connection to it, and sends a number once the one before is on the machine's disk: {client.says()}")
    if given.hold_at == "lent":
        signal.pause()
    found = []

    # Its home. `keep` takes one for dead that says nothing for a tenth of a second. It may, as it harms nobody: the connection
    # goes on all the same. But on a computer with much to do that comes by itself, and it is no loss of power. So it is said, and tried again.
    other = {one.name: two, two.name: one}
    too_soon = 0
    while True:
        home = machine.home()
        lends = other[home.name]
        machine.is_lent_by(lends, 300)
        says(f"$ vx machine keep {machine.id} --hold        (on {three.name})")
        kept = deaths.Kept(vx, machine)
        until(180, kept.is_ready, "no point of it is ready", 1)
        client.goes_on(20, 120, "it does not go on as it is kept")
        led = deaths.leader(vx)
        away = machine.has_some_away(20)
        before = client.begins_to_listen()
        if not kept.is_over():
            break
        too_soon += 1
        if too_soon > given.too_soon:
            raise Stops(f"{too_soon} times a server that is well said nothing for a tenth of a second and was taken for dead: this computer has too much to do for three servers")
        machine = kept.went_on(5).answers(120, "the machine that went on does not answer")
        now = client.goes_on(20, 120, "the client does not hear from it again")
        says(f"{home.name} IS WELL, but said nothing for a tenth of a second and was taken for dead: the machine went on, on {machine.home().name}, with the same connection ({now['confirmed']} confirmed). That is no loss of power, so once more from there")
    home.loses_power()
    says(f"{home.name}, ITS HOME, HAS NO POWER: kill -9 of its QEMU. {deaths.at_the(away, lends)}. {led} led the cluster{', and was on it' if led[-1] == home.name[-1] else ''}")
    machine = kept.went_on(180)
    machine.answers(120, "the machine that went on does not answer")
    now = client.goes_on(50, 120, "the client does not hear from it again")
    silence, same = client.silence(), machine.boot() == boot
    lacks = deaths.missing(machine, now["confirmed"])
    says(f"it went on, on {machine.home().name}: {'the same boot of its kernel' if same else 'ANOTHER BOOT'}, the same connection, silent for {silence:.2f} s. {now['confirmed']} confirmed, {before['confirmed']} of them before the loss, {lacks} missing")
    found.append(("its home died, kept", same and not lacks and not now["wrong"], f"connection open, same boot, silent for {silence:.2f} s, {now['confirmed']} confirmed, {lacks} missing"))

    # One that lends: the server that was the home, once it is back.
    lends, home = home, machine.home()
    says(f"{lends.name} has its power back")
    deaths.is_back(lends, vx, given.patience)
    machine.is_lent_by(lends, 300)
    says(f"{lends.name} works again, and now it lends the machine {machine.lent()[lends.name]} processors")
    client.goes_on(50, 60, "it does not go on as it is lent processors")
    away = machine.has_some_away(20)
    client.begins_to_listen()
    lends.loses_power()
    says(f"{lends.name}, WHICH LENDS, HAS NO POWER. {deaths.at_the(away, lends)}")
    until(120, lambda: machine.look().get("lenders") == 0, "its home does not see that the lender is gone", 1)
    now = client.goes_on(50, 120, "the client does not hear from it again")
    silence, same = client.silence(), machine.boot() == boot
    lacks = deaths.missing(machine, now["confirmed"])
    lines, wrong = machine.computed()
    says(f"it runs on, on {machine.home().name}: {'the same boot of its kernel' if same else 'ANOTHER BOOT'}, the same connection, silent for {silence:.2f} s. {now['confirmed']} confirmed, {lacks} missing. Its programs computed {lines} lines since they began, {wrong} wrong")
    found.append(("one that lends died", same and not lacks and not now["wrong"] and not wrong, f"connection open, same boot, silent for {silence:.2f} s, {now['confirmed']} confirmed, {lacks} missing, {lines} lines computed, {wrong} wrong"))

    # As it is without `keep`.
    says(f"{lends.name} has its power back")
    deaths.is_back(lends, vx, given.patience)
    says("as a control, the same machine with nobody to keep it")
    client.goes_on(50, 60, "it does not go on")
    client.begins_to_listen()
    home.loses_power()
    says(f"{home.name}, ITS HOME, HAS NO POWER")
    time.sleep(20)
    still = client.seen()["confirmed"]
    time.sleep(5)
    silent = client.seen()["confirmed"] == still
    says(f"after 25 s the client {'has heard nothing' if silent else 'STILL HEARS FROM IT'}. {home.name} has its power back, as the machine waits for that server")
    deaths.is_back(home, vx, given.patience)
    machine.answers(300, "the machine does not start again on its home")
    anew = machine.boot() != boot
    ended = until(300, lambda: client.seen()["ended"], "the connection does not end")
    says(f"the machine {'started anew, another boot' if anew else 'HAS THE SAME BOOT'}, and the connection ended: {ended}. Silent for {client.silence():.0f} s")
    found.append(("its home died, not kept", silent and anew, f"connection ended, another boot, silent for {client.silence():.0f} s: as it is without `keep`"))

    if too_soon:
        says(f"{too_soon} times a server that was well was taken for dead: this computer had much to do")
    print()
    for what, good, how in found:
        print(f"  {'as it should be' if good else 'NOT AS IT SHOULD BE'}   {what + ':':26}{how}")
    return all(good for _, good, _ in found)


def main():
    words = argparse.ArgumentParser(prog="kill-it")
    words.add_argument("--version", default="0.1.29-astride.2")
    words.add_argument("--releases", default=cluster.RELEASES)
    words.add_argument("--memory", type=int, default=3584)
    words.add_argument("--cpus", type=int, default=2)
    words.add_argument("--cache", type=Path, default=Path(os.environ.get("XDG_CACHE_HOME", Path.home() / ".cache")) / "kill-it")
    words.add_argument("--patience", type=int, default=420)
    words.add_argument("--too-soon", type=int, default=5)
    words.add_argument("--hold-at", choices=["servers", "installed", "lent", "over"])
    given = words.parse_args()
    given.cache.mkdir(parents=True, exist_ok=True)
    ending, work = Ends(), Path(tempfile.mkdtemp(prefix="run-", dir=given.cache))
    for stops in (signal.SIGTERM, signal.SIGHUP):
        signal.signal(stops, signal.default_int_handler)
    try:
        says(f"everything of this run is in {work}")
        image = fetched(IMAGE, IMAGE_SUM, given.cache / "ubuntu-26.04.img")
        cluster.programs(work, given.cache, given.version, given.releases)
        says(f"the servers' Linux and the release {given.version} are here, each with the sum that is written down for it")
        subprocess.run(["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-C", "kill-it", "-f", str(work / "key")], check=True)
        port = free_port()
        authority, seeds = store(work, ending, port), Seeds(ending)
        Server.lan_port = free_port()
        servers = [Server(number, work, seeds, ending, given.memory, given.cpus, port, authority) for number in (1, 2, 3)]
        ssh_config(work, servers)
        for one in servers:
            subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-b", str(image), "-F", "qcow2", str(work / f"{one.name}.qcow2"), "64G"], check=True)
            one.begins()
        with ThreadPoolExecutor(3) as all_:
            list(all_.map(lambda one: until(420, one.is_up, f"{one.name} does not come up: {one.log}", 2), servers))
        says(f"three servers run: {servers[0].do('uname -r; nproc')[0].split()}")
        if given.hold_at == "servers":
            signal.pause()
        (work / "cluster.toml").write_text(cluster.cluster_file(servers, given.version, given.releases, port))
        cluster.installs(work, servers, work / "install.log", 1500)
        says("this fork is installed on them")
        vx = cluster.Vx(work, servers, servers[2])
        if given.hold_at == "installed":
            signal.pause()
        found = story(vx, servers, given)
        if given.hold_at == "over":
            signal.pause()
        return 0 if found else 1
    except Stops as why:
        says(f"IT STOPS: {why}")
        return 2
    except KeyboardInterrupt:
        says("interrupted")
        return 130
    finally:
        ending.now()


if __name__ == "__main__":
    sys.exit(main())
