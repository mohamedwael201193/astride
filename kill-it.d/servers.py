"""The servers of `kill-it`: three virtual machines of QEMU on this computer, each with a Linux of its own, a network
between them and a way out. To lose the power of one is to end its QEMU with a signal that it cannot hear."""

import contextlib
import functools
import hashlib
import http.server
import json
import os
import shlex
import signal
import socket
import subprocess
import threading
import time
import urllib.request
from pathlib import Path

IMAGE = "https://cloud-images.ubuntu.com/releases/resolute/release-20261212/ubuntu-26.04-server-cloudimg-amd64.img"
IMAGE_SUM = "3deac6366b7ab3a2f0c60e96292362ec707ea245c8a5d3cbdff02f5afaa6f1c0"
# The servers' own network, in which nothing else is.
LAN = "192.168.77"


class Stops(Exception):
    """It cannot go on, and why."""


def until(seconds, what, why, every=0.5):
    """Waits for it, so long and no longer."""
    end = time.monotonic() + seconds
    while True:
        found = what()
        if found:
            return found
        if time.monotonic() > end:
            raise Stops(f"{why() if callable(why) else why} (waited {seconds} s)")
        time.sleep(every)


def free_port():
    with socket.socket() as one:
        one.bind(("127.0.0.1", 0))
        return one.getsockname()[1]


def fetched(url, sha256, to):
    """The file of that address with that sum: kept from one time to the next."""
    def is_it():
        if not to.exists():
            return False
        with to.open("rb") as file:
            return hashlib.file_digest(file, "sha256").hexdigest() == sha256

    if is_it():
        return to
    part = to.with_suffix(".part")
    try:
        with urllib.request.urlopen(url, timeout=60) as come, part.open("wb") as into:
            while some := come.read(1 << 20):
                into.write(some)
    except OSError as why:
        raise Stops(f"{url} is not fetched: {why}") from why
    part.rename(to)
    if not is_it():
        to.unlink()
        raise Stops(f"{url} has not the sum that is written down for it")
    return to


class Ends:
    """What was begun and has to end, the last first, however this ends."""

    def __init__(self):
        self.all = []

    def process(self, words, **more):
        # In a group of its own: whoever interrupts this tells us, and not it.
        began = subprocess.Popen(words, start_new_session=True, stdin=subprocess.DEVNULL, **more)
        self.all.append(functools.partial(ends, began))
        return began

    def now(self):
        while self.all:
            with contextlib.suppress(Exception):
                self.all.pop()()


def may_use_kvm():
    return os.access("/dev/kvm", os.R_OK | os.W_OK)


def with_kvm():
    """What stands before QEMU: nothing, or sudo that gives it the group of /dev/kvm and leaves it this user."""
    if may_use_kvm():
        return []
    return ["sudo", "-n", "setpriv", f"--reuid={os.getuid()}", f"--regid={os.getgid()}", f"--groups={os.stat('/dev/kvm').st_gid}"]


def ends(process):
    with contextlib.suppress(ProcessLookupError, PermissionError):
        os.killpg(process.pid, signal.SIGKILL)
    process.wait(20)


class Seeds:
    """What each server is told as it boots for the first time, asked by it over its network."""

    def __init__(self, ending):
        self.files = files = {}

        class Asked(http.server.BaseHTTPRequestHandler):
            def do_GET(self):
                body = files.get(self.path)
                self.send_response(200 if body is not None else 404)
                self.send_header("Content-Length", str(len(body or b"")))
                self.end_headers()
                self.wfile.write(body or b"")

            def log_message(self, *_):
                pass

        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Asked)
        self.port = self.server.server_address[1]
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        ending.all.append(self.server.shutdown)


