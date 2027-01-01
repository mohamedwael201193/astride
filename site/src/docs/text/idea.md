# The idea

It is a live move that stops halfway, and may stay there.

A live move sends a machine's memory and then its processors to another server. For a moment both servers have a part of it. Astride stops the move there, for as long as you like, towards as many servers as you like.

## Halves

Each server runs a vmm with **all** of the machine's memory and **all** of its processors. We call it a half. Home and each other half agree, page by page, who has what. A processor runs in one half. In the others a stand-in sleeps in its place.

::figure bench

The servers that lend never speak to one another, and none of them knows that there are more. Each has one line, to home.

## What virtax gave

Astride is a fork of [virtax](https://docs.virtax.dev/), and most of what it needs was there.

| Used as it is | Added |
|---|---|
| The host module owns every mapping of a machine's memory | A memory may be in several halves: a fault waits for a page that another has, and home keeps what a page held after it gave it away |
| A move saves and sets all processors at once | One processor leaves and arrives alone while the others run |
| Workers reach each other's vmms for a move | The same way leads to those that lend, with a key for each machine |
| The cluster's rules place a machine | The seventeenth rules lend: who, how many processors, how much memory, and again after every change |
| The guest module and init | They choose which threads go away |

KVM is used as it ships. The machine runs virtax's own Linux with a few more options and a larger guest module, and its programs are told of nothing.

## Where to read on

1. [Memory](/docs/memory): who has a page, and why nobody reads an old one.
2. [Lots and losses](/docs/lots): why a server can be lost with nothing.
3. [Processors and interrupts](/docs/processors), [time](/docs/time), [disks and network](/docs/disks).
4. [Placing threads](/docs/threads), where most of the work was.

The same in pictures that move is on [how it works](/how).

In the code, read these four, all in `worker/vmm/src/vm/halves/`: [`pages.rs`](code:worker/vmm/src/vm/halves/pages.rs), [`kept.rs`](code:worker/vmm/src/vm/halves/kept.rs), [`lost.rs`](code:worker/vmm/src/vm/halves/lost.rs) and [`kept_model.rs`](code:worker/vmm/src/vm/halves/kept_model.rs).

## Work this stands on

One machine on several servers is older than this. [vNUMA](https://www.usenix.org/conference/usenix-09/vnuma-virtual-shared-memory-multiprocessor) did it on Itanium in 2009. [GiantVM](https://dl.acm.org/doi/10.1145/3381052.3381324) did it with QEMU and a changed KVM in 2020, and ScaleMP and TidalScale sold it. [FragVisor](https://dl.acm.org/doi/10.1145/3552326.3587452) moved single processors between servers in 2023, and starts again from a checkpoint when one fails.

That nobody outside may see what could still be undone is the rule of fault tolerant pairs of machines, such as [Remus](https://www.usenix.org/conference/nsdi-08/remus-high-availability-asynchronous-virtual-machine-replication) in 2008. As far as we know, in none of these does the machine go on with nothing lost when a server in the middle of it is gone.
