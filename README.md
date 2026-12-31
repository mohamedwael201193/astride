<p align="center">
  <a href="https://astride-vm.vercel.app"><img src="docs/readme/kill.gif" width="100%" alt="A chess board and four servers under it, each with the moves that it thinks about. The plug of worker-2 is pulled while the computer thinks. That server goes dark, its two engines go on at worker-0, the count of positions grows more slowly, and the computer makes its move: checkmate."></a>
</p>

# Astride

## Kill this computer.

It is one Linux machine, running on four real servers at once, and it is about to beat you at chess. Pull the plug of any server that it borrows
while it thinks. It slows down, and makes its move.

**[Pull a plug, on your phone](https://astride-vm.vercel.app)** · [Documentation](https://astride-vm.vercel.app/docs/start) · [How it
works](HALVES.md) · [Raw results](worker/try/halves/results) · [Every run of every build](worker/try/halves/results/LEDGER.md)

Astride is a fork of virtax. A running machine borrows processors and memory of other servers, and each of those may be gone from one moment to
the next: every program goes on where it was. The picture is a recording, one of [ten games](worker/try/halves/results/games.jsonl.gz) with a server
really reset in nine of them. Which plug, and when, is up to you.

<p>
  <a href="https://github.com/mohamedwael201193/astride/actions/workflows/halves.yml"><img src="https://github.com/mohamedwael201193/astride/actions/workflows/halves.yml/badge.svg?branch=main" height="28" alt="The check that kills halves of a real Linux on every push"></a>
  <img src="docs/readme/badge-kvm.svg" height="28" alt="Stock KVM">
  <img src="docs/readme/badge-tcp.svg" height="28" alt="Plain TCP">
  <img src="docs/readme/badge-linux.svg" height="28" alt="x86-64, Linux 6.17 or later">
  <a href="VIRTAX.md"><img src="docs/readme/badge-virtax.svg" height="28" alt="A fork of virtax 0.1.29"></a>
</p>

## A server is lost, and the count comes out right

Debian's own `primesieve` counts the primes below 10^12 in one machine. There are [37,607,912,018](https://oeis.org/A006880). In the middle of it a
server under the machine is lost. The program is told of nothing and is not started again.

<p align="center">
  <img src="docs/readme/count.svg" width="100%" alt="Three rows of lamps, one lamp for each second. The count on one server takes longest. On all servers it is done first. On all servers with one of them lost on the way it takes a little longer than that, and is still done before the one server. All three say 37,607,912,018.">
</p>

| | One server alone | All of them | All, and one lost on the way | Right |
|---|---|---|---|---|
| Two physical servers of 8 processors, **the power of one cut** (build 9dbd8a9c, the one before) | <!--metal/known:alone s-->49.6<!--/--> s | <!--metal/known:without a loss s middle-->39.1<!--/--> s | <!--metal/known:with a loss s middle-->44.4<!--/--> s | <!--metal/known:right after a loss-->5<!--/--> of <!--metal/known:servers lost-->5<!--/--> |
| Four virtual servers of 2 processors, one reset | <!--known:alone s-->117.0<!--/--> s | <!--known:without a loss s middle-->35.0<!--/--> s | <!--known:with a loss s middle-->49.6<!--/--> s | <!--known:right after a loss-->10<!--/--> of <!--known:servers lost-->10<!--/--> |

**And if it is the home that is lost?** On the same four servers, <!--known-home-->10 times the home itself was taken away in the middle of that count, and `vx machine keep` had the machine go on from a point 9.1 s old: 10 times the number was right, 81.8 s after the count began at the middle, with the 27.2 s that it took to go on<!--/-->.

**Three files to read:** [`pages.rs`](worker/vmm/src/vm/halves/pages.rs), who has a page; [`kept.rs`](worker/vmm/src/vm/halves/kept.rs), what a lender may
show; [`lost.rs`](worker/vmm/src/vm/halves/lost.rs), what home does when a lender is gone.

## What a client saw confirmed is there