class Server:
    # Where the connections and the switch are found: a short path, as a socket needs one.
    lines = None

    def __init__(self, number, work, seeds, ending, memory, cpus, store_port, authority):
        self.number, self.name, self.work, self.ending = number, f"server-{number}", work, ending
        self.at, self.control_at = f"{LAN}.{20 + number}", f"{LAN}.{10 + number}"
        self.memory, self.cpus, self.seeds, self.ssh_port = memory, cpus, seeds, free_port()
        self.process, self.log = None, work / f"{self.name}.console"
        key = (work / "key.pub").read_text().strip()
        mac = lambda card: f"52:54:00:77:0{card}:0{number}"
        self.mac = mac
        seeds.files[f"/{self.name}/meta-data"] = json.dumps({"instance-id": self.name, "local-hostname": self.name}).encode()
        seeds.files[f"/{self.name}/vendor-data"] = b""
        seeds.files[f"/{self.name}/network-config"] = json.dumps({"version": 2, "ethernets": {
            "wan": {"match": {"macaddress": mac(1)}, "set-name": "wan", "dhcp4": True},
            "lan": {"match": {"macaddress": mac(2)}, "set-name": "lan", "addresses": [f"{self.at}/24", f"{self.control_at}/24"], "optional": True},
        }}).encode()
        names = "\n".join([f"{LAN}.{20 + n} server-{n}" for n in (1, 2, 3)] + ["10.0.2.2 store.kill-it pool.store.kill-it"])
        seeds.files[f"/{self.name}/user-data"] = ("#cloud-config\n" + json.dumps({
            "users": [{"name": "ubuntu", "shell": "/bin/bash", "sudo": "ALL=(ALL) NOPASSWD:ALL", "ssh_authorized_keys": [key]}],
            "ca_certs": {"trusted": [authority]},
            "write_files": [{"path": "/etc/hosts", "append": True, "content": f"{names}\n"}, {"path": "/etc/cloud/cloud.cfg.d/99-hosts.cfg", "content": "manage_etc_hosts: false\n"}],
            # Nothing looks for work by itself while this is measured.
            "runcmd": [["systemctl", "disable", "--now", "unattended-upgrades", "apt-daily.timer", "apt-daily-upgrade.timer", "snapd", "snapd.socket", "multipathd"],
                       # It has done its work. At the next boot it would put a network of its own in the place of this one.
                       ["touch", "/etc/cloud/cloud-init.disabled"]],
        })).encode()

    def begins(self):
        disk = self.work / f"{self.name}.qcow2"
        card = lambda n: f"virtio-net-pci,netdev=net{n},mac={self.mac(n)}"
        self.pid = self.work / f"{self.name}.pid"
        self.pid.unlink(missing_ok=True)
        self.ending.all.append(self.loses_power)
        self.process = subprocess.Popen([
            *with_kvm(), "qemu-system-x86_64", "-pidfile", str(self.pid), "-name", f"kill-it-{self.name}", "-machine", "q35,accel=kvm", "-cpu", "host", "-smp", str(self.cpus), "-m", f"{self.memory}M",
            "-drive", f"file={disk},if=virtio,cache=writeback,discard=unmap", "-display", "none", "-serial", f"file:{self.log}", "-monitor", "none",
            "-smbios", f"type=1,serial=ds=nocloud;s=http://10.0.2.2:{self.seeds.port}/{self.name}/",
            "-netdev", f"user,id=net1,hostfwd=tcp:127.0.0.1:{self.ssh_port}-:22", "-device", card(1),
            "-netdev", f"stream,id=net2,server=off,addr.type=unix,addr.path={self.lines}/switch", "-device", f"{card(2)},host_mtu=9000",
        ], start_new_session=True, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=(self.work / f"{self.name}.qemu").open("w"))

    def words(self, command):
        # One connection for all that is asked of a server, as each new one takes it a good part of a second.
        return ["ssh", "-F", str(self.work / "ssh_config"), "-o", "ControlMaster=auto", "-o", "ControlPersist=yes", "-o", f"ControlPath={self.lines}/%n", self.name, command]

    def do(self, command, seconds=30, check=False):
        try:
            ran = subprocess.run(self.words(command), stdin=subprocess.DEVNULL, capture_output=True, text=True, errors="replace", timeout=seconds)
        except subprocess.TimeoutExpired as late:
            if check:
                raise Stops(f"{self.name}: no end of `{command[:80]}` within {seconds} s") from late
            return "", None
        if check and ran.returncode:
            raise Stops(f"{self.name}: `{command[:80]}` ended with {ran.returncode}: {(ran.stderr or ran.stdout).strip()[-400:]}")
        return ran.stdout, ran.returncode

    def start(self, command, **more):
        return subprocess.Popen(self.words(command), stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, errors="replace", **more)

    def is_up(self):
        if self.process.poll() is not None:
            raise Stops(f"QEMU ended: {(self.work / f'{self.name}.qemu').read_text().strip()[-400:]}")
        return self.do("cloud-init status --wait > /dev/null 2>&1; test -d /run/systemd/system", 240)[1] == 0

    def loses_power(self):
        """What its memory had is gone, and nothing was written out or said first."""
        at = time.time()
        with contextlib.suppress(FileNotFoundError, ProcessLookupError):
            os.kill(int(self.pid.read_text()), signal.SIGKILL)
        self.process.wait(20)
        # Nothing answers on it any more, and the server that comes back is another to it.
        subprocess.run([*self.words("")[:-2], "-O", "exit", self.name], stdin=subprocess.DEVNULL, capture_output=True, timeout=10)
        return at


