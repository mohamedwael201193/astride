# Disks and network

The devices stay at home. That is why the world outside never notices who is lost.

## At home, once

What a processor that is away reads and writes of a device is done at home, once, whatever becomes of its half. Each access has a number. If the half is lost after home did the write and before it heard so, the same processor asks again at home, and is given the answer that is there. The code is in [`devices.rs`](code:worker/vmm/src/vm/halves/devices.rs).

::figure lot

A connection from outside ends at the machine's network card, and that is at home too. When a server that lends is lost, no connection has to be made again. While home waits to be sure, an answer may be late.

## Files

Programs confirmed files with `fsync` while servers that lent were killed under them: {{files}}.

The disks themselves are in virtax's pool, and nothing about them is changed here. Virtax answers a flush before the write is in the pool, so a home without power can lose the last writes, [up to 2 GiB for each disk](https://docs.virtax.dev/internals/storage).

## Asked for something else

Pausing, capturing, hibernating, resizing, moving: the worker has the vmm bring the machine together at home first, asks for it as virtax always did, and the machine is lent its processors again after. So none of those paths had to learn about halves.

Of the things that any machine can be asked for: {{asked}}.

A machine that is lent nothing was held against the same on virtax as it was released: {{ordinary}}.
