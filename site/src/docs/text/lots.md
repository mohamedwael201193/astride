# Lots and losses

**Nobody sees anything of a far half that home could not go on from without it.** The rest follows from that one rule.

## A lot

A far half has to show what its processors did now and then: a page they wrote, an entry of a table, an access to a device, an interrupt. Whatever shows it goes out as one message, a **lot**. For that moment its processors are held out of the machine, and the lot has

- what each of them is at, wherever in a program or in the kernel;
- what every page holds that this half has alone and that was written since the last lot.

::figure lot

Home acts on a lot whole or not at all. It lays the bytes into its own memory under the mark that the page is elsewhere, so nothing can read them there. Only then is anybody answered.

## When a server is gone

The marks are taken away, and its processors go on at home from the last lot. What they had done since is done once more, and nobody had seen it. The machine that goes on is one that could have been without any loss, with those processors held still for a moment.

The edges are what makes it hard:

- **A device is not written twice.** Each write has a number, and home does each number once.
- **What was read reads the same again.** Home keeps the last answer that each processor had from a device.
- **An interrupt that was sent and not yet taken comes again.** Home keeps every interrupt that no lot has counted.
- **A server that was only cut off runs on for seconds.** It has no way to show anybody anything: that connection is not read again, and a new one has a new key.

## When a lot goes

With anything that shows what was done there. Also once 8 MiB were written, and otherwise every 50 ms, or every half second where lots take long. That is as much as is ever done again.

A page that is written again and again is said again in part only: the lot has the words that changed and where they are.

## How long processors stand still for it

Until all that they did is written down, and no longer. As many threads as the server has processors compare and write at once. The lot is sealed and sent while the processors run again, and nothing can overtake it, as the line stays locked until it has gone.

One of them may just then wait for a page of home's, inside KVM, and that page comes over the same line. So a lot that not all come out for is given up after 2 ms and tried again 1 ms later, for up to a second.

## How long it takes

If its vmm is killed or its kernel ends the connection, home knows at once. A server that is reset or without power says nothing. After 0.4 seconds of silence, four words that did not come, it is taken for gone. Until then whoever needs one of its pages waits.

These were losses on purpose, on four separate servers, each held against a run without one:

- One server at a time, its vmm killed: {{lost}}.
- One server at a time, reset: {{reset}}.
- Two at the same moment: {{lost-two}}.
- With the kernel busy all the time: {{lost-kernel}}.

And for hours, while customers outside placed orders:

- Reset, two Intel servers: {{marathon-intel-reset}}.
- Reset, AMD servers: {{marathon-reset}}.
- Physical servers that lost their power: {{marathon-physical}}.

## Programs that are not ours

The programs of the losses above are ours, and so are their checks. These two are not.

- **A number that everybody can look up:** {{known}}. You can [let it count](/#count).
- **A database:** {{postgres}}. It is on the first page [step by step](/#database).

## A program that writes more than the line takes

It cannot run at full speed away from home and be kept whole as well. So it is slowed, and it alone: the processors that wrote the most of a lot stay out of the machine until the line has taken it. The machine gains nothing by having such a program there, and brings it home, where it has its full speed again.

## If home is lost

By itself, virtax starts the machine again from its disks once that server is back. {{home}}.

[`vx machine keep`](/docs/commands) does not wait for that. It takes points of the machine while it runs. Once the cluster says that the home is dead, the machine goes on from the last point on another server, in the middle of what its programs did, and its public ports and hosts are sent there: {{goes-back}}.

What was done since that point is done again, and connections have to be made once more. So this is for what computes.

With `--hold` connections go on too. What the machine sends to other servers waits at its home until a point has it, so nobody has heard anything that is taken back. Then the machine need not wait until the cluster is sure either: it goes on once its home has said nothing for 3 seconds, under the address that it had. {{held}}.

That is not free: an answer waits for the next point.

To take a home out of service, move the machine off it first with `vx node drain`. {{replaced}}.
