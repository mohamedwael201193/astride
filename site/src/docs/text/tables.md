# Two top tables

A kernel that guards itself against Meltdown has two top tables for each program. That was one more than we knew.

## What Meltdown changed

Before 2018 a program and the kernel were in one map of memory, and the processor alone kept the program out of the kernel's part. Meltdown read across. Since then, on a processor that needs it, a Linux kernel keeps a second top table for each program, in which nearly nothing of the kernel is. A processor in a program walks that one.

Each half keeps [a twin of every page table](/docs/memory#page-tables), so that a processor never has to ask another server while it walks. It has to know which pages are tables. We knew the first top table alone.

::figure tables

## What it did

The second top table was passed to and fro as any page is, for every step of a processor's walk. On physical servers of 2017 one page went to and fro thousands of times in a second. Threads went to the other server and were had home at once, and a count took longer on two servers than on one.

The virtual servers that we had used until then need no such guard. None of our runs had met it.

## What was changed

Both top tables of a program are known now where the machine's kernel guards itself, and each half keeps a twin of both. The story is in [the faults we met](/docs/faults), with the commit that repaired it.
