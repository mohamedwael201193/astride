A fork of [virtax](https://github.com/boxd-sh/virtax) 0.1.29 in which one running machine is on several servers at once, and goes on without any that it borrowed. With `vx machine keep --hold` it goes on without its home as well, with its connections open.

It is a hackathon's work and not a release of virtax. x86-64 only. `virtax-install up` installs it. It upgrades a cluster of virtax 0.1.29 in place once the two lines under `[release]` in its `cluster.toml` are those that `virtax-install init` of this release writes: see [Run it](https://github.com/mohamedwael201193/astride#run-it).

There is no way back to a release of virtax for a cluster that has raised its rules to the seventeenth or the eighteenth. Try it on servers that hold nothing you need.

The host module passed virtax's own gate (`release/module-passed`). The source of the guest's kernel and libraries is beside the programs.

Two repairs of virtax 0.1.30 for a disk whose machine moves are in it (#3234, #3239). The rest of 0.1.30 is not.
