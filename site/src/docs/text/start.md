# Start

You need two servers, one command to install, and an image. At the end you have a machine with more processors than any of the servers has. To see its home die takes three.

## What it takes

- Two servers or more: x86-64 with KVM, Linux 6.17 or later, `ssh`, and `sudo` without a password.
- A place for the disks. It is the same pool that virtax uses, and nothing about it is changed here.
- Servers of one kind. A server lends only to one whose KVM keeps the same registers of a processor. If it does not, it says so, and another is asked.

## Install

It installs as virtax does, from this fork's own release.

```sh
curl -fsSL -o virtax-install https://github.com/mohamedwael201193/astride/releases/latest/download/virtax-install-linux-x86_64
chmod +x virtax-install
./virtax-install init              # writes cluster.toml: put your servers and the pool in it
./virtax-install up cluster.toml
```

Do this on any x86-64 Linux that reaches the servers by ssh. One of them will do. Then take this fork's own `vx`, as virtax's knows neither `lend` nor `keep`, and tell it where the cluster is:

```sh
curl -fsSL https://github.com/mohamedwael201193/astride/releases/latest/download/vx-linux-x86_64.tar.gz | tar xz
sudo install "$(find . -name vx -type f | head -1)" /usr/local/bin/vx
export VIRTAX_API=...              # the address of a control node, as in cluster.toml
export VIRTAX_API_KEY="$(cat .virtax-state/api-key)"
vx node list
```

On a new cluster a machine is lent processors at once. One of virtax 0.1.29 or 0.1.30 is upgraded in place by the same `up`, once the two lines under `[release]` in its `cluster.toml` are those that this fork's `init` writes: its own `url`, and the `version` of the newest release. Lending begins once the cluster has raised its rules, [an hour after its last node](https://docs.virtax.dev/setup/upgrades#rules-and-going-back). After that the cluster cannot go back to virtax's own releases, so do not put this on a cluster that has to follow them.

## Make a machine larger than a server

```sh
vx disk from-image docker.io/library/debian:trixie-slim --name debian
# it says the id of the disk: put it in $DEBIAN
vx machine create "$DEBIAN" --cpus 8 --memory 2G --wait -- sleep infinity
# it says the id of the machine: put it in $M
```

Ask for more processors than your largest server has, and for no more than all of them have together.

You ask for nothing else. A machine that is larger than its server is lent the rest, and the answer says by whom:

```console
$ vx machine create "$DEBIAN" --cpus 8 --memory 2G ...
       Phase: stopped → running
      Worker: worker-0
  Processors: 8 of at most 8
        Lent: 2 on worker-1, 2 on worker-2, 2 on worker-3
```

`worker-0` is its **home**. The other three **lend**.

::figure bench

## Lose a server

Reset one that lends. This stops its kernel at once, and nothing is written out or said first.

```sh
ssh worker-1 'echo b | sudo tee /proc/sysrq-trigger'
sudo halves look "$M"      # on the home, with the id of the machine: one lender less, and it runs on
```

Then the cluster lends the machine processors again.

## Lose its home

The home is the one server that the machine needs. On another computer, have it kept:

```sh
vx machine keep "$M" --hold
```

Now reset its home as well. The machine goes on elsewhere, with its connections open. [What that costs](/docs/keep) is worth reading first.

## Without two servers

One Linux computer with KVM is enough to see a home die. This begins three servers in QEMU on it, installs the fork on them as on any others, and takes the power of the machine's home while a connection is open. As a control it does the same with nobody keeping the machine.

```sh
git clone https://github.com/mohamedwael201193/astride && cd astride
./kill-it
```

It takes 4 processors, 11 GB of free memory, 20 GB of disk and about a quarter of an hour. Nothing is installed on that computer.

To look inside the engine instead: A real Linux runs on three halves, some of them are killed, and each check stands beside a control that has to fail. The halves are processes there, and not servers.

```sh
./try-it
```

It takes KVM, Linux 6.17 or later, 4 processors, 16 GB of memory and `sudo`.
