# One machine on two servers: how it works

This is for whoever reads the code. The [README](README.md) says what it is for, what it gains and what it costs. Every
part named here says more in its own first lines.

## The idea in one paragraph

A live move sends a machine's memory and then its processors to another worker, and for a moment both workers have a
part of it. This stops the move there, for as long as you like. Each worker runs a vmm with all of the machine's memory
and all of its processors, and the two agree, page by page, who has what. A processor runs the machine on one side; on
the other a stand-in sleeps in its place. Processors go over and come back one by one while the others run.

```
        worker-0, the machine's home                      worker-1, the lender
  +--------------------------------------+        +--------------------------------------+
  | cpu0  cpu1  cpu2  cpu3 |  s4..s7     |        |  s0..s3  | cpu4  cpu5  cpu6  cpu7    |
  | disks, network, console              |        |  no device                            |
  | guest memory, page by page           | <----> | guest memory, page by page           |
  +--------------------------------------+  TCP   +--------------------------------------+
```

The host's KVM is used as it is. The machine runs an ordinary Linux.

## What virtax gave, and what is new

| Used as it is | Added |
|---|---|
| The host module owns every mapping of a machine's memory | It may own a memory in two halves: a fault waits for a page the other half has (`worker/kernel/zig/Apart.zig`, `c/apart.c`) |
| A move saves and sets all processors at once | One processor leaves and arrives alone, while the others run (`vm/arch/x86_64/state.rs`) |
| Workers reach each other's vmms for a move | The same way leads to a lender, with a key for each machine |
| The cluster's rules place a machine, and refuse one larger than any worker | The fourteenth rules lend: who, how many, and again after every change (`cluster/src/apply/lent.rs`) |
| The guest module and init | They keep the kernel's own work at home while processors are away (`guest/kernel/c/split.c`, `guest/init/src/lent.rs`) |

`vx machine lend MACHINE N`, the API and the three SDKs ask for it. A machine with more processors than its worker is
lent the rest without being asked.

## A page

Either one half may write a page, or both may read it. The rules are in `halves/pages.rs`, with no socket, no clock and
no memory in them, and the vmm runs those same functions. The tests go through every order in which things can happen
to a page, and check in each state that no half reads an old copy, that the page is never in two hands to write and
never in none, and that whoever waits can still be served. A second test runs every short program of both halves against
the rules and against one plain memory, and wants the same outcomes: that is what makes it x86's memory and not
something weaker. What a half sends unasked is bounded in the model; the number of writings is not.

`halves/two.rs` runs both halves in one process on real pages of the host module, and
[`litmus.c`](worker/try/halves/litmus.c) asks the same of real processors on two servers.

## Page tables

On AMD a processor walks the machine's page tables as if it wrote them. A table could never be shared to read, and the
top ones would cross all the time. So each half keeps a copy of its own of every table, a twin (`halves/twins.rs`).
Before a half says anything by which the other could learn what was done here (a page, an interrupt, a processor), it
sends what changed in its twins. A stale entry in a TLB is what x86 allows until an interrupt says otherwise, and that
interrupt comes behind the change.

## Interrupts

KVM drops an interrupt sent to a processor it does not have. So each half has all of them, and in the place of an absent
one runs a stand-in: a few lines of 32-bit code in a memory slot of their own, halted until something interrupts them.
KVM delivers to it by its own rules, the handler says its vector with one `OUT`, and the other half sends the same to
the real one (`halves/standin.rs`).

## Time

Home alone writes the machine's clock pages. The far half asks what time it is at home all along and sets its own count
right, never back for any processor (`halves/clock.rs`). Processors that are away tick together, seldom, and with the
pages a tick is known to use fetched before it (`halves/rounds.rs`). The guest module says when a timer of theirs is
due, so none waits for the next round.

## Who goes, and when

`halves/need.rs` looks ten times a second at what each processor does: how long it ran, waited for a processor, waited
for pages, and how much of it was the kernel. One goes when the machine waits for processors and it computes. It comes
home when it sleeps, when home has room, or when it mostly waits for pages. All come home when the machine as a whole
gets less than 5% more done than it did whole. The machine is then left whole for a while, longer each time.

With a processor go the pages its program used last (`halves/along.rs`), and the rest of them follow while it runs
(`halves/follows.rs`). A machine larger than its worker is shown to its kernel as two NUMA nodes, so that a program
starts and gets its memory where it is.

## When a server is lost

The two halves say something to each other all the time. Silence for 5 seconds, a closed connection or a broken word
means the other half is lost.

- **Nothing of the machine is there.** Home has it all, goes on, and is lent processors again when the cluster has some.
- **Something is.** Part of the memory is gone, and no one can say which program needs it. The machine ends, and its
  record says why. Reading a lost page fails, for a program and for a device: nothing made up reaches the disk
  (`worker/storage/src/vhost/mapped.rs`). What the machine had synced to its disks is there when it starts again.

It never goes on with memory it cannot vouch for, and it never waits without end.

## What a split machine does when asked for something else

Pausing, capturing, hibernating, resizing, moving: the vmm first brings the machine together at home, does what was
asked as virtax always did, and is lent its processors again after. So none of those paths learned about halves.

## How it is tested

| What | Where |
|---|---|
| Every order of a page's life, and every short program | `cargo test -p virtax-vmm --lib halves::pages` |
| Both halves on real pages, processors and stand-ins on KVM | `... halves -- --ignored`, as root, with the host module |
| A real Linux on three halves in one server, some of them killed, each check with a control that has to fail | `worker/try/halves/several`, and on every push by `.github/workflows/halves.yml` |
| The cluster's old states and logs still give the same state | `cargo test -p virtax-cluster` |
| Mistakes planted one at a time, each must be found | `worker/try/halves/mistakes` |
| On two real servers: speed, order of memory, moves under checks, killed vmms, a cut cable, real programs | `worker/try/halves/measure` |

What was printed is in [`worker/try/halves/results`](worker/try/halves/results).

## Work this stands on

[GiantVM](https://dl.acm.org/doi/10.1145/3381052.3381324) (VEE 2020) spread one machine's processors over servers with
QEMU and a changed KVM. [FragVisor](https://dl.acm.org/doi/10.1145/3552326.3587452) (EuroSys 2023) moves processors
between servers while the machine runs, and lets it be whole again. vNUMA did it on Itanium before both. The idea is
theirs. What is tried here is to have it as a part of a platform: with the host's KVM as it ships, plain TCP, and a
machine that is captured, hibernated and moved like any other.
