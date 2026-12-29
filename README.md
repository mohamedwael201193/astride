# Astride

**One virtax machine, running on two servers at once.** It can have more processors than any server you own. It can be
given another server's processors while it runs, and be whole on its own server again a moment later.

Two workers of four processors each. First virtax 0.1.25, then this fork of it:

```console
$ vx machine create debian --cpus 8 --memory 2G -- sleep infinity
error: no worker has room for the machine
  why: every worker lacks processors: worker-0 has 4 processors and the machine needs 8; ...
```
```console
$ vx machine create debian --cpus 8 --memory 2G -- sleep infinity
       Phase: running
      Worker: worker-0
  Processors: 8 of at most 8
        Lent: 4 on worker-1
```

Inside is an ordinary Linux with eight processors and one memory. A program, a thread or a lock does not know that four
of them are in another server.

[Film](@@FILM) · [Replay of a real run](@@REPLAY) · [How it works](HALVES.md) · [Everything that was
measured](worker/try/halves/results) · [virtax itself](VIRTAX.md)

## When this helps, and when it does not

A live move gives a machine another server. That needs one with room for all of it. This is for the case in which no
server has: the machine is larger than any, or each has only a few processors left.

It helps programs that compute on memory of their own. It slows down programs whose threads write the same memory, and
those that start, sleep and wake all the time. Every program below was named in this repository
[before it was run](worker/try/halves/programs), and none was left out after.

One machine on both servers did <!--speed-20--><!--/--> the work of the largest machine one server holds, when its programs only
compute for 20 seconds. That is <!--share-20--><!--/--> of what both servers do side by side. In the first 3 seconds, while everything
moves over, it is <!--speed-3--><!--/-->. Real programs do more than compute:
<!--programs--><!--/-->

Nobody has to know which kind a program is. The vmm watches what the machine's processors do and fetches them home when
it gets no more done with some away. That takes a few seconds each time, and those are in the numbers above.

## What it costs

- **If either server dies while processors are away, the machine dies.** It ends within seconds and says why, and
  can be started again from its disks. It is no kind of high availability, and two servers fail more often than one.
- A page that both servers write takes <!--crossing--><!--/--> to go there and back. Inside one server that is a
  fraction of a microsecond.
- The machine's memory crosses the network between your workers unencrypted. A key made for each machine decides who may
  be its other half, and that is all it does.
- AMD processors only, so far. Hosts whose KVM uses AVIC were not tried.

## What it does with virtax

It is a live move that stops halfway and may stay there.

- **The host module** owns every mapping of a machine's memory. That is why a page can be taken from a running machine
  without any change to KVM. It learned to have a memory in two halves.
- **The vmm** learned to let one processor go while the others run, to stand in for it, and to pass on its interrupts.
- **The cluster** learned to lend: rules, placement, API, `vx machine lend`, and the TypeScript, Python and Rust SDKs.
- **The guest module and init** keep the kernel's own work at home while processors are away.

A machine that is lent processors is captured, hibernated, resized and moved like any other. virtax brings it together,
does what was asked, and lends it its processors again.

```console
$ vx machine lend web 4      # four of another worker's processors, while it runs
$ vx machine lend web 0      # and whole again
```

## Why it is hard, in four sentences

A page may be written on one server or read on both, and every write inside the machine must obey that without the
machine noticing. AMD processors write to page tables even when they only read them, so the tables would never stop
crossing: each server keeps its own and tells the other what changed before anything else it says. KVM drops an interrupt
for a processor it does not have, so a stand-in receives it and the other server delivers it. And a Linux kernel shares
memory between its processors a thousand times a second, so all of that has to be found, and fetched before it is needed.

[HALVES.md](HALVES.md) has the design, with the file for each part.

## What was done to break it

| Tried | Came of it |
|---|---|
| Every order of messages about a page, by a program that goes through all of them on the code that runs | <!--states-->2,906,670 states<!--/-->, no old page read, nobody waits for ever |
| The order of memory between processors of both servers (message passing, store buffering, independent reads, ...) | <!--order--><!--/--> |
| Processors sent over and fetched back all the time, while every write inside is checked | <!--moves--><!--/--> |
| One of the two vmms killed at named places in its own code | <!--deaths--><!--/--> |
| New machines one after another, three jobs each | <!--soak--><!--/--> |
| The other server reset, as if its power had failed | The machine ended <!--reset--><!--/--> after the order. Started again on its own server, it had every file it had confirmed |
| Mistakes planted in this code one at a time | <!--mistakes-->25 of 25 are found by a test<!--/--> |

Reading a page that was lost with a server fails, for a program and for a disk alike. Nothing is made up.

## How it was measured

Everything above is printed by [`worker/try/halves/measure`](worker/try/halves/measure), on two AMD servers of Google
Cloud that Google was asked to keep on separate hosts (`n4d-standard-4`, 4 vCPUs each, <!--ping--><!--/--> there and back). These are
virtual servers with neighbours, so the numbers move by some percent from hour to hour. Programs were run <!--rounds--><!--/-->,
and the middle one counts, on each server alone and on both, right after each other. What it printed is in [`results`](worker/try/halves/results), and names the sources and the
program it ran.

A thousand things about larger servers, faster networks and longer days are not known.

## Try it

It needs two workers with AMD processors, KVM and one fast network. On Ubuntu 24.04:

```sh
git clone https://github.com/mohamedwael201193/astride && cd astride
./setup                                      # what the build needs, as in virtax
cargo test -p virtax-vmm --lib halves::      # the rules, in every order; needs no KVM
cargo build --release                        # then install a cluster as VIRTAX.md says
```

On a running cluster, from the worker that is the machine's home:

```sh
OTHER=root@worker-1 DISK=debian NETWORK=lab worker/try/halves/measure moves --minutes 5
```

Every worker and control node of the cluster needs this build: lending is a new rule of the cluster's state (the
fourteenth), and old and new nodes run side by side until all have it.

## Where the idea comes from

Not from here. [vNUMA](https://www.usenix.org/conference/usenix-09/vnuma-virtual-shared-memory-multiprocessor) did it on
Itanium in 2009, [GiantVM](https://dl.acm.org/doi/10.1145/3381052.3381324) with QEMU and a changed KVM in 2020, and
[FragVisor](https://dl.acm.org/doi/10.1145/3552326.3587452) moved single processors between servers in 2023. What is
tried here is to make it an ordinary feature of a platform: on the KVM that a distribution ships, over plain TCP, for a
machine that is already running and that everything else virtax does still works on.

## Based on

virtax 0.1.25, by [Boxd](https://boxd.sh), under [its license](LICENSE), which this fork keeps. All that is new is in the
commits after that release.
