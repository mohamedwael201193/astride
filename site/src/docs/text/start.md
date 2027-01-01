# Start

You need two servers, one command to install, and an image. At the end you have a machine with more processors than either server.

## What it takes

- Two servers or more: x86-64 with KVM, Linux 6.17 or later, `ssh`, and `sudo` without a password.
- A place for the disks. It is the same pool that virtax uses, and nothing about it is changed here.
- Servers of one kind. A server lends only to one whose KVM keeps the same registers of a processor. If it does not, it says so, and another is asked.

## Install

It installs as virtax does, from this fork's own release.

```sh
curl -fsSL -o virtax-install https://github.com/mohamedwael201193/astride/releases/download/releases/0.1.29-astride.1/virtax-install-linux-x86_64
chmod +x virtax-install
./virtax-install init              # writes cluster.toml: put your servers and the pool in it
./virtax-install up cluster.toml
```

A cluster of virtax 0.1.29 is upgraded in place by the same `up`, once the two lines under `[release]` in its `cluster.toml` are those that this fork's `init` writes: `url = "https://github.com/mohamedwael201193/astride/releases/download"` and `version = "0.1.29-astride.1"`. Lending begins once the cluster has raised its rules, [an hour after its last node](https://docs.virtax.dev/setup/upgrades#rules-and-going-back). After that the cluster cannot go back to virtax's own releases, so do not put this on a cluster that has to follow them.

## Make a machine larger than a server

```sh
vx disk from-image docker.io/library/debian:trixie-slim --name debian
# it says the id of the disk: put it in $DEBIAN
vx machine create "$DEBIAN" --cpus 8 --memory 2G --wait -- sleep infinity
```

You ask for nothing else. A machine that is larger than its server is lent the rest, and the answer says by whom:

```console
$ vx machine create "$DEBIAN" --cpus 8 --memory 1024M ...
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
vx machine keep "$M" --hold --every 5
```

Now reset its home as well. The machine goes on elsewhere, with its connections open. [What that costs](/docs/keep) is worth reading first.

## Without two servers

One server is enough to see a loss. A real Linux runs on three halves, some of them are killed, and each check stands beside a control that has to fail. The halves are processes there, and not servers.

```sh
git clone https://github.com/mohamedwael201193/astride && cd astride
./try-it
```

It takes KVM, Linux 6.17 or later, 4 processors, 16 GB of memory and `sudo`.
