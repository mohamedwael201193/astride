# Placing threads

A thread that computes gains by a processor of its own on another server. One that keeps the kernel busy loses there. Linux cannot know that, so the machine's guest module decides.

## Who goes, who stays

::figure threads

- A thread stays at home until it has computed for a tenth of a second and has to take turns with another that computes. Then it is sent to a processor that has nothing to do. They go one at a time, and none goes while those at home wait for pages a lot.
- One that sleeps away without computing much wakes at home.
- One that takes memory from the kernel all the time, thousands of new pages a second, stays at home. Each of them is an entry in lists that all processors share.
- A program goes whole. With one thread at home and one away, the pages that both use would go to and fro.

The code is in [`split.c`](code:guest/kernel/c/split.c).

## Was it worth it

Ten times a second home reckons what the machine gains by each thread: what it gets done there, less what the processors at home wait on its account. If that is nothing, the thread comes home, for longer each time.

Each can seem to gain while all of them together lose. So home also reckons what the whole machine gets done against what its own processors did alone. If that is not a tenth more for three seconds, everything comes home, and nothing is sent for eight seconds, then sixteen, up to two minutes.

## It remembers

The module remembers programs by the file they are of. One of a kind goes first, alone. If it is still there after two and a half seconds, the others of its kind follow. Once a kind is known to compute for long and to do well, the next one that is started while home is busy begins on a lent processor, before it has any memory. Then none has to follow it.

## Many threads of one program

They gain too, and by less the more often they tell one another something, and the more they write between two such words: before each word all that its server changed goes home. Primesieve's threads take the next number from one counter many times in a second, and rewrite megabytes in between. So sixteen of them on two servers are done sooner than eight on one, and not in half the time: {{known}}.

For some days they gained nothing at all, and we took that for how it is. It was three faults of ours: [the last of those that a run found](/docs/faults#things-a-run-found).

## One lock

A program's threads share the map of its memory, and each change of that map takes its one lock. C's allocator gives a larger piece back to the kernel as it is freed, and asks for another a moment later. Threads on four servers took that lock from each other two thousand times a second, and stood still for it.

So init tells the programs of such a machine to keep what they free, and to have the addresses for each thread's part at once, unless whoever starts them says something of the allocator. Such a program stays as large as it once was. Programs with another allocator are as they were.
