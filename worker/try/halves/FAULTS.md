# What went wrong, and what was done about it

Faults of this fork, found between 28 December 2026 and 1 January 2027, before the build that is here. Each was repaired, and a test, a planted mistake or a
measure looks for it since. The words in quotes are the title of the commit. [LEDGER.md](results/LEDGER.md) has every run, by build.

## Things a run found

| What happened | Why | Repaired in |
|---|---|---|
| Losing any server ended the machine | What a lender had done and home did not know was seen by others already | "nobody sees anything of a far half that home could not go on from without it; a worker may be lost with nothing" |
| A program that wrote more than the line carries was lost with its server | It was left out of what home is told | "a program that writes more than the line takes is slowed and brought home, and no program is lost with a worker" |
| After 904 losses the machine ended | A server was killed while its part of the memory was still on its way to it, and home went on sending | "a server that dies while its part of the memory is on its way to it does not end the machine" |
| The machine's clock went forward by nine hours and stood still | A lent processor that ran before its thread had looked at its clock counted by the server's time | "a processor that comes before its thread's first look counts time as the machine does, not as the worker" |
| Once, a lock of the file system was found free while it was held, and the machine hung | A page that came back as nothing but zeros was taken for the one before it, which undid one write. That this was the cause of that one hang is an inference: the same signs, not the same event made again | "a page that leaves as zeros is forgotten like any other" |
| A processor went without a tick for four seconds | It had left before the machine's module knew of it | "a processor that left before the machine's module knew of it is not left without a tick for four seconds" |
| A lost server was noticed only after two seconds | Silence was given too long | "a server that says nothing is taken for gone after 0.4 seconds, as nothing is lost by it" |
| Real programs hardly gained | Threads were sent away without what they need, and turns were too short | "real programs with memory of their own run on other workers", "programs go whole, live where they compute, and take their memory home" |
| Restarting the worker's program on Virtax 0.1.27 with a new module failed | A tool of ours; the package is removed first now | in the lab's scripts, not here |
| A count of 90 seconds gained almost nothing on four servers, where the same program had gained for 20 seconds: 92.0 s for the primes below 10^12, against 115.2 s on one | From then on its threads gave memory back to the kernel and asked for it again, and took the lock of their program's one memory map from each other 2,000 times a second. They were had home, and the program was kept there for a minute, whatever it had done before | "init: programs on several workers keep the memory that they free, and a kind of program that did well is tried again after seconds". With C's allocator told so, it took 38.8 s and 38.6 s |
| On physical servers the machine's kernel ended a program as it was begun for the second time, every time. On Google's virtual servers the same build had begun it twenty times and nothing was seen | Our guest module is compiled by Clang against a kernel that GCC built, whose configuration promises something of its compiler that Clang keeps only in part. `preempt_disable()` in one function counted up and down in memory of the kernel's image that is freed at its start, not in the processor's own count. A kernel that guards against Meltdown takes that memory out of its map, and the write fails; elsewhere it went, unseen, into whatever was there by then | "guest module: a processor's own count is its own again" |
| Once in 30 losses, and once in a run where nothing was lost, all commands that `vx` had open in the machine were cut off at one moment. The programs, their files and the connections over the network went on | Init asks whoever called it for a sign, and gave 10 s for it. Where all of a machine's processors write as fast as they can, the one that takes in what comes for init may wait that long for a page, and init took its own lateness for the caller's | "init: a session of a machine on several workers is not closed because init itself was late". That one processor is now held up for 24 s on purpose: [with 10 s the session ends, with 25 s it goes on](late.txt), and [`late`](late) does it again |
| On physical servers of 2017 threads went to the other server and were had home at once: a count took 56 s on two of them and 49 s on one. One page went to and fro 2,843 times in a second and a half | A kernel that guards itself against Meltdown has two top tables for each program, and a processor in a program walks the second one. We knew the first alone, so the other was passed as any page is, for every step of a processor's walk. Google's servers need no such guard, so none of our runs had met it | "halves: both top tables of a program are known where the machine's kernel guards itself against Meltdown" |
| Sixteen threads of one program gained nothing on two servers of eight processors, and we had written it down as a limit | KVM's own trace showed which instruction waited, and for how long. Both servers stood still for 50 ms, some times in a second: a lot waited for a processor that waited for a page, and kept that page from coming in. The test for that allowed 300 ms. Then our own guest module: each thread that computes wrote down at every tick where its program is, on both servers, in one page. And the processors were held until a lot was sealed and sent, not only until it was made | "halves: threads of one program gain on two servers". The test allows 30 ms. The primes below 10^12 took 51 to 53 s there before, and 39 s after |
| A database had lived through seven resets, one after another, when the machine ended | Not by a loss: the home's own kernel had no memory left and ended the largest process on it. C's allocator has a place of its own for each new thread and gives little of it back, and with each server that came back home had new threads: the vmm of a machine of 4 GiB had 160 MiB of its own at first, 824 after six losses and 1,065 after ten | "the worker tells a vmm's allocator to give back what it frees": 307 MiB after the fourth loss and after the sixth, and ten losses under the database cost nothing |
| Living servers were called dead, and `vx machine keep` would have had a healthy machine go on elsewhere | We had set `dead_after` to 5 seconds to be quicker. A worker is heard about every ten | Never committed: virtax's own 30 seconds stay, and [HALVES.md](../../../HALVES.md#when-the-home-itself-dies) says why |
| A home was lost with connections open that were to live through it. All four were open on the new home, both sides said the same bytes again and again, and nothing went on | What the machine sends waits for a point. The worker let it go once it saw the point ready, by its own report, that was still on its way to the cluster. The worker was lost with that report. So a client had heard an answer that the last point the cluster knew of had not given | "vx machine keep --hold: an answer goes once the cluster has agreed that its point is ready, and not by the word of a worker that may be lost with it" |
| The second machine that was kept on a server within half a minute of another was not heard by one of its clients | A machine that has left leaves its queue there for 30 seconds, as its vmm may run for a moment yet, and leaves its address to the next one. What the next one sent came into the queue of the one before it, which no point opens any more | "a kept machine is not heard through the queue of the one that had its address before it" |
| A machine stood still for up to three seconds each time that a server came back to it, and each time that a point was taken | It was brought together page by page, though home had all of it by the last lots. And its init undid all that is set for lent processors, to set it again a second later | "vx machine keep --hold: connections live through the loss of a machine's home; ..." |
| Eight chess engines were to run on four servers, and all ran on the home. A server that was reset under them took nothing away, and the recorded games looked right | An engine with 300 MB of weights is not worth sending for some seconds, and one that writes all over 60 MB is slowed until it is home. Nobody had asked where they were until the record said it for each | "try/plug: an engine of its own that computes in little memory" |

