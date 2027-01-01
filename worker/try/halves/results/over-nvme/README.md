# With the pool on a raw NVMe namespace over TCP

Everything else here was measured with the pool in a bucket. virtax's other kind of pool is a raw namespace that every worker reaches over NVMe/TCP, and a machine on several servers
was asked the same questions on one: [`held`](held.txt), its home is lost with connections open; [`lost`](lost.txt), a server that lends is lost; [`known`](known.txt), a number that is known is counted
and one of its servers is lost on the way.

The namespace is served by the Linux kernel's own target (`nvmet`, `nvmet-tcp`) on a fifth server of the same network, from a file on its disk of 200 GiB that takes only what is written. `virtax-install` put the
cluster up on it with `[worker.storage.target]` and `nguid`, as [virtax's page says](https://docs.virtax.dev/setup/install/servers.md). That disk is a cloud disk and no fast one: the times say that this works, and not how
fast NVMe can be.

In three of the ten runs of `held` a client waited between 3.4 and 4.3 seconds once, while the home still lived: home had taken the server that lends for lost, or had more changed memory at once than a save
carries. A script of ours logged in to that server every twenty seconds all the while, which has two processors. That it was the reason is likely and was not shown.

**Before these, on the same day:** two tries measured nothing, as the machine's disk waited for room: each worker takes a share of the pool ahead, and namespaces of 18 and of 36 GiB were soon shared out among four.
On 200 GiB the fifth home that was lost [was the end of its machine](../not-passed/held-over-nvme.txt), and that was a fault of this fork, repaired since. So was a standstill of twenty seconds that was found here:
both are in [FAULTS.md](../../FAULTS.md).
