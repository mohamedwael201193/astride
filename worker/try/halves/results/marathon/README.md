# Runs of `marathon`

Where an `about.json` says "real" servers, it means separate ones with a network between them: virtual servers of Google, as the type it names says.

Customers outside a machine place orders in it while the servers under it are lost. In each directory:

- `about.json`: when, where and how, and the git tree of `worker/vmm` that ran
- `losses.jsonl`: each loss, one in a line, as it happened
- `customers.jsonl`: each second, what the customers had had; the last line is what each of them heard at the end
- `end.json`: how it ended, and the machine's own journals, read whole at the end
- `kernel.log`: the machine's own log

What the customers of a long run had is packed (`.gz`). `worker/try/halves/marathon told DIRECTORY ...` counts all of it anew. Losses on one server and on several are never added up. Runs that
ended before their time are in [`marathon-ended-early`](../marathon-ended-early), those
on builds that had a fault in [`marathon-earlier-builds`](../marathon-earlier-builds).
