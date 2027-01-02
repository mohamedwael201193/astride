# Commands

Three commands are new. Everything else is [virtax's own](https://docs.virtax.dev/).

| To | Use |
|---|---|
| Make a machine larger than a server | [`vx machine create`](#vx-machine-create) |
| Lend processors to one that runs | [`vx machine lend`](#vx-machine-lend) |
| Have it go on if its home dies | [`vx machine keep`](#vx-machine-keep) |
| See what each loss would cost | [`halves look`](#halves-look) |
| Empty a server | [`vx node drain`](#vx-node-drain) |

## vx machine create

A machine with more processors than its server is lent the rest without being asked.

```sh
vx machine create "$DEBIAN" --cpus 8 --memory 2G --wait -- sleep infinity
```

## vx machine lend

Lends processors to a machine that runs.

```sh
vx machine lend "$M" 2                     # two of its processors run elsewhere
vx machine lend "$M" 2 --from worker-3     # on this server
vx machine lend "$M" 0                     # all come back
```

`--from` may be given more than once: the first server runs as many as it has, then the next. Without it the cluster picks. With `0` those processors stay away that the machine has more than its own server.

The API and the TypeScript, Python and Rust SDKs ask for the same.

## vx machine keep

Keeps a machine through the loss of its home. [A page of its own](/docs/keep) says what it does and what it costs.

```sh
vx machine keep "$M" --every 15            # until you end it
vx machine keep "$M" --hold                # its connections go on too
vx machine keep "$M" --hold --outside      # and those that it opens to the world
vx machine keep "$M" --hold --rehearse     # try it now: its home is well, and the machine goes on elsewhere
vx machine keep --hold --label keep=yes    # every machine with this label, those made later too
vx machine keep "$M" --once --json         # end once it went on, and say where it is
```

## vx machine get

Says who is to lend: `Lent: 2 on worker-1, 2 on worker-2, 2 on worker-3`.

## halves look

On the machine's home, says who lends at this moment, which processors are away, and what the loss of each server would cost.

```sh
sudo halves look "$M"
```

## vx node drain

Moves the machines of a server elsewhere, so that it can be taken out of service. For a machine on several servers this works for its home too, when another server has room for it.

```sh
vx node drain worker-0
```

## Try and check

```sh
./try-it             # a real Linux on three halves in this one server, some of them killed
./verify             # counts the raw results anew, line by line; needs Python only
./verify --control   # the same on tampered results: each has to be caught
```
