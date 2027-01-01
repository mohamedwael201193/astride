# The jail of a vmm

A vmm is the program between a machine and its server. Whoever breaks out of a machine is in its vmm first. A vmm that runs as root may then do anything to the server, and to the machines beside it. And one that lends holds the memory of a machine whose home is elsewhere.

Here each vmm gives all of that up before it has a second thread, at home and where it lends.

## What it has left

- **A user of its own.** Nothing else on the server is that user, and it can gain no right. It keeps one of root's: to read what it is shown.
- **A file system of its own.** Seven devices, the storage server's socket, and what machines start from. The server's disks, its secrets and the sockets of other vmms are not refused to it. They are not there.
- **The ports of the lines between halves**, and no others. It cannot call a control node, or a cloud's metadata.
- **No program, no process, no file**, but for the assets that its own machine gained.
- **Its own disks.** The storage server knows it by its user, and serves it what its worker gave it.
- **Its own memory.** The host module binds it to the first memory that it takes, before anything of the machine runs, for as long as it lives.
- **A bound on what it uses up:** memory of its own, threads, and how long a file may be.

## Tried

{{jail}}.

An attack that fails outside the jail too proves nothing. So each is tried as root as well, where it has to work, or the test itself fails. The attacks are in [`worker/vmm/tests/jail.rs`](code:worker/vmm/tests/jail.rs), the jail in [`worker/vmm/src/jail.rs`](code:worker/vmm/src/jail.rs).

## What it does not do

Somebody in a vmm still has that vmm's own machine, its disks and its network. The kernel, KVM and the host module are open to it as far as it calls them. The other servers of a machine hold its memory: trust each as you trust the home.

If a server cannot have the jail, its vmms do not run, and say why. `VIRTAX_JAIL=off` in the worker's environment has them run as root.
