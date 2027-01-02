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
    one, two, three = servers
    disk = vx.asked("disk", "from-image", "docker.io/library/python:3.13-slim", "--name", "python", seconds=300)["id"]
    vx("disk", "wait", disk, seconds=600)
    says("an ordinary image is a disk in the pool")
    client = deaths.made(vx, servers, disk, "client", 1, "256M", three, False)
    machine = deaths.made(vx, servers, disk, "counts", 2 * given.cpus, "512M", one, True)
    machine.is_lent_by(two, 300)
    says(f"a machine of {machine.cpus} processors runs: its home is {one.name}, which has {given.cpus}, and {two.name} lends it {machine.lent()[two.name]}")
    if given.hold_at == "lent":
        signal.pause()
    return True


def main():
    words = argparse.ArgumentParser(prog="kill-it")
    words.add_argument("--version", default="0.1.29-astride.2")
    words.add_argument("--releases", default=cluster.RELEASES)
    words.add_argument("--memory", type=int, default=3584)
    words.add_argument("--cpus", type=int, default=2)
    words.add_argument("--cache", type=Path, default=Path(os.environ.get("XDG_CACHE_HOME", Path.home() / ".cache")) / "kill-it")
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
