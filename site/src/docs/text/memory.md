# Memory

The machine has one memory. One server may write a page, or any number may read it, and home keeps the order.

## Who has a page

Home alone puts all asks in a line, one page at a time. Before it lets one half write, it tells each other half that could read the page to let go of it. It does not wait for their answers. Whatever else a half hears comes from home too, on the same line and behind that word. So a processor there may read the old page for a moment still, but nothing that it has heard by then is younger than that page, and no program can tell.

Only a half that may write has bytes that nobody else has. From that one home gets them back first.

::figure page

The rules for two halves are in [`pages.rs`](code:worker/vmm/src/vm/halves/pages.rs), and what binds several together is in [`star.rs`](code:worker/vmm/src/vm/halves/star.rs). There is no socket, no clock and no memory in either file, and the vmm runs those same functions. You can [try to break them](/play#rules): the same code, compiled for your browser.

## How it is checked

The tests go through every order in which things can happen to a page. In each state they check that no half reads a copy that is old by anything it has heard, that nobody writes what another was not told to let go of, and that whoever waits can still be served. A second test runs every short program against the rules and against one plain memory, and wants the same outcomes. That is what makes it x86's memory and not something weaker.

Together the tests go through {{states}}.

Real processors were asked the same. In {{order}}.

## Page tables

A processor may write to the machine's page tables even as it only reads through them. So a table could never be shared to read, and the top ones would cross all the time.

Each half therefore keeps a copy of its own of every table, a **twin**. Before a half says anything by which another could learn what was done here, it sends what changed in its twins. A stale entry in a processor's TLB is what x86 allows until an interrupt says otherwise, and that interrupt comes behind the change.

## Memory goes ahead

A thread that is sent to another server would find nothing of its program there, and ask for page after page. So its memory goes ahead of it. The guest module says which thread goes where before it runs there, and home sends the tables of its memory, its stack and what it used last, for as long as nobody waits for anything else. What a processor waits for always goes first.

When the program ends or comes home, its memory goes with it in the same way.

## The line

What goes between two servers is the machine's memory, so the line is sealed: X25519 for the connection and AES-256-GCM for each record, with a key made for this machine and this once. Who listens learns how much is said, and when.

The key travels over the channel by which virtax's workers speak to each other. That channel is not sealed itself, so against somebody who sits between the servers and changes what they say, this line is as safe as that one.

A word that was written all over a machine's memory was looked for on the wire: {{secret}}.
