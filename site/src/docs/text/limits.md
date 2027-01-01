# Its limits

Many programs gain nothing by being spread over several servers. Know these before you try it.

## What gains nothing

- **Threads that write the same memory all the time.** Each page goes to and fro, and a page that two servers write takes hundreds of microseconds to go there and back. The machine has such threads home, and they get what home has.
- **Programs that start processes all the time.** Starting one is work for the kernel, which all processors share.
- **Programs that tell one another something often.** Each time, all that its server changed goes home first.
- **Programs that write more than the network takes.** They are as slow as the network for a second or two, and are then brought home. Threads that are bound to a processor cannot be brought home, so the processors come home instead.

[Every program that was tried](/results#programs) is listed, those that are slower as well.

## What a machine needs

- **Its home.** That one server must not be lost, unless the machine is [kept](/docs/keep).
- **Room at home for all of its memory.** Only then does the loss of a lender cost nothing. A machine with more memory than any server can be made. It goes on without one of them if its home [puts memory away on a disk](https://github.com/mohamedwael201193/astride/blob/main/HALVES.md#going-on-without-one-of-its-servers), and ends with any of them if not. For each server that lends, home needs up to 160 MiB more.
- **Servers of one kind**: the same kernel and the same kind of processor, as a rule. One that does not fit says so, and another is asked.
- **x86-64 with KVM**, and Linux 6.17 or later.

## What is not changed

- A flush is answered before the write is on any disk. So a home without power can lose the last writes, [up to 2 GiB for each disk](https://docs.virtax.dev/internals/storage), as with virtax itself.
- After a move, a connection that the machine opened itself [leaves through its old home](https://docs.virtax.dev/build/move) for up to an hour, and can end with it.

## What was not tried

A machine on several servers together with hosts that wake a machine, or EVPN. Most of what was measured was measured on virtual servers, and some of it again on {{iron}}.

## There is a way in, and none back

Lending is a new rule of the cluster, and so every control node and worker needs this build. A cluster that has raised its rules cannot go back to virtax's own releases. Do not put this on a cluster that has to follow them.
