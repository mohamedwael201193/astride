# Measures

Every number on this site is from a file that a tool wrote on the servers. This is how to make those files again.

## The tool

```sh
worker/try/halves/measure WHAT
```

It runs on the server that is to be the machine's home, and finds the others in the cluster. Each result begins with the servers it ran on and the build, and ends with one line of numbers. Each has a **control** beside what it checks: something wrong on purpose, which the measure has to find. A result whose control was not found is worth nothing, and this site leaves it out.

| What | It asks |
|---|---|
| `refused` | Machines that no server has room for |
| `speed` | Programs that compute, on each server alone and on one machine over 2, 3 and more |
| `programs` | Real programs, on each server alone and on all of them |
| `lost`, `reset` | The vmm on one server is killed, or the whole server reset, again and again while programs run |
| `known` | A number that everybody can look up, counted while a server is lost |
| `postgres` | A database that is not ours: what its clients saw confirmed is there after a server under it is lost |
| `home`, `goes-back` | The home is lost, without `vx machine keep` and with it |
| `held` | The same with connections open to the machine: its home reset, cut off for a while, with the control node that leads on it, or only taken for dead |
| `world` | The same with connections open that the machine itself made to a computer outside |
| `together` | Every server loses its memory at the same moment |
| `postgres-home` | The database again, and its home is lost |
| `answers` | What one small answer takes while the machine is kept |
| `jail` | What somebody in a vmm could do to its server and its neighbours |
| `replaced` | Every server under a running machine is replaced by another |
| `beside` | Two machines on the same servers |
| `order` | The order of memory between processors of all servers |
| `secret` | A word of the machine's memory is looked for in every packet |
| `rules`, `mistakes` | The tests that go through every order, and mistakes planted in the code |

## The servers

Most of it was measured on small virtual servers of Google Cloud, so that KVM is nested there. A word went between two of them and back in {{ping}}. What was set on them is in the repository too: [`as-measured`](code:worker/try/halves/as-measured).

Some of it was measured again on {{iron}}. Those results have files of their own and stand beside the others, never in one sum with them. [What these servers are](code:worker/try/halves/results/metal/hardware.md) is written down by the provider's word and by their own.

*Reset* means `echo b > /proc/sysrq-trigger`: the server's kernel stops at once, and nothing is written out or said first. *Killed* means `kill -9` of a lender's vmm. *Without power* is said only of physical servers whose power was taken from outside, by the provider's own order: nobody on the server was asked, and it had to be given its power back before it began again.

## Hours of orders

`worker/try/halves/marathon` runs a shop in the machine for hours. Customers outside place orders over many open connections. The shop writes each to its disk and answers with a sum of all the orders before it, so one that was lost, doubled or out of its place would be seen in every answer after it. Meanwhile the servers under the machine are lost, one after another.

You can touch and print [every loss of one such run](/play#losses).

## Games

`worker/try/plug/record` plays [the games of the first page](/docs/game), and resets a server in each but one. It writes down what the engines and the servers say ten times a second, and how long each server had been up by its own word, before and after.

## Count them again

```sh
./verify
```

It measures nothing again. It shows that the README, this site and the sums at the end of each result say what the lines above them say, and with which build each was made.

## Mistakes, planted

A test that never fails proves little. So mistakes were planted in this code one at a time, and a test has to find each: {{mistakes}}.
