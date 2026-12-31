# Processors and interrupts

Every half has all of the machine's processors. One of them is real, and the others are stand-ins.

## A stand-in

KVM drops an interrupt for a processor that it does not have. So each half has all of them. In the place of one that is away runs a stand-in: a few lines of 32-bit code in a memory slot of their own, halted until something interrupts them.

::figure bench

KVM delivers to the stand-in by its own rules. Its handler says which vector came with one `OUT`, and the half sends the same to the real processor, through home if both are away. The code is in [`standin.rs`](code:worker/vmm/src/vm/halves/standin.rs).

So the hosts' KVM needed no change. It believes that every processor is there.

## One leaves alone

A live move saves and sets all processors at once. Here one processor leaves while the others run. It is held at a point where the machine allows it, what it is at is read out, and the other half sets its own copy to the same and lets it run. In the half that it left, the stand-in takes its place.

An interrupt that crosses a processor on its way is kept until the processor is back, and given to it there.

Processors were sent over and fetched back all the time, while every write inside was checked: {{moves}}.

## When KVM fails one

A lender that cannot go on, as when its KVM fails a processor, says nothing of it and is gone. Home then takes it for lost, and does once more at home what the machine itself did to end that processor.
