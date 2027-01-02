# One machine on several servers: how it works

This is for whoever reads the code. The [README](README.md) says what it is for, what it gains and what it costs. Every
part named here says more in its own first lines, and [`halves/mod.rs`](worker/vmm/src/vm/halves/mod.rs) has the list of
them.

With ten minutes, read these, in this order, all in `worker/vmm/src/vm/halves/`:

1. `pages.rs`: who has a page, as rules with no socket, clock or memory in them, and the tests that go through every order.
2. `kept.rs`: how a lender says nothing that home could not go on from without it.
3. `lost.rs`: what home does when a lender is gone.
4. `kept_model.rs`: that nothing is lost, with a loss at every point; then `two.rs`, the same on real pages.

Most of the work, and most of the faults, were in what is not there: `guest/kernel/c/split.c` and `need.rs`, which decide what
goes away and what comes home.

## The idea in one paragraph

A live move sends a machine's memory and then its processors to another worker, and for a moment both workers have a
part of it. This stops the move there, for as long as you like, towards as many workers as you like. Each of them runs a
vmm with all of the machine's memory and all of its processors, a **half**, and home and each other half agree, page by
page, who has what. A processor runs the machine in one half; in the others a stand-in sleeps in its place.

```
              worker-1 (cpu2, cpu3)
                    |
                    |  pages, page tables, interrupts, device accesses,
                    |  and all that home needs to go on without worker-1
                    |
  worker-0, the machine's home (cpu0, cpu1, disks, network, console)
        |                                                 |
        |                                                 |
  worker-2 (cpu4, cpu5)                          worker-3 (cpu6, cpu7)
```

The workers that lend never speak to one another, and none knows that there are more. The hosts' KVM is used as it
ships. The machine runs virtax's own Linux with three more options and a larger guest module (see [the limits](#its-limits)), and
its programs are told of nothing.

## What virtax gave, and what is new

| Used as it is | Added |
|---|---|
| The host module owns every mapping of a machine's memory | A memory may be in several halves: a fault waits for a page that another has, and home keeps what a page held after it gave it away (`worker/kernel/zig/Apart.zig`, `written.zig`) |
| A move saves and sets all processors at once | One processor leaves and arrives alone while the others run, and can be looked at from outside (`arch/x86_64/state.rs`) |
| Workers reach each other's vmms for a move | The same way leads to those that lend, with a key for each machine |
| The cluster's rules place a machine, and refuse one larger than any worker | The seventeenth rules lend: who, how many processors, how much memory, and again after every change (`cluster/src/apply/lent.rs`) |
| The guest module and init | They choose which threads go away (`guest/kernel/c/split.c`, `guest/init/src/lent.rs`) |

`vx machine lend MACHINE N`, the API and the three SDKs ask for it. A machine larger than its worker is lent the rest
without being asked. `vx machine get MACHINE` says who is to lend; `sudo halves look MACHINE`, on its home, who does at this
moment, which processors are away and what the loss of each server would cost.

## A page

One half may write a page, or any number may read it: of the halves, that is, that home still counts with. Home alone puts
all asks in an order, one page at a time. Before it lets one half write, it has told each other that could read the page to let go of
it, and does not wait for their answers: whatever else a half hears comes from home too, on the same line and after that word. So a processor
there may read the old page for a moment still, but nothing that it has heard by then is younger than that page, and no program can tell. The rules for two are in `halves/pages.rs`, and what binds several
together is in `halves/star.rs`: no socket, no clock and no memory in either, and the vmm runs those same functions. The
tests go through every order in which things can happen to a page, and check in each state that no half reads a copy that is old by anything it has heard,
that nobody writes what another was not told to let go of, and that whoever waits can still be served. A second test runs every short
program against the rules and against one plain memory and wants the same outcomes: that is what makes it x86's memory and
not something weaker. What a half sends unasked is bounded in the model; the number of writings is not.

`halves/two.rs` runs halves in one process on real pages of the host module, and
[`litmus.c`](worker/try/halves/litmus.c) asks the same of real processors on several servers.

## Page tables

A processor may write to the machine's page tables even as it only reads through them. So a table could never be shared to
read, and the top ones would cross all the time. Each half keeps a copy of its own of every table, a twin
(`halves/twins.rs`, `star_tables.rs`). Before a half says anything by which another could learn what was done here, it sends
what changed in its twins. A stale entry in a TLB is what x86 allows until an interrupt says otherwise, and that interrupt
comes behind the change.

## Interrupts and devices

KVM drops an interrupt for a processor it does not have. So each half has all of them, and in the place of an absent one
runs a stand-in: a few lines of 32-bit code in a memory slot of their own, halted until something interrupts them. KVM
delivers to it by its own rules, the handler says its vector with one `OUT`, and the other half sends the same to the real
one (`halves/standin.rs`), through home if both are away. The devices stay at home. What a processor that is away reads and writes of them is done there,
once, whatever becomes of its half (`halves/devices.rs`).

## When a server is lost

