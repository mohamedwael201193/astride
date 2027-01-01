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
