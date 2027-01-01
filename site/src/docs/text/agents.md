# Ask an agent

Five tools let an agent see what each server's death would cost a machine, and do something about it. Emptying a server asks a person each time.

## Connect it

```sh
(cd sdk/typescript && bun install) && (cd sdk/mcp && bun install)
export VIRTAX_API=... VIRTAX_API_KEY=...     # as for vx
claude
```

In a clone of the repository Claude Code finds the tools by itself. Another client that speaks MCP is told to run `bun sdk/mcp/src/index.ts`.

Then ask in plain words: *"Which of my machines would die with worker-0? Have the others lend `sim` six processors, and tell me whether anybody keeps it."*

## The tools

| Tool | What it does |
|---|---|
| `where_it_runs` | The home of a machine, who lends it processors, and what the loss of each of these servers would cost |
| `lend` | Has others run so many of its processors. With 0 they all come home |
| `is_it_kept` | Whether `vx machine keep` looks after a machine, and from how old a point it would go on |
| `what_a_drain_moves` | Which machines would get another home, and which only another lender |
| `drain` | Empties a server while its machines run, or has it take machines again |

## What an agent may not do alone

`drain` waits for a person at each call. It says so in a way that Claude Code follows, whatever else was allowed. Other clients may not ask. It is no lock: whoever has the key can drain without this program.

`drain` also returns at once. Turn the server off only when `what_a_drain_moves`, or `vx node list`, says that it is `drained`.

An agent did all of this on four real servers, and [every call is there with its answer](code:sdk/mcp/README.md).
