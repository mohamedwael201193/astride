# Every run, by build

Made by [`ledger`](../ledger) from the raw files beside it. `ledger --check` counts them again.

The part of the code that makes a machine live on several servers was built many times in three days. Each time a fault was found, by a run, by a model or by somebody who read the code,
it was repaired and what counts was measured anew. **A number of an earlier build is true of that build and is no proof for this one**, so the README takes its numbers from the build that is here or
names the other. Nothing was thrown away: all of it is here, the runs that failed too.

## The builds

| Build (`worker/vmm`) | When | What came after it, and why | What was measured on it |
|---|---|---|---|
| `before-29-dec` | 28 December | A server that lent processors took the machine with it when it was lost, as `deaths` shows. From here on nothing is seen of a lender that home could not go on from. | [alone](earlier-builds/before-29-dec/alone.txt), [deaths](earlier-builds/before-29-dec/deaths.txt), [order](earlier-builds/before-29-dec/order.txt), [programs-one-round-home-only](earlier-builds/before-29-dec/programs-one-round-home-only.txt), [refused](earlier-builds/before-29-dec/refused.txt), [reset](earlier-builds/before-29-dec/reset.txt), [soak](earlier-builds/before-29-dec/soak.txt), [speed](earlier-builds/before-29-dec/speed.txt), [turns](earlier-builds/before-29-dec/turns.txt) |
| `ccf7f95a` | 29 December, 01:24 UTC | The rules and the first planted mistakes only. | [mistakes](earlier-builds/ccf7f95a/mistakes.txt), [rules](earlier-builds/ccf7f95a/rules.txt) |
| `7299b638` | 29 December | A half whose port was taken did not begin again: a fault of the tool. | [h1](marathon-ended-early/h1) |
| `2a406a74` | 29 December, 03:02 UTC | A program that wrote more than the line carries was lost with its server; since then it is slowed and brought home. | [daily](earlier-builds/2a406a74/daily.txt), [lost-kernel](earlier-builds/2a406a74/lost-kernel.txt), [lost-two](earlier-builds/2a406a74/lost-two.txt), [lost](earlier-builds/2a406a74/lost.txt), [memory](earlier-builds/2a406a74/memory.txt), [reset](earlier-builds/2a406a74/reset.txt), [rules](earlier-builds/2a406a74/rules.txt), [speed](earlier-builds/2a406a74/speed.txt) |
| `bd49d46c` | 29 December | A page that came back as zeros could undo one write. | [resets-1](marathon-earlier-builds/resets-1) |
| `6b9eb651` | 29 December | A server that died while its part of the memory was on its way ended the machine. | [h2](marathon-ended-early/h2) |
| `2645b72f` | 29 December | The tool waited for a loss that had been already. | [h4](marathon-ended-early/h4) |
| `40f1c566` | 29 December | A page that came back as zeros could undo one write. | [intel-killed-1](marathon-earlier-builds/intel-killed-1) |
| `38570874` | 29 December | Two rare faults found by reading the code. | [intel-killed-2](marathon-earlier-builds/intel-killed-2), [lab-killed-1](marathon-earlier-builds/lab-killed-1) |
| `eeb23a73` | 29 December, 08:13 UTC | On one server the store that stands in for a bucket ran out of memory. Real programs hardly gained. | [intel-killed-3](marathon-earlier-builds/intel-killed-3), [L1](marathon-ended-early/L1) |
| `2f1e8cc2` | 29 December, 10:47 UTC | A processor's clock could jump by the time its server had been up. | [N1](marathon-ended-early/N1), [N2](marathon-ended-early/N2), [N4](marathon-ended-early/N4) |
| `0db154c3` | 29 December | The planted mistakes only. | [mistakes](earlier-builds/0db154c3/mistakes.txt) |
| `a58e5280` | 29 December | The model only. | [states](earlier-builds/a58e5280/states.txt) |
| `bc53f8e6` | 29 December, 23:52 UTC | The home's disk had less room than virtax keeps free. | [intel-full-disk](marathon-ended-early/intel-full-disk) |
| `900ae61c` | 30 December, 02:19 UTC | Nothing was lost on it. Virtax 0.1.27 came out, and three hostile reviews of the merged code found faults that no run had met. | [home](earlier-builds/900ae61c/home.txt), [lost-kernel](earlier-builds/900ae61c/lost-kernel.txt), [lost-two](earlier-builds/900ae61c/lost-two.txt), [lost](earlier-builds/900ae61c/lost.txt), [memory](earlier-builds/900ae61c/memory.txt), [replaced](earlier-builds/900ae61c/replaced.txt), [reset](earlier-builds/900ae61c/reset.txt), [speed](earlier-builds/900ae61c/speed.txt), [intel-killed](marathon/intel-killed), [intel-reset-1](marathon/intel-reset-1) |
| `37d4e41a` | 30 December, 06:34 UTC | The merge of virtax 0.1.27, before those reviews. | [made](earlier-builds/37d4e41a/made.txt), [ordinary](earlier-builds/37d4e41a/ordinary.txt) |
| `429626d3` | 30 December, 08:31 UTC | Virtax 0.1.28 came out. On physical servers two faults were found that Google's had never shown, and threads of one program gained nothing on two of them. | [asked](earlier-builds/429626d3/asked.txt), [daily](earlier-builds/429626d3/daily.txt), [flight](earlier-builds/429626d3/flight.txt), [home](earlier-builds/429626d3/home.txt), [lost-everywhere](earlier-builds/429626d3/lost-everywhere.txt), [lost-flood](earlier-builds/429626d3/lost-flood.txt), [lost-held](earlier-builds/429626d3/lost-held.txt), [lost-kernel](earlier-builds/429626d3/lost-kernel.txt), [lost-two](earlier-builds/429626d3/lost-two.txt), [lost](earlier-builds/429626d3/lost.txt), [memory](earlier-builds/429626d3/memory.txt), [moves](earlier-builds/429626d3/moves.txt), [order](earlier-builds/429626d3/order.txt), [programs](earlier-builds/429626d3/programs.txt), [replaced](earlier-builds/429626d3/replaced.txt), [reset](earlier-builds/429626d3/reset.txt), [rules](earlier-builds/429626d3/rules.txt), [safe](earlier-builds/429626d3/safe.txt), [secret](earlier-builds/429626d3/secret.txt), [soak](earlier-builds/429626d3/soak.txt), [speed](earlier-builds/429626d3/speed.txt), [waits](earlier-builds/429626d3/waits.txt) |
| `986c9cd7` | 30 December, 21:05 UTC | The first on physical servers. It hung there after the third power cut, and where a kernel guards itself against Meltdown it knew one of a program's two top tables only. | [metal-rehearsal](marathon-ended-early/metal-rehearsal) |
| `9dbd8a9c` | 31 December, 03:36 UTC | Virtax 0.1.29 came out, and took the sixteenth rules for itself. What was asked of the physical servers was asked of this one. | [known](earlier-builds/9dbd8a9c/known.txt), [lost](earlier-builds/9dbd8a9c/lost.txt), [made](earlier-builds/9dbd8a9c/made.txt), [metal-known](earlier-builds/9dbd8a9c/metal-known.txt), [metal-postgres](earlier-builds/9dbd8a9c/metal-postgres.txt), [metal-programs](earlier-builds/9dbd8a9c/metal-programs.txt), [metal-speed](earlier-builds/9dbd8a9c/metal-speed.txt), [postgres](earlier-builds/9dbd8a9c/postgres.txt), [speed](earlier-builds/9dbd8a9c/speed.txt) |
| `bf902120` | 31 December, 07:41 UTC | A home could not be lost with connections open, a server that came back held the machine up for three seconds, and a program went nowhere unless the machine was told. | [beside](beside.txt), [daily](daily.txt), [asked](earlier-builds/bf902120/asked.txt), [known-home](earlier-builds/bf902120/known-home.txt), [known](earlier-builds/bf902120/known.txt), [lost-kernel](earlier-builds/bf902120/lost-kernel.txt), [lost-two](earlier-builds/bf902120/lost-two.txt), [lost](earlier-builds/bf902120/lost.txt), [made](earlier-builds/bf902120/made.txt), [memory](earlier-builds/bf902120/memory.txt), [moves](earlier-builds/bf902120/moves.txt), [order](earlier-builds/bf902120/order.txt), [postgres](earlier-builds/bf902120/postgres.txt), [replaced](earlier-builds/bf902120/replaced.txt), [reset](earlier-builds/bf902120/reset.txt), [safe](earlier-builds/bf902120/safe.txt), [secret](earlier-builds/bf902120/secret.txt), [speed](earlier-builds/bf902120/speed.txt), [flight](flight.txt), [goes-back](goes-back.txt), [home](home.txt), [lost-everywhere](lost-everywhere.txt), [lost-flood](lost-flood.txt), [lost-held](lost-held.txt), [ordinary](ordinary.txt), [soak](soak.txt) |
| `5d776f64` | 1 January, 00:58 UTC | Each point of a kept machine brought it home first, so an answer took five seconds and a home's death ten. | [held](earlier-builds/5d776f64/held.txt), [known](earlier-builds/5d776f64/known.txt), [made](earlier-builds/5d776f64/made.txt), [metal-held](earlier-builds/5d776f64/metal-held.txt), [metal-known](earlier-builds/5d776f64/metal-known.txt), [metal-speed](earlier-builds/5d776f64/metal-speed.txt) |
| `e631a80a` | 1 January, 04:02 UTC | A point and a processor that moves waited for each other, for twenty seconds, if they met. A lender lost while the machine was long held still could end it. | [held-on](earlier-builds/e631a80a/held-on.txt), [held](earlier-builds/e631a80a/held.txt), [known](earlier-builds/e631a80a/known.txt), [lost](earlier-builds/e631a80a/lost.txt), [made](earlier-builds/e631a80a/made.txt), [postgres](earlier-builds/e631a80a/postgres.txt), [speed](earlier-builds/e631a80a/speed.txt), [together](earlier-builds/e631a80a/together.txt), [known-home](known-home.txt), [store-killed](marathon-ended-early/store-killed) |
| `6503d89b` | 1 January, 13:08 UTC | Its vmm ran as root, and a command into a kept machine was refused now and then. Made over virtax 0.1.29. | [made](earlier-builds/6503d89b/made.txt), [together](earlier-builds/6503d89b/together.txt) |
| `6cb3244d` | 1 January, 23:35 UTC | **The build that is here.** | [answers](answers.txt), [asked](asked.txt), [held-leads](held-leads.txt), [held-on](held-on.txt), [held-rehearse](held-rehearse.txt), [held-silent](held-silent.txt), [held](held.txt), [jail](jail.txt), [known](known.txt), [larger](larger.txt), [lost-kernel](lost-kernel.txt), [lost-two](lost-two.txt), [lost](lost.txt), [made](made.txt), [memory](memory.txt), [moves](moves.txt), [order](order.txt), [postgres-home](postgres-home.txt), [postgres](postgres.txt), [replaced](replaced.txt), [reset](reset.txt), [safe](safe.txt), [secret](secret.txt), [speed](speed.txt), [together](together.txt), [world](world.txt) |

