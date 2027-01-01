# The game

The computer on [the first page](/) is one Linux machine on four servers. It plays chess, and a server under it is reset in the middle of its thinking.

## What is shown

On {{games-day}} we played {{games}} games against the real machine, on {{games-where}}, and everything was written down ten times a second. In {{games-reset}} of them a server was really reset: each of the three that lend, in each of the machine's three thoughts. The one that is left was not touched.

Your press picks the game in which that server was reset in that thought. From there on you see what happened:

- **The valves** are the machine's eight processors. One glows where a processor runs.
- **The moves under them** are what the engine on that processor looks at. Each has moves of its own, and the arcs over the board are the same moves.
- **The needle** is how many positions all eight look at in a second. It falls to nothing while nobody is answered, and comes back lower.
- **The count** is of all positions for this move. It does not begin again.

Everything that is drawn comes from that record. Only the lights that fly home are ours: nothing flies there, as home has had all it needs since the last [lot](/docs/lots).

## Why the game is always the same

It is an old trap. You take a pawn that you should have left, and every move after that is forced. So all of these games have the same moves, and differ only in what was done to the servers.

## The engine

It is written for this, and it is small. One runs on each processor of the machine, with memory of its own, and each thinks about other moves than the rest. When one is lost with its server, it goes on at home from the last lot. Nobody starts it again, and it does not know that anything happened.

It goes on thinking in your time as well. So all four servers are at work at any moment, and there is no good moment to press.

## Play it live

If the page offers **Play it live**, the four servers are there now. You play white, and the red buttons reset real servers. One at a time: the next can be reset once that server lends again. What you see then is asked of the servers twice a second. If they stop answering, the page says so and shows nothing that it did not hear.

## Play it on your own servers

The programs are in [`worker/try/plug`](code:worker/try/plug/): `engine.c` thinks, `chess` serves the game inside the machine, and `plugs` runs on its home and resets a server when it is asked to. `record` is what wrote these games down.