<!--postgres-->PostgreSQL 17.12 moved money for 16 clients outside while a server that its machine ran on was reset, 10 times: 10 times every transaction that a client saw confirmed was there, 128,679 in all, every sum was right and 0 connections broke. PostgreSQL's own programs found nothing wrong in any table, index or checksum. Nothing was confirmed for 3 s at the longest. On 2 physical servers: the server lost its power 15 times, and 15 times all of 1,660,878 confirmed transactions were there. No connection broke, and the same programs found nothing wrong<!--/-->.

Being spread is no gain for a database, whose processes all write the same memory: <!--postgres-speed-->244 transactions in a second, against 564 on one server. On 2 physical servers: 1,831 transactions in a second, against 4,544 on one server<!--/-->.

## See it

Four servers of two processors each. [Virtax as it is released](worker/try/halves/results/refused.txt), and then [this
fork](worker/try/halves/results/made.txt), asked for the same machine:

```console
$ vx machine create "$DEBIAN" --cpus 8 --memory 1024M ...
error: no worker has room for the machine
  why: every worker lacks processors: worker-0 has 2 processors and the machine needs 8; ...
```
```console
$ vx machine create "$DEBIAN" --cpus 8 --memory 1024M ...
       Phase: stopped → running
      Worker: worker-0
  Processors: 8 of at most 8
        Lent: 2 on worker-1, 2 on worker-2, 2 on worker-3
```

Inside is an unchanged Debian on virtax's Linux with our guest module: eight processors, one memory. Then a server is reset:

<!--loss-->
```
$ worker/try/halves/measure reset
1, counts: worker-3 reset 0.46 s after the programs began, with processors [6, 7] there. Foretold 33 ms before:
   nothing is lost. It cost NOTHING; within 35 s 8 of 8 programs went on to their end, and each of their 1200 lines
   and last sums are as without a loss; 0 words wrong, 0 numbers out of their turn; … longest silence of the
   connections that went on 0.87 s (0.17 before the loss); … 90 files it had confirmed: 0 missing, 0 differ; 0
   faults of its kernel
```
<!--/-->

*Reset* is `echo b > /proc/sysrq-trigger`: the kernel stops at once. *Killed* is `kill -9` of a lender's vmm. The power of the
[physical servers](worker/try/halves/results/metal/hardware.md) was cut by their provider's own order.

## What it gives

Measured on <!--servers-->4<!--/--> virtual servers of Google Cloud with 2 processors each, <!--ping-->0.08 to 0.14 ms<!--/--> apart, and held against the best of them alone:

- **Processors.** A machine larger than any server. Our own test program gets <!--speed-after-the-ramp-->3.84 times (1.94 times on 2 physical servers)<!--/--> the work done once it is spread, and
  <!--speed-->3.44 times (1.87 times on 2 physical servers)<!--/--> in a run of 30 seconds with the <!--ramp-->4.2 s<!--/--> that takes.

- **Losses that cost nothing.** Every line of every program was held against a run without a loss.
  - One of four servers reset: <!--reset-->10 losses: 10 cost nothing. Open connections were silent for 0.5 to 0.9 s, and went on<!--/-->.
  - One killed: <!--lost-->30 losses: 30 cost nothing. Open connections were silent for 0.2 to 1.0 s, and went on<!--/-->.
  - One killed, with the kernel busy all the time: <!--lost-kernel-->10 losses: 10 cost nothing, 2 of them not in every way as they should be (2× it answered only after 4 s). Open connections were silent for 0.2 to 1.2 s, and went on<!--/-->.
  - Two killed at the same moment: <!--lost-two-->10 losses: 10 cost nothing. Open connections were silent for 0.3 to 0.5 s, and went on<!--/-->.
- **A home that can be left.** With `vx node drain` the machine moves off its home while it runs. Both of the servers that one began on
  were left like that, and then reset: <!--replaced-->5 of 5 machines ran on with neither of the two servers they began on; the longest silence of an open connection was 0.26 s<!--/-->.
