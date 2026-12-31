# virtax-mcp

Five tools with which an agent sees on which servers a machine runs, has other servers lend it processors, sees whether it
would outlive its home, and empties a server. Each is one or two calls of the [TypeScript SDK](../typescript) with the rights of the key that it is given.

```sh
cd sdk/typescript && bun install && cd ../mcp && bun install
claude mcp add --transport stdio --env VIRTAX_API=$VIRTAX_API --env VIRTAX_API_KEY=$VIRTAX_API_KEY astride -- bun "$PWD/src/index.ts"
```

In a clone of this repository Claude Code finds it by itself, by [`.mcp.json`](../../.mcp.json), once both variables are set and it was asked whether it may.

Then ask in plain words: *"Which of my machines would die with worker-0? Have the others lend `sim` six processors, and tell me whether anybody keeps it."*

| Tool | What it does |
|---|---|
| `where_it_runs` | The home of a machine, who lends it processors, and what the loss of each of these servers would cost |
| `lend` | Has others run so many of its processors; 0 has all at home again that the home has processors for |
| `is_it_kept` | Whether `vx machine keep` looks after a machine, and from how old a point it would go on if its home died now |
| `what_a_drain_moves` | Which machines would get another home, and which only another lender |
| `drain` | virtax's own drain: empties a server while its machines run, or has it take machines again |

**`drain` returns at once.** The server may be turned off only when its membership is `drained`: `what_a_drain_moves` says so, as `vx node list` does.

**`drain` waits for a person at each call.** It says so with `_meta["anthropic/requiresUserInteraction"]`, which Claude Code
[asks for whatever else was allowed](https://code.claude.com/docs/en/mcp), on a phone as well through
[Remote Control](https://code.claude.com/docs/en/remote-control) where that is turned on. Other clients see only the usual hints, and may not ask. It is no
lock: who has the key can drain without this program.

What it does not do: it does not say whether a server has room for what would move there, for only the cluster knows at that
moment, and says why a machine waits. What a loss would cost is what the design says; what the vmm itself says at this instant is
`halves look MACHINE` on the machine's home. An agent that was begun in a machine by `vx machine exec` ends as that machine moves.

## Asked by Claude Code, on a real cluster

On 31 December 2026 Claude Code 2.1.358, with this server from a fresh clone and no other tool for it, was told: *"I have to service the server worker-1
today."* It was to say what is there and what a death would cost, to have a processor lent, and to empty that server. Four servers, eleven calls, all five tools:

| | What it asked | What it was told |
|---|---|---|
| 1, 2 | `where_it_runs`, `what_a_drain_moves` | `web` has its home on worker-1, `sim` on worker-0 |
| 3, 4 | `is_it_kept`, twice | `web` is, from a point 4 s old. `sim` is not, and how to keep it |
| 5 to 7 | `lend` one of `sim`'s processors, and both again | the cluster chose worker-1, so a drain now concerns `sim` as well |
| 8 | `drain` worker-1 | a person was asked, and said yes 23 s later |
| 9 to 11 | all three again | `web` runs on worker-3 and is kept still, worker-2 lends to `sim`, and nothing is left on worker-1 |

It ended with: "don't turn the server off yet", since no tool could tell it that the server was drained. That was a gap of ours, and `what_a_drain_moves`
says it since. [Every call with its answer](proof/claude-code.json), as Claude Code wrote it down.

`bun test` runs all five through a real client against the SDK's own fake cluster.
