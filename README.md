<p align="center">
  <a href="https://astride-vm.vercel.app"><img src="docs/readme/computer.webp" width="100%" alt="A computer on four servers plays chess: a rack of four shelves with lamps, one for each processor, and a red button on three of them. worker-2 is killed while the computer thinks. Its lamps go out, its two go on at home, it looks at 11.4 million positions a second where it looked at 15.3, and it makes its move: checkmate."></a>
</p>

# Astride

## Kill this computer.

It is one Linux machine, running on four separate servers at once, and it is about to beat you at chess. Pull the plug of any server that it borrows
while it thinks. It slows down, and makes its move.

**[Kill it, on your phone](https://astride-vm.vercel.app)** (a recording of the real thing) · [Documentation](https://astride-vm.vercel.app/docs/start) · [How it
works](HALVES.md) · [Raw results](worker/try/halves/results) · [Every run of every build](worker/try/halves/results/LEDGER.md)

Astride is a fork of virtax. A running machine borrows processors and memory of other servers, and each of those may be gone from one moment to
the next: every program goes on where it was. The picture is a recording, one of [ten games](worker/try/halves/results/games.jsonl.gz) with a server
really reset in nine of them. Which plug, and when, is up to you.

<p>
  <a href="https://github.com/mohamedwael201193/astride/actions/workflows/halves.yml"><img src="https://github.com/mohamedwael201193/astride/actions/workflows/halves.yml/badge.svg?branch=try" height="28" alt="The check that kills halves of a real Linux, which each commit passes before it comes to main"></a>
  <img src="docs/readme/badge-kvm.svg" height="28" alt="Stock KVM">
  <img src="docs/readme/badge-tcp.svg" height="28" alt="Plain TCP">
  <img src="docs/readme/badge-linux.svg" height="28" alt="x86-64, Linux 6.17 or later">
  <a href="VIRTAX.md"><img src="docs/readme/badge-virtax.svg" height="28" alt="A fork of virtax 0.1.30"></a>
</p>

## In one look