- **A home that is gone for good.** [`vx machine keep`](HALVES.md#when-the-home-itself-dies) takes points of the machine while it runs:
  <!--keep-->10 homes were taken away for good: every time the machine went on by itself on another server, 30.9 s later in the middle, with the same kernel and the same programs, and 0 of the lines they wrote were wrong. On 2 physical servers: every time after the power of 4 homes was cut, 26.4 s later in the middle, and 0 lines were wrong<!--/-->.
- **Room:** <!--memory-->a machine of 11.6 GiB on servers of 7.7: 9.3 GiB of it were written and read back, 3 times over, 0 words wrong. The first write goes at 0.23 GiB/s: this is for room, not for speed<!--/-->.

## Hour after hour

Customers outside place orders. Each answer has a sum of all orders before it, so one that is lost, doubled or out of its place would show in every
answer after it. Meanwhile the servers are lost, one after another.

- **Two Intel servers,** reset: <!--marathon-intel-reset-->203 losses under 1,000 open connections, 305,542,808 orders confirmed, each once and in its place, no connection broken. After a loss nobody was answered for 0.47 s at the middle, 1.61 s or less 99 times in 100 and 1.70 s at the most. Made with build 900ae61c<!--/-->.

<p align="center">
  <img src="docs/readme/losses.svg" width="100%" alt="Orders in each second of a long run: a level line of light, and under it a mark for every reset of a server.">
</p>

<sub><a href="docs/readme/draw">Drawn</a> from the raw file. <a href="https://astride-vm.vercel.app/#printer">The
site</a> prints a receipt for each of these losses.</sub>

## Four days, build by build

Each build was made to fail, and what it has shown is true of that build. Every number stands under its own in
[the ledger](worker/try/halves/results/LEDGER.md), with the raw files and the runs that failed. Together:
<!--history-->
| All long runs of all builds | Losses | Orders confirmed | Wrong | Connections broken |
|---|---|---|---|---|
| Between separate servers | 3,059 | 796,953,392 | 0 | 0 |
| Halves in one server | 14,633 | 697,211,336 | 0 | 0 |
<!--/-->

What was hard (all of it, with the commits, is in [FAULTS.md](worker/try/halves/FAULTS.md)):

| It went wrong | Why | Since then |
|---|---|---|
| Losing any server ended the machine | Others had seen what home did not know yet | Nobody is shown what a borrowed server did before home could go on without it |
| After 904 losses the machine ended | A server died while its part of the memory was on its way | A loss is tried at every step of joining, and the model has them all |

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

A server that was only slow is cut off, and cannot come back with an old page. [HALVES.md](HALVES.md) has the design and the file for each part.

## What was done to break it

| Tried | Came of it |
|---|---|
| The order of memory between processors of all servers | <!--order-->3,545,600 turns, 0 outcomes that x86 forbids<!--/--> |
| Processors sent over and fetched back all the time | <!--moves-->6 machines, 18,927 processors moved, 0.7 billion additions counted twice, 0 machines not as they should be<!--/--> |
| Files confirmed with fsync as servers that lend died | <!--files-->8,179 files it had confirmed, 0 lost<!--/--> |
| A word written all over the memory, looked for on the wire | <!--secret-->307,194 packets, the word in 0 of them<!--/--> |
| New machines one after another | <!--soak-->19 machines, 57 jobs, 0 stood still<!--/--> |

On the way twelve faults of virtax itself came up. Each was shown on virtax as released, and its authors confirmed each:

| Report | What went wrong | Repaired by virtax |
|---|---|---|
| [#3140](https://github.com/boxd-sh/virtax/issues/3140), [#3142](https://github.com/boxd-sh/virtax/issues/3142) | The first two that this work met | in 0.1.29 |
| [#3173](https://github.com/boxd-sh/virtax/issues/3173), [#3174](https://github.com/boxd-sh/virtax/issues/3174), [#3175](https://github.com/boxd-sh/virtax/issues/3175) | Images whose user is not root, and what they keep in `/run` and `/tmp` | merged, for the next release |
| [#3176](https://github.com/boxd-sh/virtax/issues/3176), [#3177](https://github.com/boxd-sh/virtax/issues/3177) | A followed log lost lines, and a kept one had no bound in bytes | merged |
| [#3180](https://github.com/boxd-sh/virtax/issues/3180) | A short `dead_after` called living workers dead | merged |
| [#3183](https://github.com/boxd-sh/virtax/issues/3183), [#3186](https://github.com/boxd-sh/virtax/issues/3186) | A slow machine, or unread input, cut or held every call into it | merged |
| [#3190](https://github.com/boxd-sh/virtax/issues/3190) | The seventeenth name looked up at once was dropped | merged |
| [#3141](https://github.com/boxd-sh/virtax/issues/3141) | A machine that runs KVM itself loses it as it moves | written |

## Run it

It installs as virtax does, from this fork's own release, on two servers or more: x86-64 with KVM, Linux 6.17 or later, ssh and `sudo` without a
password. A cluster of virtax 0.1.29 is upgraded in place by the same
`up`, once its file has the two lines under `[release]` that this `init` writes. It lends once its rules are raised, [an hour after the last
node](https://docs.virtax.dev/setup/upgrades#rules-and-going-back), and stays with this fork's releases from then on.

```sh
curl -fsSL -o virtax-install https://github.com/mohamedwael201193/astride/releases/download/releases/0.1.29-astride.1/virtax-install-linux-x86_64
chmod +x virtax-install && ./virtax-install init     # writes cluster.toml: put your servers and the pool in it
./virtax-install up cluster.toml
```

Then, with [`vx`](https://github.com/mohamedwael201193/astride/releases) and an image:

```sh
vx disk from-image docker.io/library/debian:trixie-slim --name debian       # says the id: $DEBIAN
vx machine create "$DEBIAN" --cpus 8 --memory 2G --wait -- sleep infinity   # more than your largest server has
vx machine list                                                             # its id is $M below
ssh worker-1 'echo b | sudo tee /proc/sysrq-trigger'                        # a server that lends is gone
sudo halves look "$M"                                                       # on the home: the machine runs on
```

`vx machine keep "$M"`, on any computer but the home, has the machine go on if the home dies. `vx machine lend "$M" 2` lends to one that runs already.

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
./verify             # counts the raw results anew, line by line; needs Python only
./verify --control   # the same on tampered results: each has to be caught
./try-it             # a real Linux on three halves in this one server, some of them killed
```

`./try-it` takes one x86-64 server with KVM, Linux 6.17 or later, 4 processors, 16 GB of memory and `sudo`. The halves are processes there, not
servers. The same runs [on every push](.github/workflows/halves.yml). And [by hand](.github/workflows/losses.yml):
<!--on-github-->20 runners of GitHub with 7 kinds of processor killed a half 6,000 times: 1,044,400,044 numbers were written to a device and read back meanwhile, 0 wrong<!--/--> ([their lines](worker/try/halves/results/on-github/losses.txt)).

## Built in the hackathon

All of what this fork adds, from 27 December 2026 on. [The difference to virtax 0.1.29](https://github.com/mohamedwael201193/astride/compare/v0.1.29...main)
is in its commits; those of the first two days were split afterwards.

| Part of virtax | What it can do now |
|---|---|
| Host module | Take a page from a running machine and have it waited for, with KVM as it ships |
| vmm | Let one processor leave while the others run, and go on with it at home if it never comes back |
| Cluster | Lend: who, how many processors, how much memory, and again after every change |
| `vx`, API, SDKs | `vx machine lend`, and the same in TypeScript, Python and Rust |
| Guest | Choose which threads go away, and keep time there |

## Prior work

[vNUMA](https://www.usenix.org/conference/usenix-09/vnuma-virtual-shared-memory-multiprocessor) ran one machine on several servers on Itanium in
2009, [GiantVM](https://dl.acm.org/doi/10.1145/3381052.3381324) with QEMU and a changed KVM in 2020, and ScaleMP and TidalScale sold
it. [FragVisor](https://dl.acm.org/doi/10.1145/3552326.3587452) moved single processors between servers in 2023, and starts again from a checkpoint when
one fails. As far as we know, none of these goes on
with nothing lost when a server in the middle of it is gone. That is what this fork does, on stock KVM and plain TCP.

## Licence

It is based on virtax 0.1.29, by [Boxd](https://boxd.sh), under [its licences](LICENSE), which this fork keeps.
[REUSE.toml](REUSE.toml) says which one is for which file.