As far as we know none of the systems named [below](#work-this-stands-on) does this for a whole machine; what it is made of is older. A server that lends can be gone at any moment, with processors of
the machine in the middle of anything, and the machine goes on with all of it: the programs that ran there too. What these did
in the last moments, and nobody had seen, they do once more. (A machine with more memory than home has room for needs home's disk
for that: [below](#more-memory-than-any-server-has).)

The rule is the one by which a pair of fault tolerant machines answers its network: **nobody sees anything of a far half
that home could not go on from without it.** Whatever a far half says that shows what its processors did, a page they
wrote, an entry of a table, an access of a device, an interrupt, goes out as one message, a lot (`halves/kept.rs`). The
processors there are held out of the machine for that moment, and with what is said go

- what each of them is at, wherever in a program or in the kernel;
- what every page holds that this half has alone and that was written since the last lot.

Home acts on a lot whole or not at all, and lays the bytes into its own memory under the mark that the page is elsewhere:
nothing can read them there. When the half is gone, the marks are taken away, and its processors go on at home from the last
lot (`halves/lost.rs`). Since then nobody had seen anything of them. So the machine that goes on is one that could have
been without any loss, with those processors held still for a moment.

What makes that hard is in the edges. A device must not be written twice, and what was read must read the same again. An
interrupt that had been sent and not yet taken has to come again. A half that is only cut off runs on for seconds, and must
have no way to show anybody anything. `kept_model.rs` goes through all of that in every order, with a loss at every point,
and finds each of the mistakes that were planted in it.

Exactly:

- **When a lot goes.** With anything that shows what was done there; once 8 MiB were written; and otherwise every 50 ms, or every
  half second where lots take long. That is as much as is ever done again.
- **How long the processors there stand still for it.** Until all that they did is in its place, which as many threads as the server has
  processors compare and write down; not until it is sealed and sent. Nothing overtakes it, as the line stays locked. One of them may wait
  for a page of home's just then, inside KVM, and that page comes over the same line: so a lot that not all come out for is given up after 2 ms
  and tried again 1 ms later, for up to a second.
- **What is in it.** Beside the pages: for each processor the read of a device that it waits for, by its number, and what it wrote to one
  that home has not been told of; and how many of the interrupts sent there its half had taken. What changed in a twin goes in
  the same message, ahead of the rest.
- **What home keeps for it.** What each processor was as it was sent, until the first lot has it; the last answer that each had from a
  device; and every interrupt that no lot has counted yet.
- **A page is asked back, and the half that wanted it is lost.** The next one that wants it waits all the same until the one that was
  asked has answered. And a page that a half puts back by itself is no answer to an ask that crossed it.
- **A lender that cannot go on,** as when its KVM fails a processor, says nothing of it and is gone, so that home takes it for lost. What
  the machine itself did to end that processor it does once more at home. A lender that fails like that again and again is asked again and
  again: nothing counts that yet.
- **A second loss while the first is dealt with** waits for its turn (`measure lost --at-once 2`).
- **Words that were on their way.** What home has not acted on when it gives a half up is dropped. That connection is not read again, and a server that lends
  once more does so on a new one with a new key: nothing of the old half can be taken for the new one's.
- **An interrupt that crosses its processor on the way home** is kept until that processor is back, and given to it there.

A model says nothing of what is not in it. This one had been through 135 million states when an AI agent that was given the code to
read found two faults that it could not know: a page that home has already is given with no bytes, and one that had been zeros in
between was taken for the one it had been before; and a processor was looked for on a lost half though it had come home and
only not begun to run. Both are in it now, and both are among the planted mistakes. A lock alone on its page is all zeros
while it is free, so a real Linux showed the first one at once when asked for that (`worker/try/halves/locks.c`): nine
counts of 635,487 lost, and none since.

A third was in none of the models and in none of the tests, and ended a machine from which no server had been lost. A lender
gives home the pages that nothing has written a stretch at a time, and names the stretch by its first page. Home forgot what
it had at hand of that page even if it was not one of them, and could not lay in the next change to it. That takes a page
which is the first of 512, written, told, and written again after one beside it was asked for. After 732 kills of
a lender's vmm and a hundred million orders it had never come up. A queue of real programs met it within the hour. So real programs run for
hours now as well, and the test shows it in four seconds.

Then three more AI agents were each given a part of the code to read whole and to break, a day before the end. Of what they found fourteen
things held and are repaired, each with a test. Three of them could end a machine that had what it needed to go on: a lender whose KVM
failed a processor and said so; a second loss, if the first took more than three seconds; and a lender whose kernel kept registers that
home's did not know. None had come up in any run.

A lot costs a write of what changed, and nobody can be told anything before it has gone. So a program that writes more than the
line takes cannot run at its full speed there and be kept whole as well: how far it is ahead of what home has would grow for
as long as it runs. It is slowed, and it alone. The next lot goes once 8 MiB were written, and the processors that wrote the
most of a lot stay out of the machine until the line has taken it. The machine gains nothing by having such a program there, so
the vmm brings it home like any other that does not, and there it has its full speed again (`worker/try/halves/floods.c`).

What is written again and again is said again in part only. Home keeps such a page at hand as it was told it, and the lot
has the words that changed and where they are (`halves/parts.rs`). To find them the lender compares: it can leave a page
writable and look at it for each lot, or protect it and be told of the next write by a fault. Neither is right for every page,
so each run of 64 pays for its own: what was looked at in vain for as long as a fault would have cost is protected, and is left open
again once it is written (`halves/marks.rs`). That costs at most twice what the better of the two would have, whatever the
program does next.

A program that writes all over a large memory loses in another way. It meets a protected page at almost every write. The host counts that as time
in which the machine ran. So each lender measures once what such a fault costs there, which differs many times over between a
server and one that is a virtual machine itself, and counts the faults of each processor (`halves/faults.rs`). What goes into
them is no work done. Where home has a processor for it, such a program comes home. Before that, eight of them on other servers hardly came on at all.

How long the machine stands still depends on how the server goes. If its vmm is killed or its kernel ends the connection, home
knows at once. A server that is without power, or is reset, says nothing: after 0.4 seconds of silence, four words that did not come, it is
taken for gone. If it was only held up for that long, that costs the way home and back and nothing else. Until then whoever needs one of its pages waits, at home or on another lender.

Then the cluster lends the machine processors again.

## The line

Every server that lends holds memory of the machine, its secrets too: trust each as you trust the home. What follows is about
whoever listens between them.

What goes between two servers is the machine's memory. The line is sealed (`halves/sealed.rs`): a key made for this machine
and this once, X25519 for the connection, AES-256-GCM for each record. Who listens learns how much is said and when. The key comes over the channel by which virtax's
workers speak to each other, which is not sealed itself: against somebody who sits between them and changes what they say, this
line is as safe as that one.

An ask for a page shows no more than that somebody wants it, and nothing in the machine can tell, so it need not wait for the lot that is being sent. It has a
connection of its own (`Asks` in `halves/talk.rs`), and says how much was said of that page before it on the other one: home acts on
it once it has heard all of that. And an ask that comes after its half has made the page a
table of both, or let go of it, is nobody's any more: home drops it as it hears it, and the half asks again if it still wants the page. The models of two pages and of a page table go through every order in which the two
connections can deliver, and find both faults when home does not wait or does not forget.

## What a vmm may do beside that

Whoever breaks out of a machine is in its vmm first. That ran as root, with every capability, in the sight of the whole server; and one that
lends holds the memory of a machine whose home is elsewhere. Now it gives all of that up before it has a second thread
(`worker/vmm/src/jail.rs`), at home and where it lends:

- **A user of its own**, whom nothing else on the server is, that can gain no right. Of root's capabilities it keeps one, to read, as what machines
  start from is root's alone.
- **A file system of its own**: seven devices, the storage server's socket, kernels and assets to read, and of `/proc` itself alone. The server's disks, its
  secrets and the sockets of other vmms are not refused to it, they are not there.
- **No file made, no program run, no process begun**, no socket but to files and the network, and there only the ports of the lines between halves (Landlock, seccomp).
  The list of calls is one of what is refused: a call that no test met must not end a machine.
- **Little that it can use up**: memory of its own up to half of the server's, 4,096 threads, no file over 512 MiB, its log too.
- **Its own disks**: the storage server knows each vmm by its user, and serves it what its worker gave it.
- **Its own memory**: the host module binds a vmm to the first memory that it takes, which is before anything of the machine runs, for as long as it lives
  (`worker/kernel/c/bound.c`).

`worker/vmm/tests/jail.rs` tries each attack twice, as root, where it has to work, and in the jail. An attack that fails in both proves nothing, and the
test fails then. Where a server cannot have the jail no vmm runs: it ends, and says why. `VIRTAX_JAIL=off` in the worker's environment is how to run without.

What it does not do: a vmm that was taken over still has its own machine, its network and its disks. The kernel itself, KVM and the host module are
open to it as far as it calls them. And the other servers of a machine still hold its memory, as the section before this one says.

## What a thread takes with it

A thread that is sent to another server would find nothing of its program there and ask for page after page. So its memory
goes ahead of it. The guest module says which thread goes where before it runs there, and home sends along the tables of its
memory, its stack and what it used last, for as long as nobody waits for anything else (`halves/follows.rs`, `along.rs`). What a processor waits for always goes
first. The lender maps all that came at once (`halves/sight.rs`), so that the first touch of each page is no fault. When the
program ends, what came for it goes back, and when it goes home its memory goes with it in the same way: a hundred
megabytes in a fifth of a second. Asked for page by page they took ten seconds.

## Which threads go away

A thread that computes gains by a processor of its own on another server. One that keeps the kernel busy loses there: the
kernel is what all processors share, and each thing it touches is a page to be fetched. Linux cannot know that, and gives an
idle processor whatever waits, most often a program that has just begun, which is nothing but work for the kernel.

So the machine's guest module places them (`guest/kernel/c/split.c`). Each takes the step itself, on its way back to its
program. A thread stays at home until it has computed for a tenth of a second and has to take turns with another that
computes. Then it is sent to a processor that has nothing to do, one at a time, and none while those at home wait for pages a
lot. Two that share a lent processor part in the same way. One that sleeps away without computing much wakes at home.
One that takes memory from the kernel all the time, thousands of new pages a second, stays at home: each of them is
an entry in lists that all processors share. A program goes whole: its other threads wake where it lives, for with one at home and one away the pages that both use
go to and fro.
And ten times a second home reckons what the machine gains by each: what it gets done there, less what the processors at
home wait on its account (`halves/need.rs`). If that is nothing, it comes home, for longer each time.

Each can seem to gain while all of them together lose. So home also reckons what the whole machine gets done against what
its own processors did alone. If that is not a tenth more for three seconds, everything comes home, and nothing is sent for eight
seconds, then sixteen, up to two minutes. A lender with nothing to do gives back what programs wrote there, in the
background, so that home is then as fast as a server by itself. What such a machine loses is meant to be the tries, and is not always. Eight programs that each write
24 MiB and have the disk read straight from that memory (`O_DIRECT`) did a round in 0.9 s on one server alone, and in up to 174 s on four
with nothing lost: 3 of the 8 had not ended after 244 s ([the run, which did not pass](worker/try/halves/results/not-passed/lost-held.txt)); programs whose threads share what they write can be several times slower as well.

A program with much memory has more to move. It goes once it has computed for a tenth of a millisecond for each of its
pages: a program of 100 MB after two and a half seconds.

The module remembers programs by the file they are of. One of a kind goes first, alone, and one with much memory later than
others: that is a guess, and with 100 MB a dear one. If it is still there after two and
a half seconds, the others of its kind follow; if it was had home, none goes for a minute, then two, up to sixteen. And
once a kind is known to compute for long and to do well, the next one that is started while home is busy begins on a lent
processor, before it has any memory: then none has to follow it.

While they are at home, threads that keep a processor busy take longer turns, a second and up to three for one with much
memory. That is most of the way from the kernel's own short turns to having two at a time.

What the kernel does by itself had to be kept from looking. A processor at home that balances its load reads the queue of each
other processor, and those of lent ones are three pages each that change all the time. Now only one that has nothing to do
looks there, five times a second. And the module itself tells time by the processor's own counter: the kernel's is written at home
on every tick, and to read it from another server is to fetch its page.

A Linux kernel also shares memory between its processors on every tick, 250 times a second. A processor that is away
ticks when the module says that something is due there: a timer, or the end of a turn. The pages that ticks are known to use
are fetched before them, and the others ahead as they followed one another the last times (`halves/rounds.rs`, `ahead.rs`,
`chains.rs`). And the machine's kernel is told that a processor there which runs a program has let go of
all that the kernel shares, and to do its housekeeping elsewhere (`nohz_full`): else whoever frees something waits until each
of them has ticked.

A program's threads share one more thing, the map of its memory, and each change of that map takes its one lock. C's allocator
gives a larger piece back to the kernel as it is freed and asks for another a moment later. Threads on four servers took that
lock from each other two thousand times a second, and stood still for it. So init tells the programs of such a machine to keep what
they free, and to have the addresses for each thread's part at once (`GLIBC_TUNABLES`, in `guest/init/src/environment.rs`), unless whoever starts them says something of the allocator. Such
a program stays as large as it once was. Programs with another allocator, or none of glibc, are as they were.

## When the home itself dies

Nothing above needs a server that lends. The home it does need, and virtax leaves a dead worker's machines with it until the server is
back. But a point of virtax is all of a machine at one instant, and it lies in the pool. A machine on several servers is captured like any
other, in two or three seconds and while its programs run on. So:

```sh
vx machine keep MACHINE --every 15
```

takes one point after another and leaves the last two. Once the cluster says that the home is dead (`dead_after` in `cluster.toml`, 30 seconds
unless given), it tells the machine that was to stop, so that its server does not run it again, copies the disks of the newest point,
starts the machine from there on whichever worker has room, has it lent its processors again, and sends its public ports, its hosts and its
names on its networks to where it is. The kernel and every program go on in the middle of what they did (`cli/src/keep.rs`).

It keeps nothing itself: what it needs is in the cluster, so it may run on any computer that reaches the API, but not on the home, and be started
again at any time, also in the middle: the machine has a label by then that says what is being done with it. One is enough for a machine; two
would make two of it. It goes by the cluster's word for the *server*: a home that is alive and only cut off runs its machine on until it is heard
again, and is told to stop then. The machine that was, its disks and the last two points stay until you remove them. Leave `dead_after` as it is:
a worker is heard about every ten seconds, and with 5 living ones were called dead.
What the machine did since the last point is done once more. What it sent to the world since is not taken back, and its connections end and
have to be made again: for a computation that is a pause, for a database whose clients count on every answer it is not enough.

### With its connections open

```sh
vx machine keep MACHINE --hold
```

A connection ends with its home for one reason: the other side has heard something that whoever goes on does not know. So nobody is told
before somebody else knows it. One other server **follows** the machine: the first that lends to it and surely has room for all of it, or else the one with the most memory
left. What the machine sends to other servers waits at its home, in a queue of the kernel's made for this (`sch_plug`;
`worker/network/src/held_back.rs`), until that server has on its disk what the machine was at when it sent it.

One **save** goes like this (`worker/bin/src/work/mirror.rs`):

1. The machine has sent something. A mark goes into the queue: what came before it is what this save lets out.
2. The machine is held still where it is, on all its servers. Its vmm says what its processors and devices are at, the host module
   says which pages were written since the save before, and the storage server what its disks got since. All of it is of one instant.
3. It runs on. What changed goes to the server that follows it: of a page that is written again and again only the pieces that differ.
4. That server writes it down with one write that is on its disk when it returns (`worker/bin/src/followed.rs`), and says so.
5. The queue opens up to the mark.

If the home dies in between, nobody has heard it. The machine goes on from there, on the server that followed it and under the address that it had, and
says it again. TCP on the other side has only waited. While nothing is sent nothing is saved, so a machine that only computes pays nothing.

Saves are numbered without a gap, and each row of them begins with a point in the pool, which is taken every two seconds and says its own number. To go
on is that point with every save after it laid over. If one is missing, or if the point was followed and the journal is not there, the machine is **not** had go on, and
says why: somebody may have heard what would be missing. If the server that follows it falls silent, what is sent waits for the points in the pool instead, which takes
some tenths of a second, until another row has begun. Once a machine went on, its journal is closed for good, so a home that was only cut off can have
nothing more written there and nothing more let out.

Nor has it to wait until the cluster is sure that the home is dead, which takes half a minute. A home that is alive and only cut off does
no harm: nothing that the machine says there is heard. So it goes on elsewhere once its home has said nothing for 0.1 seconds, or at once if its worker says
that the machine's run ended there. The cluster lets
go of a machine that is held back without a word of its worker, by the eighteenth of its rules (`cluster/src/rules.rs`).

The machine is on several servers all the while, and neither a save nor a point brings anything home. Home could go on without all of the others at any
moment: of each page that is elsewhere it has what the page held at the last lot, and of each processor what it was at
([when a server is lost](#when-a-server-is-lost)). So what home has at one instant is the whole machine, as if all of the others had just been lost, and
that is what is saved (`halves/point.rs`). Home's own processors are held still, a gate lets no lot through, and then memory, processors,
devices and disks are of the same instant. What the others did since their last lot is not in it, and nobody has seen it.
A processor that is at a device just then, or on its way, makes the instant a bad one, and the next is tried a moment later. If none is good for a
quarter of a second the machine is brought together for a point, as `vx machine capture` does for anybody else's.

Where it goes on, its memory is there before it is needed: the server that follows it has the memory of its points all along, and of each
point only what changed since the one before has to come (`worker/bin/src/work/ahead.rs`). Where it was on several servers it is on one alone
for four seconds after that, and is parted again then: that stops it for some tenths of a second, and whoever is connected to it has just waited. It is a
copy and no more: where it would take more than half of what the server has left there is none, and the memory comes from the pool then.

Nor do its clients wait longer than they must. Each of them has asked in vain meanwhile, and TCP waits twice as long after each time. So as soon as the machine runs
it tells every client that it has a connection with, by ICMP, that the way to it was lost. TCP takes that for the reason of the silence, takes its last doubling back and asks again
at once ([RFC 6069](https://www.rfc-editor.org/rfc/rfc6069); `guest/kernel/c/peers.c`). A client that had not asked in vain makes nothing of it, and no connection ends by it.

What was written to the disks since virtax last made a layer of them goes with the point, as long as it is no more than 3 MiB, and is put on the copies
of the disks before the machine runs. What a machine is shown of its release, 12 MB that never change, lies beside the first point, which stays.

If every server is lost at once, the last point is in the pool still and the saves since are on the disk of the one that followed it. Once they are back the home finds
that the machine's run ended there, does not start it anew from its disks, and it goes on from both (`worker/bin/src/work/unseen.rs`).

What it costs, and where it ends:

- An answer to another server waits for a save: how long is measured with every loss of a home ([what was measured](worker/try/halves/results)). The machine is
  held still for some milliseconds for each, so a program that computes *and* answers all the time computes less.
- To begin takes some seconds. The first point has all of the machine's memory, and the machine is brought together for it as for anybody's: a client may wait up to
  three seconds for an answer then, once.
- One save carries 80 MiB of changed memory. A machine that changes more than that between two of them waits for a point in place of it, as does one whose disk got more than 3 MiB meanwhile, and then another row
  begins: an answer waits for up to two seconds then.
- The journal takes 384 MB of the disk of the server that follows, and the disk has to be one that keeps what it says it has written.
- If the home and the server that follows it are both lost for good, the machine does not go on by itself: that is two losses at once.
- Two lenders lost within the same instant in which the machine is held still for a save, with a disk of it waiting for a page that only the second had: the first loss would wait
  for the save, the save for the disk, and the disk for the second loss. The machine ends after two minutes then. That was read out of the code; no run has met it, nor the ten in which [two were
  lost at once](worker/try/halves/results/lost-two.txt).
- Whoever is on the same server as the machine hears it at once, and is lost with it. What the home sends out by its own address, to
  somebody outside the cluster, does not wait either, unless [it leaves by another server](#the-connections-that-it-opens-to-the-world).
- A home that is cut off is not a dead one, and may run its machine on. Nothing that it says is heard: no save is said to be there, so its queue
  stays shut. If no point has been taken for a minute the queue is opened, as nobody seems to keep the machine any more, but only once the
  cluster's leader has said that the machine is still this worker's. What waits of a machine that went on elsewhere is dropped.
- The machine that was is removed before the next one begins, as two cannot have one address. If whoever keeps it is stopped in
  just that second, start it by hand: `vx machine create --point`, with the address.
- A worker that is replaced makes the queue anew. For some thousandths of a second then what the machine sends does not wait, so do not replace the home's
  worker in the very moment in which that server dies.
- It needs `tc` and the kernel's modules `sch_prio`, `sch_plug` and `cls_flower` on the home, and one worker holds back fifteen machines. Without them, and for the
  sixteenth, `vx machine get` says that what the machine sends does not wait. It is kept all the same: it goes on from its last point, once the cluster is sure that its home is dead, and
  its connections may end.

`vx machine keep MACHINE --hold --rehearse` does all of this once with a home that is well. A home that is taken for dead by mistake is a case that the design has to bear anyhow, so anybody may try it on a machine in use.

### The connections that it opens to the world

```sh
vx machine keep MACHINE --hold --outside
```

What a machine says to a computer outside the cluster goes out by the address of a server, and the kernel of that server knows which answers are the machine's. That server is its home,
so these connections end with it, though the machine goes on. With `--outside` each connection that the machine opens from then on leaves by the server that
follows it. That one translates it, and it is where the machine goes on.

- virtax has half of this. After a live move a machine's connections go on through the worker that it left: the programs in the kernel note them there
  and wrap each packet for it. Here each new one is noted so as it is opened, with the worker that follows the machine in the place of the one that it left
  (`leaves_anew` in `worker/ebpf/src/maps.rs`).
- So it goes through the tunnel, and waits there like everything else that the machine sends to another server: no computer outside hears what the follower does not know.
- When another machine gets an address, a worker has its kernel forget all connections of the one that had it. A machine that goes on is a new one to the cluster, and has the
  address of the one that it was. It says which one that was, and its connections stay (`forget_the_hosts_tracking` in `worker/network/src/network.rs`).
- It ends where the follower does: if that server is lost, these connections end, though the machine lives. That is why it is asked for, and not the rule. Those that the machine
  had before, and those from a port that a public port points at, leave by its home as ever. After a loss those that went on leave by the new home, so a second loss ends them.

### Who agrees that the home is dead

**Who does all of this?** The cluster itself, once `vx machine keep MACHINE --hold --by-cluster` has told it to. That writes a label on the machine and ends. The control node that leads looks for
such machines and keeps them ([`kept.rs`](control/bin/src/kept.rs)), with the same code that the command runs ([`keeper`](keeper/src/lib.rs)) over its own API. If it dies, the next one that leads finds
in the cluster all that there is to know, and goes on where that was left, also in the middle of a move. One that leads no more lets go at once, and whatever it still asks for nobody agrees to, so there are never two keepers.
Its key to its own API is made anew each time that the node starts, and is written down nowhere.

The home is taken for silent once five knocks within 0.1 s were not answered, each of which had all of that time.

The cluster has to agree to all of this, and it agrees through one control node that leads. If that one was on the home, another one has to be chosen first, which virtax does after one to two seconds
of silence. So a control node that leads looks once in a second whether its server is the home of a machine that is kept so, and offers the lead to the
next one while nothing is wrong (`control/bin/src/elsewhere.rs`). In a test with three of them, and changes proposed all the while, that takes some hundredths of a second and no change is lost.
Nothing rests on it but time: who leads is decided by Raft as ever. The cluster does not know which control node and which worker share a server, as each has an address of its own; a control node
tells whether an address is its own server's, and asks that of itself alone. If all of them are beside such homes the lead goes round, less often each time, up to ten minutes apart.
With a single control node on the home, nobody is left to agree: put it elsewhere, or have three. And if a third one does not hear
the one that leads, its own asks for votes may keep the lead from leaving: then the loss of both takes [some seconds](worker/try/halves/results/not-passed/held-leads-two-cut-off.txt), and no more.

## More memory than any server has

A machine that is shown nodes to its kernel gives a program memory of the node it runs on. Each node's part has its house on
the server that runs its processors, and before the machine uses it the untouched pages go there with no more than a bit
for each (`halves/rooms.rs`). Where home has no room for all of the memory, a half gives back what it borrowed of another's
part once it has too much of it. A part of such a machine's memory is nowhere else then, and it ends with any of its servers, unless home
has a disk for the rest.

### Going on without one of its servers

virtax can put memory away on a worker's disk (`put_away` in the cluster's configuration): its host module has so much of machines' memory in
memory, and what nothing has used for longest in one file, and brings it back in the fault that touches it. Where the home of such a
machine does that, and its file has room, home keeps what every page elsewhere held at the last lot, as it does of any other machine, and the rest of
[what is done for a loss](#when-a-server-is-lost) is the same, to the letter. Only where home's copy lies is new. Nothing can touch the
copy of a page that is elsewhere, so the module puts these away first, and home's memory is left to what the machine uses there. When a server is
lost its pages are home's as they lie, most of them on the disk, and come back as they are touched (`halves/disk.rs`).

```toml
overcommit = 1.0
put_away = { file = "/var/lib/virtax/put-away", size = "16GiB" }
```

- **The worker decides it as the machine starts** (`keeps_the_rest` in `worker/bin/src/work/lent.rs`): with the file, all that this server may ever have to
  hold has to have room, of every machine on it. If not, or if it puts nothing away, all is as it was. `halves look` says for each
  lender what its loss would cost, and the worker's log says which of the two it is.
- **With `overcommit` above 1** the cluster may take the machine for one that fits a single server, and put it there whole, on its disk for the rest.
  That is virtax's own way to have a large machine, and not this one. And what is placed on the home later could take the room in the file that was reckoned with as
  this machine started, which is not looked at again. With 1.0 neither happens.
- **A disk takes less than a line brings.** Home takes in what a lender says only while its module is not behind with what it has to put away. So a
  program that fills such a machine's memory from other servers is soon as slow as home's disk writes, and what one lender reads of another's passes through home and its
  disk too.
- **After a loss it is slow for a while.** The memory that was there is on home's disk, and is read from it as it is touched, up to 64 pages at a time where they were
  put away together. The processors that were there run at home, beside home's own.
- **A server that says nothing is taken for gone after 3 seconds,** not after 0.4, as it is not had back: until then whoever needs one of its pages waits. One whose vmm ends is gone at once.
- **It takes no other server in the place of a lost one** for as long as it runs, and goes on with those that are left: without any of them at last, from home's memory and
  disk alone.
- **The home needs memory of its own beside that:** some 160 MiB for each server that lends, twice. Without a `keep` in `put_away` virtax leaves a server 2 GiB, which was too
  little on one of 8: the kernel ended the vmm there. With `keep = "4GiB"` it ran. And the storage server wants 20 GiB of the same disk free beside the file.
- **Leave `keep` and `put_away` as they are while such a machine runs.** Its vmm learns both as it starts. If the worker is given a larger `keep` later, home goes on putting memory away
  for the old one and the machine all but stands still. We found this on the last day and left the build as it was measured; a machine that starts after the change is well.
- **If the file is ever full,** whoever needs a page that has no room waits until there is some, for as long as that takes: that is why the room is reckoned before.
- The file is for the loss of the others. If home itself loses its power the machine starts again from its disks, as ever.

## What such a machine does when asked for something else

Pausing, capturing, hibernating, resizing, moving: the worker first has the vmm bring the machine together at home, then asks for
it as virtax always did, and the machine is lent its processors again after. So none of those paths learned about halves. One that is larger
than its worker runs on it whole for that moment, slowly. One with more memory than any server cannot be brought together at all:
while it runs all of these are refused, with that reason.

## Its limits

- A program whose threads write the same memory all the time, or that starts processes all the time, gains nothing. It ends up
  at home and has what home has.
- A program of many threads gains by so much less as they tell one another something more often, and as they write more between two such
  words: each has all that its server changed go home first. Primesieve's sixteen take their numbers from one counter
  and rewrite megabytes meanwhile: on two servers of 8 processors they are done in [four fifths of the time](worker/try/halves/results/metal/known.txt), not in half of it.
- A program that forks all the time with much memory of its own is slow away, and is brought home.
- While all processors at home are busy, a program that writes all over a large memory stays away and gets next to nothing done
  there, until there is room for it.
- A program that writes more than the network takes is as slow as the network while it is away, for the second or two until it is
  brought home. Threads that are *bound* to processors there cannot be brought home, so after five seconds or so
  the processors come home themselves and take turns with the others; they are tried again after eight seconds, then sixteen, up to two minutes. A
  program that computes alone for a moment now and then has them tried each time, and is slow for a good part of it.
- A lent processor that sleeps is woken for the timers that the module knows of: those that were set while it was lent, sixteen at a time. For
  any other it looks once a second, so that one may be a second late there (`worker/try/halves/naps.c`).
- Eight programs that begin at once and write their output line by line hold up everything at home for a second or two.
- The home is not like the other servers: a machine's processors, memory, network and the newest writes to its disks are there. Unless the
  machine is kept, it starts again from its disks once that server is back, as virtax has it, and
  [on no other](https://docs.virtax.dev/setup/worker-failure). One that is kept [goes on elsewhere](#when-the-home-itself-dies), and with `--hold`
  [its connections do too](#with-its-connections-open), at the price of answers that wait for a point. A flush is answered before the write is on any disk, so a home
  without power can lose the last of them, [up to 2 GiB for each disk](https://docs.virtax.dev/internals/storage). None of that is
  changed here.
- After a move, a connection that the machine opened itself still [leaves through its old home](https://docs.virtax.dev/build/move) for up
  to an hour, and can end with it.
- Home needs room for all of the memory for a loss to cost nothing, in its memory or [with its disk](#going-on-without-one-of-its-servers). Beside that it
  keeps up to 160 MiB for each server that lends, of what it was told last, and so does each of them. No placement counts these.
- The Linux of every machine is built for this, lent or not: `NO_HZ_FULL` with time counted at each entry of the kernel, huge pages for
  those who ask, and `MEMORY_FAILURE` (`guest/linux/configs`), beside a probe in the scheduler.
- A page that two servers write takes hundreds of microseconds to go there and back. That is the network, twice.
- x86-64 with KVM. Tried on AMD, and for less long on Intel. The servers under one machine were always of one kind; two were physical ones, all others virtual.
- A machine that boots a system of its own (`--kind efi`) can be made larger than its server too, and runs, but all of its processors
  stay at home and share what home has: it is virtax's guest module that says which threads may leave. Tried once, with Debian 13's own kernel.
- A server lends only to one whose KVM keeps the same registers of a processor, which is the same kernel and kind of processor as a rule: what
  only one of them knows could not come home. It says so, and another is asked.
- Lending is the seventeenth of the cluster's rules, and `keep --hold` needs the eighteenth, so that every control node and worker needs this build before it can be asked for.
  A cluster that is upgraded raises its rules [an hour after its last node](https://docs.virtax.dev/setup/upgrades#rules-and-going-back), unless `raise_after` says otherwise. Lending
  begins then, and from then on the cluster cannot go back to virtax's own releases. A later release of virtax may mean something else by
  the seventeenth rules, so do not put this on a cluster that has to follow virtax.
- Not tried with a machine on several servers: hosts that wake a machine, EVPN; and `put_away` only at the home of one with [more memory than any
  server](#going-on-without-one-of-its-servers). Most was measured with the pool in virtax's test store that speaks S3; the loss of a home, of a
  lender and in the middle of a long count [over NVMe/TCP as well](worker/try/halves/results/over-nvme). Two such machines on the same servers [did 0.95 times the work of one](worker/try/halves/results/beside.txt). A server lends all the processors it has, however busy its own machines keep them.

What was measured has its raw file beside it here. The other numbers on this page are sizes and times that the code has, and its files are named where they are.

## How it is tested

| What | Where |
|---|---|
| Every order of a page's life for two and for several halves, and every short program | `cargo test -p virtax-vmm --lib halves::` |
| The same protocol written a second time, in TLA+, by an AI agent that had this page and not the code; 19 planted mistakes found | [`worker/try/halves/tla`](worker/try/halves/tla) |
| The death of a home, in TLA+: nobody has heard what the machine that goes on does not know. 8 planted mistakes found, of which four had been ours | [`Kept.tla`](worker/try/halves/tla/Kept.tla) |
| A loss at every point of what home is told, 36 planted mistakes found; every three short programs with two losses with `--ignored` | `... halves::kept_model` |
| Halves on real pages, processors and stand-ins on KVM | `... halves -- --ignored`, as root, with the host module |
| A real Linux on three halves in one server, some of them killed, each check with a control that has to fail | `worker/try/halves/several`, and for each commit before it comes to main by `.github/workflows/halves.yml` |
| The cluster's old states and logs still give the same state | `cargo test -p virtax-cluster` |
| Mistakes planted in the code one at a time, each must be found | `worker/try/halves/mistakes` |
| What virtax asks of its host module before a release: 145 tests on a kernel as Ubuntu ships it, 114 of them on the module that a server builds from the package | `worker/kernel/try/gate`, `release/module-passed` |
| Hours in which customers place orders and servers are lost, killed or reset | `worker/try/halves/marathon` |
| On four servers of a cloud: speed, order of memory, losses, everyday use, real programs, a machine larger than any server | `worker/try/halves/measure` |

What was printed is in [`worker/try/halves/results`](worker/try/halves/results).

## Work this stands on

[vNUMA](https://www.usenix.org/conference/usenix-09/vnuma-virtual-shared-memory-multiprocessor) ran one machine on several
servers on Itanium in 2009. [GiantVM](https://dl.acm.org/doi/10.1145/3381052.3381324) (VEE 2020) did it with QEMU and a
changed KVM, and [FragVisor](https://dl.acm.org/doi/10.1145/3552326.3587452) (EuroSys 2023) moves single processors between
servers while the machine runs, starts such a machine again from a checkpoint when a server fails, and moves it away from one
that is likely to. Products did it as well (ScaleMP, TidalScale). The idea is theirs. That nobody outside may see what could
still be undone is from fault tolerant pairs of machines, such as
[Remus](https://www.usenix.org/conference/nsdi-08/remus-high-availability-asynchronous-virtual-machine-replication) (NSDI 2008);
that memory which several share can be saved along with the rules by which it is shared is from
[Wu and Fuchs](https://doi.org/10.1109/12.54839) (1990); and that a part of a kernel may be lost and the rest go on is from Hive
and Cellular Disco.

What is tried here is to have it all as an ordinary part of a platform, with the hosts' KVM as it ships and plain TCP, for a
machine that is captured, hibernated and moved like any other; and to have a server in the middle of it gone, and the machine
go on after some seconds at the most with nothing lost.
