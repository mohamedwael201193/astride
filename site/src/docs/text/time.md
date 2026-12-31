# Time

A processor that is away must not see the clock of the server it is on.

## The clock

A processor counts time by its own counter, and each server's counter began at another moment. A lent processor is given the machine's count and not the server's, before its first step there. When that was missing once, the machine's clock went forward by nine hours and stood still: it is among [the faults we met](/docs/faults).

The guest module itself tells time by the processor's own counter. The kernel's clock is a page that is written at home on every tick, and to read it from another server is to fetch that page.

## The tick

Linux shares memory between its processors on every tick, 250 times a second. For a processor on another server each of those pages would be a trip over the network. So one that is away ticks when the module says that something is due there: a timer, or the end of a turn.

The pages that ticks are known to use are fetched before them, and the others ahead, as they followed one another the last times.

The kernel is also told that a processor there which runs a program has let go of all that the kernel shares, and to do its housekeeping elsewhere. Otherwise whoever frees something would wait until each of them has ticked.

## Timers

A lent processor that sleeps is woken for the timers that the module knows of: those that were set while it was lent, sixteen at a time. For any other it looks once a second, so one of those may be a second late.
