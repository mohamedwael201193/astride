# When its home dies

One command keeps a machine through the loss of its home. [The cluster itself can do it](#who-keeps-it), or the command, on any computer that reaches the cluster's API but the home itself.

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

What was done since the last point is done once more. If somebody outside has heard of it already, the two no longer agree, and the connection ends. So with `--hold` nobody hears of anything before another server has it.

```sh
vx machine keep "$M" --hold
```

One other server **follows** the machine. What the machine sends waits in a queue at its home for some milliseconds. Meanwhile what changed in the machine since the last time goes to that server, which writes it to its disk and says so. Then the queue opens.

If the home dies in between, nobody has heard what was waiting. The machine goes on where it was followed, under the address that it had, and says it again. Nor does it wait until the cluster is sure: it goes on once its home has said nothing for 0.1 seconds.

{{held}}.

And if the home is not dead, but only cut off for a while? {{silent}}.

A database of somebody else: {{postgres-home}}.

{{answers}}.

The first server that lends to the machine and surely has room for all of it is the one that follows it, and has its memory all along. If every server loses its power at once, what was written down is on disks still, and the machine goes on from it once they are back.

If anything that was written down is missing, the machine is not had go on, and says why. Somebody may have heard what is missing.

## Try it first

```sh
vx machine keep "$M" --hold --rehearse
```

This takes the home for dead though it is well. Ten seconds after another server began to follow the machine, it goes on there, with its connections open, and the command ends. {{rehearse}}.

## Who keeps it

The cluster does, if it is told to once:

```sh
vx machine keep "$M" --hold --by-cluster
```

The command waits until another server follows the machine, says which, and ends. From then on the control node that leads the cluster is the keeper, and the next one that leads after it. Nothing of yours has to run. The machine that it becomes after a loss is kept in the same way.

Have a machine kept from its beginning with a label:

```sh
vx machine create "$DEBIAN" --label kept-by-cluster=hold -- sleep infinity
```

`hold-outside` is the same with `--outside`. `vx machine keep "$M" --let-go` ends it, and the machine runs on.

Without `--by-cluster` the command itself is the keeper, for as long as it runs. That is good for a try, or for a cluster where only some control nodes have this build. With `--label keep=yes` in the place of a machine it keeps all that have the label. Run it on a computer that is none of the workers.

## And those that it opens itself

A machine also calls others: an API, a database somewhere else. Those connections leave by the address of its home, and end with it. With `--outside` each one that the machine opens from then on leaves by the server that follows it, which is where the machine goes on:

```sh
vx machine keep "$M" --hold --outside
```

{{world}}.

If the server that follows it is lost, these connections end, though the machine lives. So ask for it where the machine calls more than it is called.

## Who agrees that the home is dead

The control nodes do, and one of them leads. The lead leaves a server as soon as that is the home of a machine that is kept so. So both are not lost at once.

{{leads}}.

Have three control nodes, on three servers. With a single one on the home, nobody is left to agree.

## What it costs

- **Time for each answer.** One to another server waits until what changed is written down there. The numbers above say how long that is.
- **Work.** The machine is held still for some milliseconds each time that it sends something. One that only computes is not held for that. Every two seconds a point goes into the pool.
- **Room.** Another server needs room for the machine, and 384 MB of its disk for what it writes down.

## Where it ends

- Whoever is on the same server as the machine hears it at once, and is lost with it.
- What the home sends out by its own address, to somebody outside the cluster, does not wait, unless it is kept with `--outside`.
- One worker holds back fifteen machines. What a sixteenth sends does not wait, and `vx machine get` says so: it goes on once the cluster is sure that its home is dead, and its connections may end.
- If the home and the server that follows the machine are both lost for good, it does not go on by itself.
- If no point has been taken for a minute the queue is opened, as nobody seems to keep the machine any more.
- It needs `tc` and the kernel's modules `sch_prio`, `sch_plug` and `cls_flower` on the home. Without them `vx machine get` says that nothing waits.
- One keeper is enough for a machine. Two `vx machine keep` for the same one would make two of it. While the cluster keeps it, `vx machine keep` is refused.

## All it can be told

| Option | What it does |
|---|---|
| `--label KEY=VALUE` | In place of one machine: every one that has it, now and later. `--tag` and `--name` as well |
| `--every SECONDS` | How often a point is taken: 15 unless you say otherwise, and 2 with `--hold` |
| `--hold` | Nothing leaves before another server has it, so that connections go on |
| `--outside` | With `--hold`: what the machine opens to the world from then on leaves by the server that follows it |
| `--by-cluster` | With `--hold`: the cluster itself keeps it from then on, and the command ends |
| `--let-go` | The cluster keeps it no more |
| `--rehearse` | With `--hold`: take the home for dead once, to try it |
| `--once` | End once the machine went on, rather than keep the one that it is then |
| `--json` | Say where it went on as one object |

It keeps nothing itself. What it needs is in the cluster, so it can be stopped and started again at any time, also in the middle.