## Things that reading the code found, and no run had met

| What could happen | Repaired in |
|---|---|
| Eleven faults in how halves talk, come home and end | "eleven faults that readers of the code found" |
| A word about a stretch of pages was taken for one about its first page | "a word about a stretch of pages is not one about its first" |
| A machine whose page tables name one another everywhere held up its lender | "a machine whose tables name one another everywhere does not hold up its lender" |
| `vx machine keep` that itself ended between the stop of the old machine and the start of the new one left a machine that nobody would start again: whoever kept it next took it for one that somebody had stopped | "vx machine keep: ...", before it was first run: the machine has a label before anything is done to it |
| A machine that was brought together and put on new servers within a tenth of a second was brought together once more: what saw its old halves end had home gather whatever halves it had by then. A test on a real Linux in one server showed it | "vmm: what ends with old halves gathers those alone, and not the new ones of the same machine" |
| A lender that refuses, or whose KVM fails a processor, ended the machine, though a dead one did not | "a lender that refuses changes nothing of the machine", "What three hostile reviews of the merged code found is repaired, each with a test" |
| A lender that was dead for good could not be drained | the same |
| Timers past the sixteenth, or set before a processor was lent, were seen to by chance | the same. On a real Linux they were 1.2 s late at the most before, and 0.8 s after |
| A thread asleep in the kernel held up every order to come home | the same |
| A second loss ended the machine if the first took more than three seconds | the same |
| The first repair of the failed lender was wrong itself: it stayed connected | the same |

## Things that are not repaired

They are what [HALVES.md](../../../HALVES.md#its-limits) calls its limits: a machine that nobody keeps needs its home to live; programs bound to lent processors that write all the time can hold up a command for
tens of seconds; the disk reading straight from memory that programs keep writing is up to hundreds of times slower; a lender that fails again and again
is asked again and again; many programs gain nothing on several servers, and some are slower.

## Faults of the measuring itself

- The store that stands in for a bucket kept all in memory and stopped at 6 GiB. It was first put down to a full disk; that was a guess, and wrong.
- A shop let in one of 1,000 customers each time it wrote its journal, so that one waited for 19 seconds.
- The tool took a half that was held up by a compiler beside it for lost, and then waited for a loss that had been.
- Virtax keeps 20 GiB of a worker's disk free. The journals of 72 million orders filled a home's disk up to that, and writes waited.
- A machine was started 0.1 s after the one before had stopped, and refused, as that one still had its place. The table of programs broke off twice.
- `waits` has a control that is not found, so nothing is taken from it.
- A new test read a page on a third server by a thread that is in no machine, microseconds after the page was written on another, and had the
  old one. Home tells every server to let go of a page and does not wait for their answers, as whatever a server hears next comes after that word:
  inside the machine nobody can tell. The test waits now until it is heard, and HALVES.md, which had said that home waits, was wrong.
