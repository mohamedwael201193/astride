# When its home dies

One command keeps a machine through the loss of its home. Run it on any computer that reaches the cluster's API, but not on the home itself.

A server that lends may vanish at any moment, and nothing has to be done for that. The home is another matter: the machine's memory, its network and its own processors are there. Virtax starts such a machine again from its disks once that server is back. This does not wait for that server.

## Keep a machine

```sh
vx machine keep "$M" --every 15
```

It takes a **point** of the machine every 15 seconds: all of its memory, its processors and its disks at one instant. Points lie in the pool, and the last two are left. The machine runs on while one is taken, on all of its servers.

::figure keep

Once the cluster says that the home is dead, the machine goes on from the newest point on another server that has room. Its kernel and its programs go on in the middle of what they did, and its public ports, its hosts and its names on its networks lead to where it is then.

What came of it: {{goes-back}}.

And with a program that is not ours: {{known-home}}.

## Keep its connections too

What was done since the last point is done once more. If somebody outside has heard of it already, the two no longer agree, and the connection ends. So with `--hold` nobody hears of anything before a point has it.

```sh
vx machine keep "$M" --hold
```

What the machine sends to other servers waits in a queue at its home, until the cluster has agreed that a point with it is ready. If the home dies in between, nobody has heard it, and the machine says it again from where it goes on, under the address that it had. Nor does it wait until the cluster is sure: it goes on elsewhere once its home has said nothing for 0.3 seconds.

{{held}}.

The first server that lends to the machine has its memory all along, so it goes on there without waiting for that. If every server loses its power at once, the last point is in the pool still, and the machine goes on from it once they are back.

## What it costs

- **Time for each answer.** One to another server waits for the next point. That is for a database whose clients count on every answer, and not for a game.
- **Work.** The home writes what changed since the last point into the pool, one point after another. `--every` has it do so less often, and each answer waits for that long.
- **Room.** Another server needs room for the machine.

## Where it ends

- Whoever is on the same server as the machine hears it at once, and is lost with it.
- What the home sends out by its own address, to somebody outside the cluster, does not wait.
- If no point has been taken for a minute the queue is opened, as nobody seems to keep the machine any more.
- It needs `tc` and the kernel's modules `sch_prio`, `sch_plug` and `cls_flower` on the home. Without them `vx machine get` says that nothing waits.
- One `vx machine keep` is enough for a machine. Two would make two of it.

## All it can be told

| Option | What it does |
|---|---|
| `--every SECONDS` | How often a point is taken: 15 unless you say otherwise, and with `--hold` one after another |
| `--hold` | Nothing leaves before a point has it, so that connections go on |
| `--once` | End once the machine went on, rather than keep the one that it is then |
| `--json` | Say where it went on as one object |

It keeps nothing itself. What it needs is in the cluster, so it can be stopped and started again at any time, also in the middle.
