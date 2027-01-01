# Runs of `marathon` that ended before their time

They are in no sum but that of [the ledger](../LEDGER.md), which counts every run there was, and says so. Each is here as it was written.

- `h1`, 29 December 2026: one server with 16 processors, all four halves in it. After 1,299 losses and 41,036,692 confirmed orders one half did not begin again, as its
  port was taken by another connection at that moment, and the tool gave up. The machine ran on: its journals, read a minute later, had 49,421,572 orders, none twice and none
  missing. The tool begins such a half again since.
- `h2`, 29 December 2026, the same server: after 904 losses and 42,271,600 confirmed orders **the machine ended, and that was a fault of this fork**. A half was killed while its
  part of the memory was on its way to it, and home went on sending there. Repaired in "a server that dies while its part of the memory is on its way to it does not end the
  machine", with a test that ends the machine without the repair.
- `h4`, 29 December 2026, the same server: after 811 losses and 33,410,124 confirmed orders the tool gave up. A program was being built beside it on all processors, home took a half
  that had said nothing for 0.4 seconds for lost, as it is to, and the tool then killed that one and waited for a loss that had been. The machine ran on: its journals, read
  later, had 41,543,572 orders, none twice and none missing. The tool counts such a half apart since (`taken_for_lost`).
- `L1`, `N2` and `N4`, 29 December 2026, one server: after 4,584, 57 and 57 losses nobody was answered any more. The machine was well and its programs waited for its disk. The
  store that stands in for a bucket on that server keeps all in memory and had been given 6 GiB; it stood at that limit and answered nothing. With more it answered at once, and
  the machines that waited went on. (Here it had said that a full disk was the reason. That was a guess, and wrong.) Their journals were not read at the end, so they are in no sum.
- `N1`, the same day and server: after 4,617 losses the store stopped here too. But the machine's log says more: at 3,749 s its clock went forward by nine hours, to the time since
  that server had started, and stood still from then on, while customers were served for fourteen minutes more. A processor that was lent before its thread had once looked at its
  clock there ran by the server's own count of time. Repaired in "a processor that comes before its thread's first look counts time as the machine does, not as the worker", with a
  test. No other run's log has such a jump, and this tool did not look for one: since then it asks each processor for the time all along, and ends when one is off by half a second.
- `intel-full-disk`, 30 December 2026, two Intel servers: after 525 losses and 72,504,744 confirmed orders nobody was answered for 24 seconds and the tool gave up. No
  answer was wrong and no connection broke. The home's own disk had 20,476 MiB free, 4 less than virtax keeps on any worker, and `virtax-storage` says at that second
  (02:13:58 UTC) that this disk's writes wait for room. The journals of so many orders had filled it. Its journals were not read at the end, so it is in no other sum.
- `metal-rehearsal`, 31 December 2026, two physical servers: after the third power cut and 87,833,792 confirmed orders nobody was answered for 48.5 seconds, the tool gave up, and
  the machine did not say its log. That was build `986c9cd7`. At that hour it was found that where a kernel guards itself against Meltdown, as on these Intel processors, each
  program has two top tables and only one was known; that was repaired in "halves: both top tables of a program are known where the machine's kernel guards itself against
  Meltdown". That this was the reason here is likely and was not shown. The later builds went through forty power cuts on the same two servers, and it did not come again.
- `store-killed`, 1 January 2027, four servers of Google with 2 processors each: after 225 losses, up to three servers at once, and 107,449,648 confirmed orders none of the three came back. We had
  ended their store ourselves: it stands in for a bucket, keeps all in memory on the server that also builds, and a search through five million states there took the last of that. Without it no worker
  begins. The machine ran on at its home alone, with all 1,000 connections, for the five minutes that the tool waited: 120,837,512 orders by then, no answer wrong, no connection broken, nobody
  waited longer than 0.126 s. Its journals were not read at the end, so it is in no other sum.