| Asked of it | What came of it | See for yourself |
|---|---|---|
| The home itself lost for good, with connections open | <!--held-in-short-->80 of 80 connections went on, 0 answers wrong, 0 confirmed writes missing; its clients were answered again within 0.75 s at the middle. On 2 physical servers: 40 of 40 connections went on, 0 answers wrong, 0 confirmed writes missing; its clients were answered again within 0.49 s at the middle<!--/--> | [How](#the-home-dies-too) |
| Every server at the same moment | <!--together-in-short-->10 of 10 times it went on, 0 answers wrong, 0 confirmed writes missing; every client was answered again after 34.1 s at the middle, with the servers' own start in it<!--/--> | [together.txt](worker/try/halves/results/together.txt) |
| A machine of 8 processors where no server has as many | virtax 0.1.30 as released refuses it on servers of 4, this fork runs it on servers of 2 | [refused](worker/try/halves/results/refused.txt), [made](worker/try/halves/results/made.txt) |
| A long count, faster than any one server | <!--known:without a loss s middle-->35.6<!--/--> s on four servers, <!--known:alone s-->130.5<!--/--> s on one | [known.txt](worker/try/halves/results/known.txt) |
| A server reset in the middle of it | done in <!--known:with a loss s middle-->45.0<!--/--> s, the right number <!--known:right after a loss-->10<!--/--> times of <!--known:servers lost-->10<!--/--> | the same file |
| Somebody breaks out of a machine into its vmm | <!--jail-->Of 31 things that somebody in a vmm could try, 31 work as root, as every vmm ran before, and 0 in the jail that each vmm enters here; the machine beside it runs on<!--/--> | [jail.txt](worker/try/halves/results/jail.txt), [how](HALVES.md#what-a-vmm-may-do-beside-that) |
| PostgreSQL, and its home lost with a transaction open | <!--postgres-home-->10 times its home was taken away for good while 16 clients worked: 10 times all of it was there, 232,473 confirmed transactions in all, 0 connections broke, and a transaction that was open at that moment was ended after it 10 times, on the same connection<!--/--> | [postgres-home.txt](worker/try/halves/results/postgres-home.txt) |
| The home lost, with connections open that the machine itself made to the world | <!--world-->10 homes were taken away for good with 40 connections open that the machine had made to a computer outside: 40 of them went on, 78,950 numbers were heard there, 0 of them missing, twice or out of their place, and as the home was lost that computer heard nothing for 0.56 s at the middle, 0.91 s at the most<!--/--> | [world.txt](worker/try/halves/results/world.txt), [how](HALVES.md#the-connections-that-it-opens-to-the-world) |
| A machine larger than any of its servers, and one of them lost | <!--larger-->a machine of 11.6 GiB on servers of 7.7 lost one of them 4 times while 9.3 GiB of it were filled and read: it went on 4 times, 0 words wrong, and was silent for 6.70 s at the longest<!--/--> | [larger.txt](worker/try/halves/results/larger.txt) |
| Every loss between separate servers, all builds | <!--history-in-short-->3,284 losses, 917,790,904 orders confirmed, 0 wrong, 0 connections broken<!--/--> | [the ledger](worker/try/halves/results/LEDGER.md) |

Every number here is counted from the file beside it. Where that was made with an earlier build, [the list below](#build-by-build) names it.

virtax's own [comparison with vSphere](https://virtax.dev/blog/virtax-vs-vmware/) names what speaks for the other side: that it "survives a host failure without dropping a connection". On this fork a machine of
virtax does that too, with one command, over plain TCP.

**What it does with virtax:** one machine of virtax runs on several of its workers, by its own scheduler, pool, points and API: [the design](HALVES.md).
**How hard it is:** [what stood in the way](#what-was-hard-and-how-it-was-solved), each with its answer. **How well it is built:** rules that [a model goes through in every order](worker/bin/src/followed/model.rs), [every fault of
ours](worker/try/halves/FAULTS.md), and [every run of every build](worker/try/halves/results/LEDGER.md).

| If you have | |
|---|---|
| one minute | [Kill it](https://astride-vm.vercel.app): a recorded machine, whose servers were really reset |
| five minutes | [`rules.rs`](worker/bin/src/followed/rules.rs), who may go on after a home's death |
| ten minutes, no server | `./verify` counts the numbers on this page again from the raw files. `./verify --control` tampers with them, and has to be caught |
| a quarter of an hour, one Linux computer with KVM | `./kill-it` begins three servers in QEMU, installs this fork on them, and takes the power of the machine's home with a connection open. The connection goes on. Without `keep`, as a control, it does not. [GitHub ran it](worker/try/halves/results/on-github/kill-it.txt) in nine minutes |
| half an hour, one server | `./try-it`: a real Linux on three halves, some of them killed |
| an evening, two servers | [Run it](#run-it), and pull a plug |

**Contents:** [the count](#a-server-is-lost-and-the-count-comes-out-right) · [the home dies too](#the-home-dies-too) · [a
database](#what-a-client-saw-confirmed-is-there) · [see it](#see-it) · [what it gives](#what-it-gives) · [hour after hour](#hour-after-hour) · [real
programs](#real-programs) · [how it works](#how-it-works) · [what was hard](#what-was-hard-and-how-it-was-solved) · [what was done to break
it](#what-was-done-to-break-it) · [run it](#run-it) · [check it](#check-it-yourself)

## A server is lost, and the count comes out right

Debian's own `primesieve` counts the primes below 10^12 in one machine. There are [37,607,912,018](https://oeis.org/A006880). In the middle of it a
server under the machine is lost. The program is told of nothing and is not started again.

<p align="center">
  <img src="docs/readme/count.svg" width="100%" alt="Three rows of lamps, one lamp for each second. The count on one server takes longest. On all servers it is done first. On all servers with one of them lost on the way it takes a little longer than that, and is still done before the one server. All three say 37,607,912,018.">
</p>

| | One server alone | All of them | All, and one lost on the way | Right |
|---|---|---|---|---|
| Two physical servers of 8 processors, **the power of one cut** | <!--metal/known:alone s-->49.4<!--/--> s | <!--metal/known:without a loss s middle-->39.0<!--/--> s | <!--metal/known:with a loss s middle-->46.2<!--/--> s | <!--metal/known:right after a loss-->5<!--/--> of <!--metal/known:servers lost-->5<!--/--> |
| Four virtual servers of 2 processors, one reset | <!--known:alone s-->130.5<!--/--> s | <!--known:without a loss s middle-->35.6<!--/--> s | <!--known:with a loss s middle-->45.0<!--/--> s | <!--known:right after a loss-->10<!--/--> of <!--known:servers lost-->10<!--/--> |

**Three files to read:** [`pages.rs`](worker/vmm/src/vm/halves/pages.rs), who has a page; [`kept.rs`](worker/vmm/src/vm/halves/kept.rs), what a lender may
show; [`lost.rs`](worker/vmm/src/vm/halves/lost.rs), what home does when a lender is gone.

## The home dies too

A borrowed server costs nothing when it goes. One server is different: the machine's home, where its disks and its network are. A machine waits there until
its server is back: "[Its machines can't be started on another worker](https://docs.virtax.dev/setup/worker-failure)", as virtax's own runbook says. This fork does not wait. One
command tells the cluster to keep the machine, and ends:

```sh
vx machine keep "$M" --hold --by-cluster
```

From then on the control node that leads [is its keeper](control/bin/src/kept.rs), and the next one that leads after it. Nothing else has to run. One other server follows the machine. What the machine sends waits at its home, for some milliseconds, until that server has written down what the whole
machine was at when it sent it. So no other server, and nobody who comes in through one, has ever heard anything that is known at the home only. (What it sends out into the world by its home's own address does not wait, and those connections end with the home. With `--outside` [they live too](HALVES.md#the-connections-that-it-opens-to-the-world).) When the home is silent for 0.1 seconds, the machine goes on
from there on the other one, **with the same kernel, the same address and the connections that were open.** A machine that is made
with `--label kept-by-cluster=hold` is [kept from its beginning](site/src/docs/text/keep.md#who-keeps-it).

| | Four virtual servers, reset | Two physical servers, the power cut |
|---|---|---|
| Homes taken away for good | <!--held:homes lost-->20<!--/--> | <!--metal/held:homes lost-->10<!--/--> |
| Connections open, and how many went on | <!--held:connections open-->80<!--/-->, <!--held:connections went on-->80<!--/--> | <!--metal/held:connections open-->40<!--/-->, <!--metal/held:connections went on-->40<!--/--> |
| Answers, and how many were wrong | <!--held:answers-->139915<!--/-->, <!--held:answers wrong-->0<!--/--> | <!--metal/held:answers-->81432<!--/-->, <!--metal/held:answers wrong-->0<!--/--> |
| Writes that a client saw confirmed, and were missing | <!--held:confirmed missing-->0<!--/--> | <!--metal/held:confirmed missing-->0<!--/--> |
| The first client was answered again after, at the middle | <!--held:first heard again after s middle-->0.64<!--/--> s | <!--metal/held:first heard again after s middle-->0.35<!--/--> s |
| Every client was, at the middle and at the most | <!--held:all heard again after s middle-->0.75<!--/--> s, <!--held:all heard again after s most-->1.25<!--/--> s | <!--metal/held:all heard again after s middle-->0.49<!--/--> s, <!--metal/held:all heard again after s most-->0.56<!--/--> s |
| Of the time before, the machine was on several servers | <!--held:spread percent middle-->67<!--/-->% | <!--metal/held:spread percent middle-->64<!--/-->% |

The virtual ones were kept by the cluster itself, and are kept after that too: what the machine says first at its new home waits for yet another server as well. The raw files: [virtual](worker/try/halves/results/held.txt), [physical](worker/try/halves/results/metal/held.txt).

One run is not explained for certain. With a build before this one two writes that clients had seen confirmed [were written down as missing](worker/try/halves/results/not-passed/held-on-6503d89b.txt), once. <!--homes-->Since then a machine went on without its home 70 times on this build, with 669,116 writes or transactions that somebody outside had seen confirmed, and 0 were missing<!--/-->. We believe that our tool read a file
that the machine had refused to give, and repaired that, but it is [an inference](worker/try/halves/FAULTS.md).

**What it costs**, an answer at the middle:

| | Not kept | Kept |
|---|---|---|
| One client, the machine does nothing else | <!--answers:quiet not kept 1 ms-->0.22<!--/--> ms | <!--answers:quiet kept 1 ms-->2.39<!--/--> ms |
| Twenty clients at once | <!--answers:quiet not kept 20 ms-->1.94<!--/--> ms | <!--answers:quiet kept 20 ms-->5.74<!--/--> ms |
| One client, while programs compute on every processor | <!--answers:busy not kept 1 ms-->0.67<!--/--> ms | <!--answers:busy kept 1 ms-->4.39<!--/--> ms |
| The same, and the answer has to be on the disk first | <!--held:not kept an answer after ms-->5.3<!--/--> ms | <!--held:an answer after ms middle-->36.2<!--/--> ms |

Beside that the follower needs room for the machine, and 384 MB of its disk. [More on the price](site/src/docs/text/keep.md#what-it-costs).

And a home that is only cut off for a while, and comes back? <!--silent-->5 homes lost nothing and were only heard of by nobody for a while: 5 times the machine went on elsewhere, 0 of 77,424 answers were wrong, 0 confirmed writes missing, and when that home was heard again it ran the machine no more<!--/-->.

And if the control node that leads the cluster was on the home? <!--leads-->The control node that led the cluster was on the home each time that a machine began to be kept, and had handed the lead to another server when that home was taken away: 40 of 40 connections went on over 10 homes, 0 of 45,781 answers were wrong, 0 confirmed writes missing, and the last client was answered again after 0.92 s at the middle, 1.49 s at the most<!--/-->.

<!--together-->All four servers lost their memory at the same moment, 10 times. Each time the machine went on by itself once they were back, in the middle of what it did, and nothing outside of them had a hand in it, and answered 34.1 s after the loss at the middle. Of 19,838 writes that a client saw confirmed 0 were missing<!--/-->.

**Three files to read:** [`rules.rs`](worker/bin/src/followed/rules.rs), who may go on and when; [`mirror.rs`](worker/bin/src/work/mirror.rs), one save and what waits for it;
[`held_back.rs`](worker/network/src/held_back.rs), the kernel's queue in which the machine's words wait.

Nothing has to be brought home for that. At any moment the home could go on
without all of the others, so what it has at one instant is the whole machine already, and only what changed since the last time goes to the server that follows. [How it works, and where it ends](HALVES.md#with-its-connections-open).

## What a client saw confirmed is there

<!--postgres-->PostgreSQL 17.12 moved money for 16 clients outside while a server that its machine ran on was reset, 10 times: 10 times every transaction that a client saw confirmed was there, 149,948 in all, every sum was right and 0 connections broke. PostgreSQL's own programs found nothing wrong in any table, index or checksum. Nothing was confirmed for 3 s at the longest. On 2 physical servers: the server lost its power 8 times, and 8 times all of 864,747 confirmed transactions were there. No connection broke, and the same programs found nothing wrong<!--/-->.

Being spread is no gain for a database, whose processes all write the same memory: <!--postgres-speed-->269 transactions in a second, against 689 on one server. On 2 physical servers: 1,589 transactions in a second, against 4,588 on one server<!--/-->.

## See it

The same machine, asked of [virtax 0.1.30 as it is released](worker/try/halves/results/refused.txt) on two servers of four processors each, and
of [this fork](worker/try/halves/results/made.txt) on four servers of two:

```console
$ vx machine create "$DEBIAN" --cpus 8 --memory 1024M ...
error: no worker has room for the machine
  why: every worker lacks processors: worker-0 has 4 processors and the machine needs 8; worker-1 has 4 processors and the machine needs 8
```
```console
$ vx machine create "$DEBIAN" --cpus 8 --memory 1024M ...
       Phase: stopped → running
      Worker: worker-0
  Processors: 8 of at most 8
        Lent: 2 on worker-1, 2 on worker-2, 2 on worker-3
```

Inside is an unchanged Debian on virtax's Linux with our guest module: eight processors, one memory. [What a reset does to
it](worker/try/halves/results/reset.txt), line by line.

*Reset* is `echo b > /proc/sysrq-trigger`: the kernel stops at once. *Killed* is `kill -9` of a lender's vmm. The power of the
[physical servers](worker/try/halves/results/metal/hardware.md) was cut by their provider's own order.

## What it gives

Measured on <!--servers-->4<!--/--> virtual servers of Google Cloud with 2 processors each, <!--ping-->0.08 to 0.10 ms<!--/--> apart, and held against the best of them alone:

- **Processors.** A machine larger than any server. Our own test program gets <!--speed-after-the-ramp-->4.30 times (1.95 times on 2 physical servers)<!--/--> the work done once it is spread, and
  <!--speed-->3.64 times (1.84 times on 2 physical servers)<!--/--> in a run of 30 seconds with the <!--ramp-->8.9 s<!--/--> that takes.

- **Losses that cost nothing.** Every line of every program was held against a run without a loss.
  - One of four servers reset: <!--reset-->10 losses: 10 cost nothing. Open connections were silent for 0.5 to 1.1 s, and went on<!--/-->.
  - One killed: <!--lost-->30 losses: 30 cost nothing. Open connections were silent for 0.4 to 1.5 s, and went on<!--/-->.
  - One killed, with the kernel busy all the time: <!--lost-kernel-->10 losses: 10 cost nothing. Open connections were silent for 0.2 to 0.7 s, and went on<!--/-->.
  - Two killed at the same moment: <!--lost-two-->10 losses: 10 cost nothing. Open connections were silent for 0.5 to 1.9 s, and went on<!--/-->.
- **A home that can be left.** With `vx node drain` the machine moves off its home while it runs. Both of the servers that one began on
  were left like that, and then reset: <!--replaced-->5 of 5 machines ran on with neither of the two servers they began on; the longest silence of an open connection was 0.24 s<!--/-->.
- **Room:** <!--memory-->a machine of 11.6 GiB on servers of 7.7: 9.3 GiB of it were written and read back, 3 times over, 0 words wrong. The first write goes at 0.23 GiB/s: this is for room, not for speed<!--/-->.

## Hour after hour

Customers outside place orders. Each answer has a sum of all orders before it, so one that is lost, doubled or out of its place would show in every
answer after it. Meanwhile the servers are lost, one after another.

- **Two Intel servers,** reset: <!--marathon-intel-reset-->203 losses under 1,000 open connections, 305,542,808 orders confirmed, each once and in its place, no connection broken. After a loss nobody was answered for 0.47 s at the middle, 1.61 s or less 99 times in 100 and 1.70 s at the most. Made with build 900ae61c<!--/-->.

<p align="center">
  <img src="docs/readme/losses.svg" width="100%" alt="Orders in each second of a long run: a level line of light, and under it a mark for every reset of a server.">
</p>

<sub><a href="docs/readme/draw">Drawn</a> from the raw file. <a href="https://astride-vm.vercel.app/play#printer">The
site</a> prints a receipt for each of these losses.</sub>

## Build by build

Each build was made to fail, and what it has shown is true of that build. Every number stands under its own in
[the ledger](worker/try/halves/results/LEDGER.md), with the raw files and the runs that failed. Together:
<!--history-->
| All long runs of all builds | Losses | Orders confirmed | Wrong | Connections broken |
|---|---|---|---|---|
| Between separate servers | 3,284 | 917,790,904 | 0 | 0 |
| Halves in one server | 14,633 | 697,211,336 | 0 | 0 |
<!--/-->

<!--builds-->These are of an earlier vmm until they are measured again: `over-nvme/held`, `over-nvme/known`, `over-nvme/lost` with build 6503d89b; `metal/goes-back` with build 9dbd8a9c; `beside`, `daily`, `flight`, `goes-back`, `home`, `lost-everywhere`, `lost-flood`, `lost-held`, `memory`, `moves`, `order`, `ordinary`, `safe`, `secret`, `soak` with build bf902120; `known-home`, `metal/held`, `metal/known`, `metal/postgres`, `metal/programs`, `metal/speed` with build e631a80a. All others were made with the one that is here<!--/-->.

What went wrong on the way, why, and the commit that repaired it: [FAULTS.md](worker/try/halves/FAULTS.md). Whole runs that did not pass are kept [beside the others](worker/try/halves/results/not-passed).

## Real programs

It is made for long computations that share little between their threads and need more processors than their server has. **It is no gain** where threads
write the same memory, as a database's do, and it can be far slower than one server where a disk reads straight from memory that programs keep writing.
[Its limits](HALVES.md#its-limits) are measured too.

<!--programs-in-short-->Of 23 programs, [named before they were run](worker/try/halves/programs), 4 gained on 4 servers (build 429626d3), 4 stayed within 5%, 13 were slower and 2 failed. The best was openssl with 3.56 times what one server did, the worst openblas with 0.10 times what one server did ([all of them](worker/try/halves/results/earlier-builds/429626d3/programs.txt))<!--/-->.

Nobody tells the machine what to send away. It decides by itself for each thread, ten times a second:

<p align="center">
  <img src="docs/readme/where.svg" width="100%" alt="Three threads between home and a lent processor. One that computes in its own memory goes, and stays. One that keeps the kernel busy stays at home. One that writes what others write is tried, and had home.">
</p>

## How it works

It is a live move that stops halfway, and may stay there. Every server has all of the machine's processors: each runs on one of them, and a
stand-in sleeps in its place on the others.

```mermaid
%%{init: {'theme':'base','themeVariables':{'primaryColor':'#171411','primaryTextColor':'#F5F1E8','primaryBorderColor':'#E2AB6B','lineColor':'#D97C1C','clusterBkg':'#0B0A09','clusterBorder':'#6B6358','titleColor':'#FFC477','edgeLabelBackground':'#0B0A09','textColor':'#FFC477'}}}%%
flowchart LR
    C["virtax-control<br/>who lends to whom"] --> V0
    C --> V1
    subgraph H["worker-0: the machine's home"]
      G0["guest: processors 0, 1<br/>disks, network"] --- V0["vmm<br/>vm/halves"] --- K0["host module<br/>pages of the machine"]
    end
    subgraph F["worker-1, -2, -3"]
      G1["guest: processors 2 to 7"] --- V1["vmm<br/>vm/halves"] --- K1["host module<br/>pages of the machine"]
    end
    V0 <-->|"sealed TCP: pages, interrupts, lots"| V1
```

- **One memory.** One server may write a page, or any number may read it. Home puts all asks in a line.
- **One rule.** A server may vanish between any two instructions. So nobody is shown a page, an interrupt or a write to a disk that was made away
  before home has what it needs to go on without that server. That goes home as one message, a **lot**.
- **One world outside.** Disks and network are at home. A write to a device is made once, by its number, whatever becomes of the server that asked.

<p align="center">
  <img src="docs/readme/lot.svg" width="100%" alt="A borrowed server computes and changes three pages. They go home as one lot, with what its processors were at. Home takes it whole, and only then are customers answered. When that server is gone, its two processors go on at home from the last lot.">
</p>

A server that was only slow is cut off, and cannot come back with an old page.

**Who has a page** is a small set of rules with no socket, clock or memory in them, and the vmm runs those same functions. So a test can go
through every order in which things can happen to a page, and does. **What goes away** is decided inside the machine, by our guest module: a thread
that computes in its own memory is sent, with its memory ahead of it, and one that keeps the kernel busy or writes what others write stays or is had
home. Programs are told of nothing and need no change, no wrapper and no word from you.

**With the home gone** four more parts work together: points of the whole machine that virtax already takes, a server that follows the machine from one of them
change by change, a queue of Linux's own at the home that lets nothing out before that server has it, and one new rule of the cluster by which a machine that
nobody has heard may go on without a word of its server. What is decided there is [a few plain functions](worker/bin/src/followed/rules.rs) too, and
[a test asks them](worker/bin/src/followed/model.rs) in every order of losses, false alarms and broken lines.

| To read | What is there |
|---|---|
| [`vmm/src/vm/halves/`](worker/vmm/src/vm/halves) | The protocol: pages, tables, lots, losses, the sealed line. [`mod.rs`](worker/vmm/src/vm/halves/mod.rs) lists the parts |
| [`guest/kernel/c/split.c`](guest/kernel/c/split.c) | Which threads leave, when, and what goes with them |
| [`worker/kernel/zig/Apart.zig`](worker/kernel/zig/Apart.zig) | The host's side: a page that is elsewhere is waited for, on KVM as it ships |
| [`cluster/src/apply/lent.rs`](cluster/src/apply/lent.rs) | Who lends to whom, and again after every change |
| [`work/mirror.rs`](worker/bin/src/work/mirror.rs), [`followed.rs`](worker/bin/src/followed.rs), [`network/src/held_back.rs`](worker/network/src/held_back.rs), [`keeper`](keeper/src/lib.rs), [`control/kept.rs`](control/bin/src/kept.rs) | The home's death with connections open |
| [HALVES.md](HALVES.md) | The whole design in one document, with its limits |

## What was hard, and how it was solved

The numbers here are from the work itself; [FAULTS.md](worker/try/halves/FAULTS.md) has each with its commit, beside what went wrong and was not
foreseen.

**1. A server can vanish between any two instructions.** Its processors were in the middle of something, perhaps with a page that nobody else had.
What they did and nobody saw may be done again; what somebody saw may not. So the first word that shows anything of what was done there takes
everything along that home needs to go on without that server, as one message that home takes whole or not at all.
[A model](worker/vmm/src/vm/halves/kept_model.rs) loses the server at every single point of that, and has to find 36 mistakes that were planted in it.

**2. Page tables cannot be shared at all.** A processor writes to them even as it only reads through them, so they would cross the network on every
step. Each server has [its own copy of every table](worker/vmm/src/vm/halves/twins.rs), and says what changed in it before anything by which another
could learn of it. x86 allows exactly that much staleness, and no more.

**3. KVM drops an interrupt for a processor that it does not have.** Stock KVM was a condition we set, so nothing was patched. In the place of each
absent processor sleeps [a stand-in](worker/vmm/src/vm/halves/standin.rs) of a few lines of 32-bit code. KVM wakes it by its own rules, it says which interrupt came, and the
real one gets it on the other server.

**4. Linux shares memory between its processors 250 times a second.** On one server nobody notices. On four, each tick was a page there and back.
Lent processors tick only when something is due, the pages that a tick needs are fetched before it, and a processor at home no longer reads the queues of
those that are away.

**5. The machine has to know by itself what to send.** Sent too early, a thread pays for a memory that it does not use long; sent wrongly, all of the
machine waits for it. A thread leaves once it has computed long enough to be worth its memory, one of a kind goes first, and ten
times a second home reckons what the machine gains by each. What gains nothing comes home, and next time later.

**6. Sixteen threads of one program gained nothing, and we had written that down as a limit.** KVM's own trace said otherwise: both servers stood
still for 50 ms, several times a second, as a lot waited for a processor that waited for a page, and kept that page from coming in. The primes
below 10<sup>12</sup> took 51 to 53 s on two physical servers before, and 39 s after.

**7. A lock was free that somebody held.** Once in days of runs. A page that came back as nothing but zeros was taken for the one before it, which
undid one write. No model had it, as none knew of a page without bytes. It is in the model now, and a [test on a real
Linux](worker/try/halves/locks.c) shows the fault at once where it is planted again.

**8. An answer was let out by a word that died with its server.** The first time that a home was lost with connections open, both sides said the same
bytes again for ever. The home had seen that a point was ready and let its answers go, but the cluster had not agreed on that point yet, and the only one
who knew was gone. Now an answer waits [for the cluster's own word](worker/bin/src/work/unseen.rs).

**9. Who wants to be safe has to come home first, it seemed.** A point is all of a machine at one instant, and ours is on four servers. So each point
brought it home, and an answer that waits for one took five seconds. Then we saw that the home had it all already: it must be able to go on without
the others at any moment, so what it has is always a whole machine, a few hundredths of a second old. A point is taken of that now, and nothing is brought
home. [Nobody has seen](worker/vmm/src/vm/halves/point.rs) what is missing in it. Then the answer waited 0.3 seconds, and only two thousandths of them were the machine: the rest was
the pool and the cluster's vote. So [one other server follows it](worker/bin/src/work/mirror.rs) from point to point, and has on its disk what changed before anybody hears of it.

**10. Our own recording looked right and was not.** Eight chess engines on four servers, one server reset, and the game went on. But the engines had
too much memory to be worth sending, so all eight were at home and the reset took nothing away. The recorder now writes down where each engine is, and
the ten games shown here were played with [an engine that computes in little memory](worker/try/plug/engine.c).

**11. A machine calls others too.** What it opens to the world goes out by the address of its home, which alone knows whose the answers are. So those connections were lost with the home, whatever else was saved.
virtax has half of an answer: after a live move a machine's connections go on through the worker that it left. With `--outside` [each new connection](worker/ebpf/src/maps.rs) is noted as it is opened as one that was left behind already,
at the server that follows the machine. That one translates it, nobody outside hears what it does not know, and it is where the machine goes on. The hard part was to forget: a worker drops all connections of an
address that another machine gets, as it must, and a machine that goes on is another one. Now it says [which one it was](worker/network/src/network.rs).

**12. Whoever has to agree may die as well.** The cluster agrees through one control node that leads, and if that was on the home, a second or two go by until another one is chosen. So [the lead leaves](control/bin/src/elsewhere.rs) the home of a
machine that is kept so, before anything is wrong. Our first rule for that knew a server by its address, passed every test, and could never have worked: virtax refuses a cluster in which two nodes share one. The first real cluster with three of them said so.

**13. A lender holds the memory of a machine that is not its own.** So whoever broke out of any machine on it would have had that too: a vmm ran as root.
Each vmm gives that up now [before it has a second thread](worker/vmm/src/jail.rs). It has a user of its own, sees seven devices, the storage server's socket and what machines start from, may
reach no port but those of its halves, and [the host module](worker/kernel/c/bound.c) lets it touch the memory of its own machine alone. Then no machine could be lent a processor any
more: lending had used powers of root that nobody had written down. Each of them has a narrow way through now. A [drill](worker/vmm/tests/jail.rs) tries every attack as root first, as one that fails there
too would prove nothing.

**14. The machine was back, and its clients still waited.** Linux waits twice as long each time that it has asked in vain, so a client sat in silence for the better part of a second after the
machine ran again. It is the router before a lost host that may say so, and here nobody was left to. So the machine says it itself: [our guest module](guest/kernel/c/peers.c) tells
each client by ICMP, before anything else runs, and TCP asks again at once, as [RFC 6069](https://www.rfc-editor.org/rfc/rfc6069) has it. The clients run unchanged.

**15. No server has room for the whole machine, and one of them may still die.** What the lost one held has to be at home already, and home is too small for it. So home [puts on its
disk](worker/vmm/src/vm/halves/disk.rs) what others hold, before they may show anything of it. The first time that a server was lost so, home waited for the thread that puts memory away, and that thread for home.

**16. Who watches over the machine may die too, or be wrong.** At first a command of ours did it, which somebody had to keep running. Now it is the control node that leads, and the next one after it. What it knows is in the cluster
and nowhere else, so the next one goes on in the middle of a move. And on a computer with too much to do, one late answer was enough for it to take a home that was well for dead. We saw it only when the packets of both ends were laid side by side: the time of its
own questions to the cluster had counted as the home's silence. Now [five knocks](keeper/src/lib.rs) have to go unanswered, each with all of its time.

## What was done to break it

| Tried | Came of it |
|---|---|
| The order of memory between processors of all servers | <!--order-->3,545,600 turns, 0 outcomes that x86 forbids<!--/--> |
| Processors sent over and fetched back all the time | <!--moves-->6 machines, 18,927 processors moved, 0.7 billion additions counted twice, 0 machines not as they should be<!--/--> |
| Files confirmed with fsync as servers that lend died | <!--files-->9,006 files it had confirmed, 0 lost<!--/--> |
| A word written all over the memory, looked for on the wire | <!--secret-->307,194 packets, the word in 0 of them<!--/--> |
| New machines one after another | <!--soak-->19 machines, 57 jobs, 0 stood still<!--/--> |

On the way twelve faults of virtax itself came up. Each was shown on virtax as released, its authors confirmed each, and all are repaired now.
[virtax 0.1.30](https://github.com/boxd-sh/virtax/releases/tag/v0.1.30) names ten of them:

| Report | What went wrong | Repaired in virtax |
|---|---|---|
| [#3140](https://github.com/boxd-sh/virtax/issues/3140), [#3142](https://github.com/boxd-sh/virtax/issues/3142) | The first two that this work met | 0.1.29 |
| [#3173](https://github.com/boxd-sh/virtax/issues/3173), [#3174](https://github.com/boxd-sh/virtax/issues/3174), [#3175](https://github.com/boxd-sh/virtax/issues/3175) | Images whose user is not root, and what they keep in `/run` and `/tmp` | 0.1.30 |
| [#3176](https://github.com/boxd-sh/virtax/issues/3176), [#3177](https://github.com/boxd-sh/virtax/issues/3177) | A followed log lost lines, and a kept one had no bound in bytes | 0.1.30 |
| [#3180](https://github.com/boxd-sh/virtax/issues/3180) | A short `dead_after` called living workers dead | 0.1.30 |
| [#3183](https://github.com/boxd-sh/virtax/issues/3183), [#3186](https://github.com/boxd-sh/virtax/issues/3186) | A slow machine, or unread input, cut or held every call into it | 0.1.30 |
| [#3190](https://github.com/boxd-sh/virtax/issues/3190) | The seventeenth name looked up at once was dropped | 0.1.30 |
| [#3141](https://github.com/boxd-sh/virtax/issues/3141) | A machine that runs KVM itself loses it as it moves | 0.1.30 |

## Run it

It installs as virtax does, from this fork's own release, on two servers or more: x86-64 with KVM, Linux 6.17 or later, ssh and `sudo` without a
password. To see a home die takes three. Give these commands on any x86-64 Linux that reaches the servers by ssh; one of them will do.

```sh
curl -fsSL -o virtax-install https://github.com/mohamedwael201193/astride/releases/latest/download/virtax-install-linux-x86_64
chmod +x virtax-install && ./virtax-install init     # writes cluster.toml: put your servers and the pool in it
./virtax-install up cluster.toml                     # on all servers; the operator's key is in .virtax-state/api-key then
```

Then this fork's own `vx`, as virtax's knows neither `lend` nor `keep`, and where the cluster is:

```sh
curl -fsSL https://github.com/mohamedwael201193/astride/releases/latest/download/vx-linux-x86_64.tar.gz | tar xz
sudo install "$(find . -name vx -type f | head -1)" /usr/local/bin/vx
export VIRTAX_API=...                                # the address of a control node, as in cluster.toml
export VIRTAX_API_KEY="$(cat .virtax-state/api-key)"
vx node list
```

And a machine:

```sh
vx disk from-image docker.io/library/debian:trixie-slim --name debian       # says the id: $DEBIAN
vx machine create "$DEBIAN" --cpus 8 --memory 2G --wait -- sleep infinity   # more than your largest server has
vx machine list                                                             # who lends to it; its id is $M below
ssh worker-1 'echo b | sudo tee /proc/sysrq-trigger'                        # a server that lends is gone
sudo halves look "$M"                                                       # on the home: the machine runs on
```

`vx machine keep "$M" --hold`, on any computer but the home, has the machine go on if the home dies, and with `--outside` the connections that it opens to the world as well. `vx machine lend "$M" 2` lends to one that runs already.

On a new cluster this works at once. One of virtax 0.1.29 or 0.1.30 is upgraded in place by the same `up`, once its file has the two lines under `[release]` that this `init` writes: it lends once its rules are raised, [an hour after the last
node](https://docs.virtax.dev/setup/upgrades#rules-and-going-back), and stays with this fork's releases from then on.

## Ask an agent

[`sdk/mcp`](sdk/mcp) lets an agent say what each server's death would cost a machine, lend it processors, and empty a server, which asks a person each
time. [Claude Code did all of it](sdk/mcp#asked-by-claude-code-on-a-real-cluster) on four servers; every call is there with its answer.

```sh
(cd sdk/typescript && bun install) && (cd sdk/mcp && bun install)
export VIRTAX_API=... VIRTAX_API_KEY=...     # as for vx
claude                                      # "Which machines would die with worker-0? Lend `sim` six processors."
```

## Check it yourself

```sh
git clone https://github.com/mohamedwael201193/astride && cd astride
./verify             # counts the raw results anew, line by line; needs Python only (on Windows: python verify)
./verify --control   # the same on tampered results: each has to be caught
./try-it             # a real Linux on three halves in this one server, some of them killed
```

`./try-it` takes one x86-64 server with KVM, Linux 6.17 or later, 4 processors, 16 GB of memory and `sudo`. The halves are processes there, not
servers. The same runs [for each commit before it comes to main](.github/workflows/halves.yml), but for one test that a fresh runner has too much room for. And [by hand](.github/workflows/losses.yml):
<!--on-github-->20 runners of GitHub with 7 kinds of processor killed a half 6,000 times: 1,044,400,044 numbers were written to a device and read back meanwhile, 0 wrong<!--/--> ([their lines](worker/try/halves/results/on-github/losses.txt)).

## Built in the hackathon

All of what this fork adds, from 27 December 2026 on. [The difference to virtax 0.1.30](https://github.com/mohamedwael201193/astride/compare/ffa62d95155b...main)
is in its commits; those of the first two days were split afterwards.

| Part of virtax | What it can do now |
|---|---|
| Host module | Take a page from a running machine and have it waited for, with KVM as it ships |
| vmm | Let one processor leave while the others run, and go on with it at home if it never comes back |
| Cluster | Lend: who, how many processors, how much memory, and again after every change; the lead leaves a home that it is needed for |
| Network | Hold back what a kept machine says until another server knows it; have what it opens to the world live through the loss of its home |
| `vx`, API, SDKs | `vx machine lend`, and the same in TypeScript, Python and Rust |
| Worker, storage | Follow a machine from another server, save by save, and have it go on there |
| vmm | Run in a jail: not as root, no files of its server, no port but its halves', no memory but its machine's |
| Guest | Choose which threads go away, and keep time there; have the clients ask again at once after a loss |

## Prior work

[vNUMA](https://www.usenix.org/conference/usenix-09/vnuma-virtual-shared-memory-multiprocessor) ran one machine on several servers on Itanium in
2009, [GiantVM](https://dl.acm.org/doi/10.1145/3381052.3381324) with QEMU and a changed KVM in 2020, and ScaleMP and TidalScale sold
it. [FragVisor](https://dl.acm.org/doi/10.1145/3552326.3587452) moved single processors between servers in 2023, and starts again from a checkpoint when
one fails. As far as we know, none of these goes on
with nothing lost when a server in the middle of it is gone. That is what this fork does, on stock KVM and plain TCP.

To keep back what a machine says until another server has what it was at is [Remus](https://www.usenix.org/conference/nsdi-08/remus-high-availability-asynchronous-virtual-machine-replication)'s, of
2008, and the kernel's queue that we use was [made for it](https://git.kernel.org/pub/scm/linux/kernel/git/torvalds/linux.git/tree/net/sched/sch_plug.c). What is new here is the machine that is saved: it is on several servers at
that moment, and is taken whole from what its home has.

## Licence

It is based on virtax 0.1.30, by [Boxd](https://boxd.sh), under [its licences](LICENSE), which this fork keeps. With which build each result was made
stands [above](#build-by-build), and in the head of each file.
[REUSE.toml](REUSE.toml) says which one is for which file.