def ssh_config(work, servers):
    each = "\n".join(f"Host {one.name}\n  Port {one.ssh_port}" for one in servers)
    (work / "ssh_config").write_text(f"""{each}
Host *
  HostName 127.0.0.1
  User ubuntu
  IdentityFile {work}/key
  IdentitiesOnly yes
  StrictHostKeyChecking no
  UserKnownHostsFile /dev/null
  LogLevel ERROR
  ConnectTimeout 5
  ServerAliveInterval 2
  ServerAliveCountMax 3
""")
    # virtax-install reaches the servers with whatever `ssh` is first in PATH.
    (work / "bin").mkdir(exist_ok=True)
    real = next(Path(at) / "ssh" for at in os.environ["PATH"].split(":") if (Path(at) / "ssh").exists())
    wrapper = work / "bin" / "ssh"
    wrapper.write_text(f'#!/bin/sh\nexec {real} -F {shlex.quote(str(work / "ssh_config"))} "$@"\n')
    wrapper.chmod(0o755)


def switch(work, lines, ending):
    began = ending.process(["python3", str(Path(__file__).parent / "switch.py"), f"{lines}/switch"], stderr=(work / "switch.log").open("w"))
    until(20, lambda: Path(f"{lines}/switch").exists() or began.poll() is not None, "the switch does not listen", 0.1)
    if began.poll() is not None:
        raise Stops(f"the switch ended: {(work / 'switch.log').read_text()[-300:]}")


def store(work, ending, port):
    """The pool, and who vouches for its name."""
    made = lambda *words: subprocess.run(["openssl", *words], check=True, capture_output=True, cwd=work)
    made("req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "3", "-subj", "/CN=kill-it", "-keyout", "ca.key", "-out", "ca.pem", "-addext", "basicConstraints=critical,CA:TRUE")
    made("req", "-newkey", "rsa:2048", "-nodes", "-subj", "/CN=store.kill-it", "-keyout", "store.key", "-out", "store.csr")
    (work / "names").write_text("subjectAltName=DNS:store.kill-it,DNS:*.store.kill-it\nextendedKeyUsage=serverAuth\n")
    made("x509", "-req", "-in", "store.csr", "-CA", "ca.pem", "-CAkey", "ca.key", "-CAcreateserial", "-days", "3", "-extfile", "names", "-out", "store.pem")
    began = ending.process(["python3", str(Path(__file__).parent / "store.py"), str(work / "pool"), str(port), str(work / "store.pem"), str(work / "store.key")], stderr=(work / "store.log").open("w"))

    def listens():
        if began.poll() is not None:
            raise Stops(f"the store ended: {(work / 'store.log').read_text()[-300:]}")
        with contextlib.suppress(OSError):
            socket.create_connection(("127.0.0.1", port), 1).close()
            return True

    until(20, listens, "the store does not listen", 0.1)
    return (work / "ca.pem").read_text()
