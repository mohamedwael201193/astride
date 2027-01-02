# What was measured

Each file is what [`measure`](../measure) printed, whole: the servers and the build at its top, a control that had to be found, and one line of
numbers at its end. `./verify` at the root of the repository counts those numbers again from the lines above them.

| File | What was asked |
|---|---|
| `refused`, `made` | The same machine of 8 processors, asked of virtax 0.1.30 as it was released, on two servers of four, and of this fork, on four servers of two |
| `speed`, `programs`, `daily` | What a machine on several servers gains and loses against one server |
| `ordinary` | What a machine pays that is lent nothing |
| `flight` | What its processors did, looked at from outside every tenth of a second while one server is lost and another takes its place |
| `lost`, `lost-*`, `reset`, `marathon/` | Servers that lend are lost while programs run |
| `home`, `replaced`, `goes-back` | The home is lost; the home is left; the home is gone for good, and the machine goes on from its last point |
| `held`, `held-on`, `held-silent`, `held-leads`, `held-rehearse` | The home is taken away for good with clients connected and numbers that they saw confirmed on the disk; `held-on`: the machine that went on is kept as well, so its first answers wait too; `held-silent`: the home is only cut off, and comes back; `held-leads`: the control node that leads the cluster was on it; `held-rehearse`: nothing is lost, and the home is only taken for dead (`vx machine keep --rehearse`) |
| `world` | The same, and the connections are those that the machine itself made to a computer that is no part of the cluster (`vx machine keep --hold --outside`) |
| `postgres-home` | PostgreSQL's home is taken away for good while 16 clients work and a transaction is open |
| `answers` | What one small answer takes of a kept machine, quiet and busy, and of the same machine not kept |
| `jail` | What somebody who has taken over a vmm could try: each thing as root, as every vmm ran before, and in the jail (`worker/vmm/tests/jail.rs`) |
| `together` | The same, and every server loses its memory at the same moment |
| `games.jsonl.gz` | Ten games of chess against a machine on four servers, ten looks a second, a server reset in nine of them (`worker/try/plug/record`) |
| `known` | A number that everybody can look up, counted by Debian's own program while a server is lost: reset, or, in `metal`, without power |
| `known-home` | The same count, and the server that is lost is the home: `vx machine keep` has it go on |
| `postgres` | A database that is not ours: what its clients saw confirmed is there after each loss of a server under it |
| `over-nvme/` | Three of the same questions with the pool on a raw NVMe namespace over TCP, in place of a bucket: [how](over-nvme/README.md) |
| `metal/` | The same questions, asked of two physical servers: [what these are](metal/hardware.md) |
| `beside` | Two machines on the same servers, and a server lost under both |
| `memory`, `larger` | A machine with more memory than any server; `larger`: and one of its servers is lost |
| `order`, `moves`, `secret`, `safe`, `asked`, `soak`, `waits` | The order of memory, processors sent and fetched, what is on the wire, what else is asked of such a machine |

**Which worker and which control node:** the files name the vmm, which is the same in all that are of this build. The rest changed beside it on 2 January: first the connections to the world, the lead that leaves a home, and saves that carry more, then the cluster as the keeper of a machine.
`held`, `together`, `world` and `held-leads` have the cluster as the keeper where their first lines say `--by-cluster`. `held-on`, `held-silent`, `held-rehearse`, `postgres-home` and `lost` are from the hours before that, with the command as the keeper and the same worker. `made`, `jail`, `known`, `speed`, `postgres` and `larger` are
from the night before, on a cluster with one control node: nobody keeps a machine in them. All others came after.

**Real programs:** one that did not run to its end somewhere is named as failed at the end of its file.

**The servers** are virtual ones of Google Cloud, so KVM is nested in them. What was set on them beside this fork is in
[`as-measured`](../as-measured), and was set for the runs on one server as well. The pool is virtax's own test store, on one of them. `~/after-reset.sh`
in a file's "made by" is that script, after a check that the module loaded at boot is this fork's. "Power" in files made before 30 December means a reset
by `echo b > /proc/sysrq-trigger`, as in `killed.py`.

**Every run of every build** is in [LEDGER.md](LEDGER.md), and the files of earlier builds are in [`earlier-builds`](earlier-builds). [What went wrong](../FAULTS.md) says what each repair was for.

**On GitHub's own runners,** which anybody can ask for by hand: [`on-github/losses.txt`](on-github/losses.txt), a line from each. The halves are processes there, not servers.

**Ten homes lost while two of the three control nodes could not hear each other** are in [`not-passed/held-leads-two-cut-off.txt`](not-passed/held-leads-two-cut-off.txt): a fault of the lab's network, which nobody had seen until then. All 40 connections went on and no answer was wrong,
but in the tenth round the lead could not leave the home, as the third node, which did not hear the leader, asked for votes of its own all the while. The next answer came after 6.5 s. It was measured again with the network whole.

**A run that says two confirmed writes were missing** is [`not-passed/held-on-6503d89b.txt`](not-passed/held-on-6503d89b.txt), of an earlier build. The tool asked the machine for its files with a command, and took one
that was refused for a file without words; commands were refused now and then while that build saved a machine. In twenty more homes lost with the same build, with a tool that asks again, none was missing. That this was the cause is likely and not
proved, as the old file does not say what the command answered. The build that is here makes such a command wait.

**What failed is kept too:** [`marathon-ended-early`](marathon-ended-early) and [`marathon-earlier-builds`](marathon-earlier-builds) say why each run is in no sum.
[`not-passed/lost-held.txt`](not-passed/lost-held.txt) is a whole run of this build that did not pass. In its 16 losses nothing was lost. But where the disk reads
straight from memory that programs write (`direct`), the machine on four servers was so slow with nothing lost that 3 of 8 programs did not end in their time. [`lost-held.txt`](lost-held.txt) is its other half (`forks`), asked again alone.
[`not-passed/waits.txt`](not-passed/waits.txt) says what a lent server waits for. Its control, a program that should wait for next to nothing, waited for 0.14 s in a second, so nothing is
claimed from it.
