"""This fork on the three servers: a control node and a worker on each, installed as anybody installs it."""

import json
import os
import shutil
import subprocess
import tarfile
import urllib.request

from servers import LAN, Stops, fetched, until

RELEASES = "https://github.com/mohamedwael201193/astride/releases/download"


def sums(url):
    try:
        with urllib.request.urlopen(f"{url}/SHA256SUMS", timeout=60) as said:
            return {name.lstrip("*"): of for of, name in (line.split() for line in said.read().decode().splitlines() if line.strip())}
    except OSError as why:
        raise Stops(f"{url}/SHA256SUMS is not fetched: {why}") from why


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
        import shlex
        return f"set -a; . ~/vx.env; exec vx {shlex.join(map(str, words))}"

    def tried(self, *words, seconds=60):
        return self.on.do(self.words(*words) + " 2>&1", seconds)

    def __call__(self, *words, seconds=60):
        return self.on.do(self.words(*words), seconds, check=True)[0]

    def asked(self, *words, **more):
        # What comes after `--` is the machine's own command.
        at = words.index("--") if "--" in words else len(words)
        return json.loads(self(*words[:at], "--json", *words[at:], **more))