## Hours of losses, with customers outside

Every order has to be confirmed once, in its place, over a connection that never breaks.

| Run | Build | Servers | How lost | Losses | Orders confirmed | Wrong | Connections | Broken | Minutes | Came to its end |
|---|---|---|---|---|---|---|---|---|---|---|
| [h1](marathon-ended-early/h1) | `7299b638` | halves in one server | vmm killed | 1,299 | 41,036,692 | 0 | 100 | 0 | 21 | no |
| [resets-1](marathon-earlier-builds/resets-1) | `bd49d46c` | separate | reset | 120 | 9,364,188 | 0 | 100 | 0 | 25 | yes |
| [h2](marathon-ended-early/h2) | `6b9eb651` | halves in one server | vmm killed | 904 | 42,271,600 | 0 | 200 | 0 | 16 | no |
| [h4](marathon-ended-early/h4) | `2645b72f` | halves in one server | vmm killed | 811 | 33,410,124 | 0 | 1,000 | 0 | 15 | no |
| [intel-killed-1](marathon-earlier-builds/intel-killed-1) | `40f1c566` | separate | vmm killed | 281 | 43,464,384 | 0 | 1,000 | 0 | 24 | yes |
| [lab-killed-1](marathon-earlier-builds/lab-killed-1) | `38570874` | halves in one server | vmm killed | 2,304 | 122,616,224 | 0 | 1,000 | 0 | 40 | yes |
| [intel-killed-2](marathon-earlier-builds/intel-killed-2) | `38570874` | separate | vmm killed | 443 | 64,987,712 | 0 | 1,000 | 0 | 36 | yes |
| [intel-killed-3](marathon-earlier-builds/intel-killed-3) | `eeb23a73` | separate | vmm killed | 732 | 104,603,504 | 0 | 1,000 | 0 | 60 | yes |
| [L1](marathon-ended-early/L1) | `eeb23a73` | halves in one server | vmm killed | 4,584 | 225,245,292 | 0 | 1,000 | 0 | 77 | no |
| [N1](marathon-ended-early/N1) | `2f1e8cc2` | halves in one server | vmm killed | 4,617 | 229,099,408 | 0 | 1,000 | 0 | 77 | no |
| [N2](marathon-ended-early/N2) | `2f1e8cc2` | halves in one server | vmm killed | 57 | 1,843,204 | 0 | 1,000 | 0 | 1 | no |
| [N4](marathon-ended-early/N4) | `2f1e8cc2` | halves in one server | vmm killed | 57 | 1,688,792 | 0 | 1,000 | 0 | 2 | no |
| [intel-full-disk](marathon-ended-early/intel-full-disk) | `bc53f8e6` | separate | vmm killed | 525 | 72,504,744 | 0 | 1,000 | 0 | 42 | no |
| [intel-killed](marathon/intel-killed) | `900ae61c` | separate | vmm killed | 752 | 108,652,260 | 0 | 1,000 | 0 | 60 | yes |
| [intel-reset-1](marathon/intel-reset-1) | `900ae61c` | separate | reset | 203 | 305,542,808 | 0 | 1,000 | 0 | 120 | yes |
| [metal-rehearsal](marathon-ended-early/metal-rehearsal) | `986c9cd7` | separate | reset | 3 | 87,833,792 | 0 | 1,000 | 0 | 19 | no |
| [store-killed](marathon-ended-early/store-killed) | `e631a80a` | separate | reset | 225 | 120,837,512 | 0 | 1,000 | 0 | 42 | no |

