# What it is for

Long computations that are in one machine already, share little between their threads, and need more processors than their server has.

## It gains

A program gains when each of its threads computes in memory of its own. Then each thread can live on another server and has little to ask of the rest. Hashing and simulation are of this kind. A program whose threads now and then take a number from one another gains as well, but [less](/docs/threads#many-threads-of-one-program).

On servers with two processors each, our own test program did {{speed-after-the-ramp}} the work of the best server alone, once it was spread. With the {{ramp}} that this takes, it was {{speed}} in a run of 30 seconds.

## It does not

- **Threads that write the same memory.** The page goes to and fro between the servers, and each trip is a trip over the network.
- **Builds, and whatever starts many short processes.** The kernel is what all processors share, and starting a process is nothing but work for the kernel.
- **Work that splits by itself.** If it can be several machines, let it be several machines. That is simpler.

The machine sees most of this by itself and has such threads home: [how it decides](/docs/threads). It is not always right. [Every program that was tried](/results#programs) is listed with what came of it, those that lose as well.

## The home

One server is the machine's home. Its memory, its disks and its network are there, and nothing is lost as long as it lives. If it dies, [`vx machine keep`](/docs/keep) has the machine go on from its last point, and with `--hold` its connections go on as well. While the machine runs its home can be left: `vx node drain` moves it to a server that has room.

For a loss to cost nothing, home needs room for all of the machine's memory. A machine with more memory than any server has can be made too, but part of it is then on one server only, and `halves look` says that it would end with that one.
