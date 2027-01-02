"""This fork on the three servers: a control node and a worker on each, installed as anybody installs it."""

import json
import os
import shlex
import shutil
import subprocess
import tarfile
import urllib.parse
import urllib.request

from servers import LAN, Stops, fetched, until

RELEASES = "https://github.com/mohamedwael201193/astride/releases/download"


def sums(url):
    try:
        with urllib.request.urlopen(f"{url}/SHA256SUMS", timeout=60) as said:
            return {name.lstrip("*"): of for of, name in (line.split() for line in said.read().decode().splitlines() if line.strip())}
    except OSError as why:
        raise Stops(f"{url}/SHA256SUMS is not fetched: {why}") from why


def latest(releases):
    """Which release is the newest: the address that `latest` leads to ends with its name."""
    try:
        with urllib.request.urlopen(f"{releases.removesuffix('/download')}/latest", timeout=60) as said:
            return urllib.parse.unquote(said.geturl()).rsplit("/", 1)[-1]
    except OSError as why:
        raise Stops(f"which release is the newest is not known: {why}") from why


def programs(work, cache, version, releases):
    """The installer and the command line of that release, each with the sum that the release says."""
    at = f"{releases}/releases/{version}"
    of, kept = sums(at), cache / version
    kept.mkdir(parents=True, exist_ok=True)
    installer = fetched(f"{at}/virtax-install-linux-x86_64", of["virtax-install-linux-x86_64"], kept / "virtax-install")
    shutil.copy(installer, work / "virtax-install")
    (work / "virtax-install").chmod(0o755)
    with tarfile.open(fetched(f"{at}/vx-linux-x86_64.tar.gz", of["vx-linux-x86_64.tar.gz"], kept / "vx.tar.gz")) as packed:
        one = next(one for one in packed if one.isfile() and one.name.split("/")[-1] == "vx")
        (work / "vx").write_bytes(packed.extractfile(one).read())
    (work / "vx").chmod(0o755)


def cluster_file(servers, version, releases, store_port):
    """What `virtax-install init` writes, with these servers and this pool in it, and nothing that is not needed."""
    key = os.urandom(20).hex()
    said = f"""[release]
url = "{releases}"
version = "{version}"

[cluster]
name_servers = ["1.1.1.1", "8.8.8.8"]
# A new cluster is on the newest rules at once.
raise_after = 0

[cluster.worker]
outside = "wan"

[cluster.worker.storage.pools.data]
store = "s3"
endpoint = "https://store.kill-it:{store_port}"
bucket = "pool"
prefix = "cluster"
region = "here"
# Each worker takes a piece of 64 GiB for itself and another as that fills. Nothing is set aside for it: what is written is all that is there.
size = "2TiB"
key = {{ id = "kill-it", secret = "{key}" }}
"""
    for one in servers:
        said += f'\n[[control]]\nname = "ctl-{one.number}"\nssh = "{one.name}"\nat = "{one.control_at}"\n'
    for one in servers:
        said += f'\n[[worker]]\nname = "{one.name}"\nssh = "{one.name}"\nat = "{one.at}"\nspare = 1\n'
    return said


def installs(work, servers, log, seconds):
    path = {**os.environ, "PATH": f"{work / 'bin'}:{os.environ['PATH']}"}
    with log.open("w") as into:
        try:
            ended = subprocess.run(["./virtax-install", "up", "cluster.toml"], cwd=work, env=path, stdin=subprocess.DEVNULL, stdout=into, stderr=subprocess.STDOUT, timeout=seconds).returncode
        except subprocess.TimeoutExpired as late:
            raise Stops(f"virtax-install has no end within {seconds} s: {log}") from late
    if ended:
        raise Stops(f"virtax-install ended with {ended}: " + " / ".join(log.read_text(errors="replace").strip().splitlines()[-4:]))


PUTS = """set -e
cd /tmp/build
systemctl stop virtax-worker virtax-storage virtax-control
pkill -x virtax-vmm || true
if [ -d kmod ]; then
    make -C kmod KERNELDIR=/lib/modules/$(uname -r)/build VIRTAX_TEST_HOOKS= modules > module.log 2>&1 || { tail -5 module.log; exit 1; }
    rmmod virtax_host || true
    at=$(dirname "$(modinfo -n virtax_host)"); rm -f "$at"/virtax_host.ko*; install -m644 kmod/virtax_host.ko "$at/"; depmod; modprobe virtax_host
fi
for one in virtax-worker virtax-vmm virtax-control halves; do [ ! -f $one ] || install -m755 $one /usr/local/bin/$one; done
at=/usr/share/virtax/guest
[ ! -f bzImage ] || install -m644 bzImage $at/bzImage
[ ! -f virtax_guest.ko ] || install -m644 virtax_guest.ko $at/assets/kernel/virtax_guest.ko
if [ -d guest-init ]; then
    sum() { ls "$1" | grep -E '^[0-9a-f]{64}$'; }
    rm -f "$at/assets/init/$(sum $at/assets/init)"; install -m644 guest-init/$(sum guest-init) $at/assets/init/; install -m755 guest-init/root $at/assets/init/root
    sed -i "s/^VIRTAX_GUEST_LIBRARY=.*/VIRTAX_GUEST_LIBRARY=$(sum guest-init)/" $at/manifest
fi
systemctl start virtax-control virtax-storage virtax-worker
"""


def puts(build, work, servers):
    """A build that is not released, in the place of what was installed."""
    if (build / "vx").exists():
        shutil.copy(build / "vx", work / "vx")
    for one in servers:
        with subprocess.Popen(["tar", "-C", str(build), "-cf", "-", "."], stdout=subprocess.PIPE) as packed:
            put = subprocess.run(one.words("rm -rf /tmp/build && mkdir /tmp/build && tar -xf - -C /tmp/build"), stdin=packed.stdout, timeout=300)
        if put.returncode:
            raise Stops(f"{build} is not copied to {one.name}")
        one.do(f"sudo bash -c {shlex.quote(PUTS)}", 600, check=True)


class Vx:
    """`vx` on one of the servers, as whoever runs the cluster has it. The key is in a file there that root alone reads."""

    def __init__(self, work, servers, on):
        self.on = on
        key = (work / ".virtax-state" / "api-key").read_text().strip()
        for one in servers:
            put = subprocess.run(one.words("sudo sh -c 'cat > /usr/local/bin/vx && chmod 755 /usr/local/bin/vx'"), stdin=(work / "vx").open("rb"), timeout=60)
            if put.returncode:
                raise Stops(f"vx is not put on {one.name}")
            said = f"VIRTAX_API={one.control_at}\nVIRTAX_API_KEY={key}\n"
            subprocess.run(one.words("umask 077; cat > ~/vx.env"), input=said, text=True, timeout=30, check=True)

    def words(self, *words):
        return f"set -a; . ~/vx.env; exec vx {shlex.join(map(str, words))}"

    def tried(self, *words, seconds=60):
        return self.on.do(self.words(*words) + " 2>&1", seconds)

    def __call__(self, *words, seconds=60):
        return self.on.do(self.words(*words), seconds, check=True)[0]

    def asked(self, *words, **more):
        # What comes after `--` is the machine's own command.
        at = words.index("--") if "--" in words else len(words)
        return json.loads(self(*words[:at], "--json", *words[at:], **more))
