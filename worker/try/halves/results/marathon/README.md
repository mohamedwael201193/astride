# Runs of `marathon`

Customers outside a machine place orders in it while the servers under it are lost. In each directory:

- `about.json`: when, where and how, and the git tree of `worker/vmm` that ran
- `losses.jsonl`: each loss, one in a line, as it happened
- `customers.jsonl`: each second, what the customers had had; the last line is what each of them heard at the end
- `end.json`: how it ended, and the machine's own journals, read whole at the end
- `kernel.log`: the machine's own log

Files of long runs are packed (`.gz`). `worker/try/halves/marathon told DIRECTORY ...` counts all of it anew. Losses on one server and on several are never added up. Runs that
ended before their time are in [`marathon-ended-early`](../marathon-ended-early).

In `intel-killed-1` one customer waited for 19 seconds, at the very beginning: the shop let in one of 1,000 that stood at its door each time it wrote its journal. That was the
program's own way, not the machine's, and it lets in all of them since. No customer waited for as much as two seconds after that.
