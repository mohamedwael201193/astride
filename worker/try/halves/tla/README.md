# The halves protocol in TLA+

Written from `HALVES.md` alone, without the code, and so with its mistakes: that page said home waits until
whoever could read a page has let go of it, before another may write it. The code tells them and does not wait
(`star.rs`), and this had that down as a planted mistake. Since 1 January 2027 both say what the code does, and the second property below
asks for what makes that right: whoever reads an old page knows of nothing that came after it. Checked by TLC 2.19.
`TLA_JAR=tla2tools.jar ./check` runs all; `./check quick` a small part and every mistake.

**Specified:** home, lenders, pages, lots, asks on their own connection, a device, interrupts, moving processors, false
alarms, a second loss before the first is dealt with.

**Not specified:** page tables, stand-ins, zero or partial pages, store buffers, time, lenders that return, loss of home,
memory larger than home.

|Configuration|Processors, pages, writes|Generated|Distinct|Depth|
|---|---|---|---|---|
|`small`|2,1,1|9,013,153|1,500,019|48|
|`two`|2,1,2|45,932,785|7,769,628|49|
|`cutoff` (given-up half runs on)|2,1,1|674,360,185|122,474,560|73|
|`device`|2,1,1|145,988,877|24,341,005|52|
|`interrupt`|2,1,1|93,467,830|16,964,458|52|
|`three`|3,1,1|187,056,721|30,109,800|54|
|`pages` (one lender)|2,2,3|53,075,143|13,203,788|41|
|`live`|2,1,1|6,234,063|1,155,201|44|

All passed. **Two pages with two lenders (`memory`) were not exhausted**: a search stopped at 18,691,599 distinct states
and random runs at 38,641,001 states, without error. `interrupt`, `pages`, `memory`, `live` omit what lenders do
unasked. `live` checks only the last property.

|Property|Mistakes it caught|
|---|---|
|One writer or many readers, but for those on their way to hear that they are none|ReadersNotTold|
|Reads return the last write, in one order for all pages, or the one before it to whoever can know of nothing later|InterruptOvertakes, MarkIgnored, AskNotHeld, OldAskKept|
|Nothing seen is undone|LotInPart, GiveBeforeLot, NoProcessors, OnlyThePage, LateWords, GrantOverRecall, AnyAnswerServes, ReturnNotNoted|
|Device access happens once|DeviceWithoutLot, DeviceAgain|
|No processor lost or doubled|NotKept|
|No interrupt lost|InterruptForgotten, CrossedInterrupt|
|Who waits for a page gets it, or its half is lost|NotAskedAgain|

All 19 were found. `On("...")` in `Halves.tla` shows what each switches off.

**Questions the prose left open, and the reading taken.** The text answers them now.

- May a cut-off half write its own copy? Yes, unseen.
- Words arriving after home gave a lender up? Dropped.
- Who is served first? Who asked first.
- The asker is lost during a recall: who is next? Not a half that has yet to answer.
- Does a half whose ask became void ask again? Yes.
- Lost before its first lot? Its processors go on from what home sent.
- An interrupt crosses its processor going home? Home gives it again.
- May a processor move during a device access? No.

## The home dies: `Kept.tla`

`Halves.tla` never loses its home. `Kept.tla` does, and it is about what the world outside has heard by then: a machine that is kept with `--hold`, the
server that follows it, the points in the pool, and whoever has it go on. The home may be dead, or alive and only silent, as nobody can tell. Every server may
lose its memory at the same moment. The line to the server that follows may break at any time.

|Computes to, saves, points, breaks|Generated|Distinct|Depth|
|---|---|---|---|
|4,5,3,1 (`kept`)|16,446,405|5,621,678|39|
|3,5,4,1|27,223,924|8,826,994|38|
|3,5,3,2|6,811,374|2,255,346|37|

All of it was gone through, and passed.

**Two things have to hold.** Nobody has heard anything that the machine which goes on does not know, then and at any time after. And none of these
losses leaves it unable to go on.

|Mistake|What it is|Found as|
|---|---|---|
|ThePointFoundFirst|**Ours.** It goes on from the newest point that was found at first. A home that is only silent may have another one ready a moment later, and let answers out by it|NothingHeardIsUndone|
|PointWithoutANumberRefused|**Ours.** The line had broken, and the home was lost just after that. The next point has no number in any row, and was refused|ItGoesOn|
|SavesPassedOver|**Ours**, and a power cut had found it before: it goes on from the point, and says nothing of the saves since|NothingHeardIsUndone|
|ByItsOwnWord|**Ours**, and a reset had found it before: the home takes its own word for a point being ready, which the cluster has not agreed on|NothingHeardIsUndone|
|AnswersBeforeTheDisk|The server that follows says that it has a save before its disk has it|NothingHeardIsUndone|
|NeverClosed|It takes saves of the home still, after the machine went on there|NothingHeardIsUndone|
|MarkAfterTheState|What is let out is counted after the machine's state was taken|NothingHeardIsUndone|
|ReadyThoughRemoved|A point gets ready, and lets answers out, after the machine was removed|NothingHeardIsUndone|

The first two were in the code on 1 January 2027, until this was written. No run had met them: each needs a second thing to go wrong within a few milliseconds
or seconds of the first.

**The code is asked the same.** What is decided in all this is a handful of plain functions, in [`rules.rs`](../../../bin/src/followed/rules.rs): whether a save is taken,
which saves go over a point, whether an answer may go. The worker calls them, and [`model.rs`](../../../bin/src/followed/model.rs) goes through every order of losses,
breaks and failed points with those very functions: 793,891 states in `cargo test`, and 5,239,661 with `-- --ignored`. Four planted mistakes are found. Writing it found one more of **ours**: `Kept.tla` lets a row of saves lie beside the one before it, and the journal writes over
that. If the first point of a new row failed, the next one went there as a save, over saves that were still needed, and a home lost just then left a machine that
did not go on. Nothing was undone by it, and no run had met it.

**Not specified:** time, what a save has of memory and disks (a state is one number here), two keepers of one machine, and the queue that opens when nobody has
kept the machine for a minute.