Between separate servers, all builds: 3,284 losses (551 of them resets of a whole server), 917,790,904 orders confirmed, 0 wrong, 0 connections broken, in 9 runs of which 3 ended before their time.

Halves in one server, all builds: 14,633 losses (0 of them resets of a whole server), 697,211,336 orders confirmed, 0 wrong, 0 connections broken, in 8 runs of which 7 ended before their time.

Why those ended is in [marathon-ended-early](marathon-ended-early/README.md): one was a fault of this fork, one hid another, the machine of one hung on physical servers, and the rest were the tools' or the disk's.

## Losses one at a time, each held against a run without

| Build | Losses | Cost nothing | Cost a connection | Cost a program | Cost the machine |
|---|---|---|---|---|---|
| `2a406a74` | 52 | 52 | 0 | 0 | 0 |
| `900ae61c` | 52 | 52 | 0 | 0 | 0 |
| `429626d3` | 76 | 76 | 0 | 0 | 0 |
| `9dbd8a9c` | 30 | 30 | 0 | 0 | 0 |
| `bf902120` | 76 | 76 | 0 | 0 | 0 |
| `e631a80a` | 30 | 30 | 0 | 0 | 0 |
| `6cb3244d` | 60 | 60 | 0 | 0 | 0 |

## The model of all orders

| Build | States gone through | Tests |
|---|---|---|
| `2a406a74` | 2,787,310 | [47](earlier-builds/2a406a74/rules.txt) |
| `429626d3` | 4,299,445,175 | [65](earlier-builds/429626d3/rules.txt) |
| `a58e5280` | 3,929,785,796 | [the model alone](earlier-builds/a58e5280/states.txt) |
| `ccf7f95a` | 2,787,310 | [46](earlier-builds/ccf7f95a/rules.txt) |
