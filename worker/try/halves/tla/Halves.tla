------------------------------- MODULE Halves -------------------------------
(* One virtual machine on a home and some lenders, over one coherent memory. *)
(* Written from the prose of HALVES.md alone, and brought in step with the   *)
(* code where that prose was wrong: README.md says where, and what is left   *)
(* out. Any lender may be lost at any step; home is never lost.              *)
EXTENDS Naturals, Sequences, FiniteSets, TLC

CONSTANTS
  Lenders, Procs, Pages,
  None,            \* a model value: "nothing here"
  MaxWrites,       \* writes to memory in one run, all processors together
  MaxIO,           \* accesses to the device by each processor
  MaxIPI,          \* interrupts sent by each processor
  CutOffRuns,      \* TRUE: a lender that home took for gone may run on
  Silence,         \* TRUE: a step in which the power goes, before the one in
                   \* which home learns it. FALSE is as safe a check: a lender
                   \* without power does no more than one that takes no step
  Unasked,         \* TRUE: a lender may give back a page, or send a lot, unasked
  Mistakes         \* the set of planted mistakes; {} is the protocol

Home   == "home"
Halves == {Home} \cup Lenders
On(m)  == m \in Mistakes

VARIABLES
  \* ---- in each half
  acc,      \* acc[h][p]  "N", "R" or "W": what half h may do with page p
  mem,      \* mem[h][p]  what its memory holds (at home also while the page is
            \*            elsewhere: the bytes kept "under the mark")
  ps,       \* ps[h][c]   the state of processor c, or None if it is not there
  dirty,    \* dirty[l]   pages that lender l wrote since its last lot
  want,     \* want[l][p] what l has asked for and not got; "N": nothing
  up,       \* up[l]      FALSE: no power
  \* ---- known to home
  tab,      \* tab[p][l]  what home believes that l has
  rec,      \* rec[p][l]  what home told l to go down to, unanswered; "-": none
  queue,    \* queue[p]   who waits for p, in order: <<half, mode>>
  where,    \* where[c]   the half that has processor c
  kept,     \* kept[c]    what home would go on from, for a processor away
  gone,     \* gone[l]    home takes l for lost
  devlog,   \* devlog[c]  what the device answered c, in order. Home needs only
            \*            the last one; the others are there to check
  reg,      \* the device: each access adds one to it and is told the result
  issued,   \* issued[c]  interrupts that home has had for c, from the start
  \* ---- the line
  toHome,   \* toHome[l]  first in, first out
  toL,      \* toL[l]     first in, first out
  asks,     \* asks[l]    the other connection: asks on their way
  \* ---- only to check
  clock,    \* writes have names 1, 2, ..; no name is used twice
  author,   \* author[i]  the processor that made write i
  knew,     \* knew[i]    the newest write to each page that write i comes after:
            \*            all that its author knew, and what was known to those
  hist,     \* hist[p]    the writes to p that stand (0: the page at the start)
  out       \* out[p]     the newest write to p that the outside knows of

halfv  == <<acc, mem, ps, dirty, want, up>>
homev  == <<tab, rec, queue, where, kept, gone, devlog, reg, issued>>
linev  == <<toHome, toL, asks>>
ghostv == <<clock, author, knew, hist, out>>
vars   == <<halfv, homev, linev, ghostv>>

------------------------------------------------------------------------------
Max(S)     == CHOOSE x \in S : \A y \in S : y <= x
Join(v, w) == [p \in Pages |-> IF v[p] > w[p] THEN v[p] ELSE w[p]]
Cur(p)     == Max(hist[p])
Rank(m)    == CASE m = "N" -> 0 [] m = "R" -> 1 [] m = "W" -> 2
\* Every write that one who knows v can tell was made: those it knows, and
\* those that the authors of these knew.
Past(v)    == [p \in Pages |-> Max({v[p]} \cup {knew[v[q]][p] : q \in {x \in Pages : v[x] > 0}})]
RECURSIVE Sum(_, _)
Sum(f, D)  == IF D = {} THEN 0
              ELSE LET d == CHOOSE x \in D : TRUE IN f[d] + Sum(f, D \ {d})

\* What a processor is at.
\*   view[p]  the newest write to p that it knows of, its own or another's
\*   ios, got accesses to the device that are done, and the last answer
\*   wait     it is in the middle of an access
\*   arr,took interrupts that reached it, and those that it took
\*   ipis     interrupts that it sent
Fresh == [view |-> [p \in Pages |-> 0], ios |-> 0, got |-> 0, wait |-> FALSE,
          arr |-> 0, took |-> 0, ipis |-> 0]

NoPages == [p \in {} |-> 0]
NoProcs == [c \in {} |-> 0]
NoLot   == [pages |-> NoPages, procs |-> NoProcs]

\* What goes with all that shows something: what each processor there is at (q
\* is ps[l], or what it is becoming), and what was written since the last lot.
Lot(l, q) == [pages |-> [p \in dirty[l] |-> mem[l][p]],
              procs |-> [c \in {d \in Procs : q[d] # None} |-> q[c]]]

Msg(k, p, to, c, s, lot) ==
  [kind |-> k, p |-> p, to |-> to, c |-> c, s |-> s, v |-> 0, lot |-> lot]
Val(k, p, to, c, v) == [Msg(k, p, to, c, None, NoLot) EXCEPT !.v = v]

IsAbout(m, p) == m.kind \in {"give", "drop"} /\ m.p = p
CountAbout(ms, p) == Cardinality({i \in 1..Len(ms) : IsAbout(ms[i], p)})

Runs(l) == up[l] /\ (gone[l] => CutOffRuns)

\* Home closes the connection of a lender that it takes for gone.
Heard(l)    == ~gone[l] \/ On("LateWords")
SaidBy(l, ms) == IF Heard(l) THEN [toHome EXCEPT ![l] = @ \o ms] ELSE toHome
Told(l, m)    == IF gone[l] THEN toL ELSE [toL EXCEPT ![l] = Append(@, m)]

Init ==
  /\ acc = [h \in Halves |-> [p \in Pages |-> IF h = Home THEN "W" ELSE "N"]]
  /\ mem = [h \in Halves |-> [p \in Pages |-> 0]]
  /\ ps  = [h \in Halves |-> [c \in Procs |-> IF h = Home THEN Fresh ELSE None]]
  /\ dirty  = [l \in Lenders |-> {}]
  /\ want   = [l \in Lenders |-> [p \in Pages |-> "N"]]
  /\ up     = [l \in Lenders |-> TRUE]
  /\ tab    = [p \in Pages |-> [l \in Lenders |-> "N"]]
  /\ rec    = [p \in Pages |-> [l \in Lenders |-> "-"]]
  /\ queue  = [p \in Pages |-> <<>>]
  /\ where  = [c \in Procs |-> Home]
  /\ kept   = [c \in Procs |-> None]
  /\ gone   = [l \in Lenders |-> FALSE]
  /\ devlog = [c \in Procs |-> <<>>]
  /\ reg    = 0
  /\ issued = [c \in Procs |-> 0]
  /\ toHome = [l \in Lenders |-> <<>>]
  /\ toL    = [l \in Lenders |-> <<>>]
  /\ asks   = [l \in Lenders |-> {}]
  /\ clock  = 0
  /\ author = [i \in 1..MaxWrites |-> None]
  /\ knew   = [i \in 1..MaxWrites |-> [p \in Pages |-> 0]]
  /\ hist   = [p \in Pages |-> {0}]
  /\ out    = [p \in Pages |-> 0]

------------------------------------------------------------------------------
(* What a processor does, in any half.                                       *)

CanRun(h, c) == ps[h][c] # None /\ ~ps[h][c].wait /\ (h # Home => Runs(h))

\* Home may use its memory where its own mark allows it.
Readable(h, p) == acc[h][p] # "N" \/ (h = Home /\ On("MarkIgnored"))

Read(h, c, p) ==
  /\ CanRun(h, c) /\ Readable(h, p)
  /\ ps[h][c].view[p] # mem[h][p]
  /\ ps' = [ps EXCEPT ![h][c].view[p] = mem[h][p]]
  /\ UNCHANGED <<acc, mem, dirty, want, up, homev, linev, ghostv>>

Write(h, c, p) ==
  /\ CanRun(h, c) /\ acc[h][p] = "W" /\ clock < MaxWrites
  /\ LET i == clock + 1 IN
     /\ clock'  = i
     /\ author' = [author EXCEPT ![i] = c]
     /\ knew'   = [knew EXCEPT ![i] = [Past(ps[h][c].view) EXCEPT ![p] = i]]
     /\ mem'    = [mem EXCEPT ![h][p] = i]
     /\ ps'     = [ps EXCEPT ![h][c].view[p] = i]
     /\ hist'   = IF h # Home /\ gone[h] THEN hist
                  ELSE [hist EXCEPT ![p] = @ \cup {i}]
     /\ dirty'  = IF h = Home THEN dirty ELSE [dirty EXCEPT ![h] = @ \cup {p}]
  /\ UNCHANGED <<acc, want, up, homev, linev, out>>

Take(h, c) ==
  /\ CanRun(h, c) /\ ps[h][c].took < ps[h][c].arr
  /\ ps' = [ps EXCEPT ![h][c].took = @ + 1]
  /\ UNCHANGED <<acc, mem, dirty, want, up, homev, linev, ghostv>>

------------------------------------------------------------------------------
(* What only processors at home do.                                          *)

InQueue(h, p) == \E i \in 1..Len(queue[p]) : queue[p][i][1] = h

\* A processor asks to write because it is about to.
Wants(m) == m = "W" => clock < MaxWrites

HomeWants(p, m) ==
  /\ Wants(m)
  /\ \E c \in Procs : CanRun(Home, c)
  /\ Rank(m) > Rank(acc[Home][p]) /\ ~InQueue(Home, p)
  /\ queue' = [queue EXCEPT ![p] = Append(@, <<Home, m>>)]
  /\ UNCHANGED <<halfv, tab, rec, where, kept, gone, devlog, reg, issued,
                 linev, ghostv>>

HomeDevice(c) ==
  /\ CanRun(Home, c) /\ ps[Home][c].ios < MaxIO
  /\ reg'    = reg + 1
  /\ devlog' = [devlog EXCEPT ![c] = Append(@, reg + 1)]
  /\ ps'     = [ps EXCEPT ![Home][c].ios = @ + 1, ![Home][c].got = reg + 1]
  /\ out'    = Join(out, ps[Home][c].view)
  /\ UNCHANGED <<acc, mem, dirty, want, up, tab, rec, queue, where, kept, gone,
                 issued, linev, clock, author, knew, hist>>

\* Home passes an interrupt on to where it believes that d is. Q is ps then, and
\* s the processor that sent it: whoever has the interrupt knows what s knew.
Deliver(d, Q, s) ==
  LET m == Msg("irq", None, "-", d, s, NoLot) IN
  /\ issued' = [issued EXCEPT ![d] = @ + 1]
  /\ IF where[d] = Home
       THEN /\ ps'  = [Q EXCEPT ![Home][d].arr = @ + 1, ![Home][d].view = Join(@, s.view)]
            /\ toL' = toL
       ELSE /\ ps'  = Q
            /\ toL' = IF On("InterruptOvertakes") /\ ~gone[where[d]]
                        THEN [toL EXCEPT ![where[d]] = <<m>> \o @] ELSE Told(where[d], m)

HomeInterrupts(c, d) ==
  /\ c # d /\ CanRun(Home, c) /\ ps[Home][c].ipis < MaxIPI
  /\ Deliver(d, [ps EXCEPT ![Home][c].ipis = @ + 1], ps[Home][c])
  /\ out' = Join(out, ps[Home][c].view)
  /\ UNCHANGED <<acc, mem, dirty, want, up, tab, rec, queue, where, kept, gone,
                 devlog, reg, toHome, asks, clock, author, knew, hist>>

\* Home lends processor c to l, and keeps what it was at.
SendProc(c, l) ==
  /\ CanRun(Home, c) /\ ~gone[l]
  /\ ps'    = [ps EXCEPT ![Home][c] = None]
  /\ kept'  = [kept EXCEPT ![c] = IF On("NotKept") THEN None ELSE ps[Home][c]]
  /\ where' = [where EXCEPT ![c] = l]
  /\ toL'   = Told(l, Msg("proc", None, "-", c, ps[Home][c], NoLot))
  /\ UNCHANGED <<acc, mem, dirty, want, up, tab, rec, queue, gone, devlog, reg,
                 issued, toHome, asks, ghostv>>

------------------------------------------------------------------------------
(* What a lender says.                                                       *)

AskFor(l, p, m) ==
  /\ Wants(m)
  /\ \E c \in Procs : CanRun(l, c)
  /\ Rank(m) > Rank(acc[l][p]) /\ want[l][p] = "N"
  /\ want' = [want EXCEPT ![l][p] = m]
  /\ asks' = IF ~Heard(l) THEN asks
             ELSE [asks EXCEPT ![l] = @ \cup
                    {[p |-> p, m |-> m, n |-> CountAbout(toHome[l], p)]}]
  /\ UNCHANGED <<acc, mem, ps, dirty, up, homev, toHome, toL, ghostv>>

\* The give of a page, with the lot that shows what was done to it.
GiveMsgs(l, p, to) ==
  LET full == Lot(l, ps[l])
      one  == [q \in {p} \cap dirty[l] |-> mem[l][q]]
  IN  CASE On("GiveBeforeLot") ->
             <<Msg("give", p, to, None, None, [pages |-> one, procs |-> NoProcs]),
               Msg("lot", None, "-", None, None, full)>>
        [] On("OnlyThePage") ->
             <<Msg("give", p, to, None, None, [full EXCEPT !.pages = one])>>
        [] On("NoProcessors") ->
             <<Msg("give", p, to, None, None, [full EXCEPT !.procs = NoProcs])>>
        [] OTHER -> <<Msg("give", p, to, None, None, full)>>

\* Lender l goes down to `to` with page p and says so. A copy that was only read
\* shows nothing, so no lot goes with it. pre: toL after what caused this.
GoDown(l, p, to, pre) ==
  LET ms  == IF acc[l][p] = "W" THEN GiveMsgs(l, p, to)
             ELSE <<Msg("drop", p, to, None, None, NoLot)>>
      th  == SaidBy(l, ms)
  IN
  /\ toHome' = th
  /\ toL'    = pre
  /\ acc'    = [acc EXCEPT ![l][p] = to]
  /\ mem'    = IF to = "N" THEN [mem EXCEPT ![l][p] = 0] ELSE mem
  /\ dirty'  = CASE acc[l][p] # "W" -> dirty
                 [] On("OnlyThePage") -> [dirty EXCEPT ![l] = @ \ {p}]
                 [] OTHER -> [dirty EXCEPT ![l] = {}]
  \* What it had asked for before is nobody's any more: it asks again.
  /\ asks'   = IF want[l][p] = "N" \/ ~Heard(l) \/ On("NotAskedAgain") THEN asks
               ELSE [asks EXCEPT ![l] = @ \cup
                      {[p |-> p, m |-> want[l][p], n |-> CountAbout(th[l], p)]}]

\* Unasked, a lender gives back a page, or the right to write it.
GiveBack(l, p, to) ==
  /\ Unasked /\ Runs(l) /\ want[l][p] = "N" /\ Rank(to) < Rank(acc[l][p])
  /\ GoDown(l, p, to, toL)
  /\ UNCHANGED <<ps, want, up, homev, ghostv>>

\* Unasked, a lot by itself.
PlainLot(l) ==
  /\ Unasked /\ Runs(l) /\ dirty[l] # {}
  /\ toHome' = SaidBy(l, <<Msg("lot", None, "-", None, None, Lot(l, ps[l]))>>)
  /\ dirty'  = [dirty EXCEPT ![l] = {}]
  /\ UNCHANGED <<acc, mem, ps, want, up, homev, toL, asks, ghostv>>

\* A lender says what processor c did (kind k), and c is at s from then on.
ShowProc(l, c, k, d, s) ==
  LET q   == [ps[l] EXCEPT ![c] = s]
      lot == IF k = "dev" /\ On("DeviceWithoutLot") THEN NoLot ELSE Lot(l, q)
  IN
  /\ toHome' = SaidBy(l, <<Msg(k, None, "-", IF k = "irq" THEN d ELSE c, s, lot)>>)
  /\ dirty'  = IF lot = NoLot THEN dirty ELSE [dirty EXCEPT ![l] = {}]
  /\ ps'     = [ps EXCEPT ![l] = IF k = "ret" THEN [q EXCEPT ![c] = None] ELSE q]
  /\ UNCHANGED <<acc, mem, want, up, homev, toL, asks, ghostv>>

LenderDevice(l, c) ==
  /\ CanRun(l, c) /\ ps[l][c].ios < MaxIO
  /\ ShowProc(l, c, "dev", None, [ps[l][c] EXCEPT !.wait = TRUE])

LenderInterrupts(l, c, d) ==
  /\ c # d /\ CanRun(l, c) /\ ps[l][c].ipis < MaxIPI
  /\ ShowProc(l, c, "irq", d, [ps[l][c] EXCEPT !.ipis = @ + 1])

ReturnProc(l, c) == CanRun(l, c) /\ ShowProc(l, c, "ret", None, ps[l][c])

------------------------------------------------------------------------------
(* What a lender hears.                                                      *)

LenderHears(l) ==
  /\ Runs(l) /\ toL[l] # <<>>
  /\ LET m    == Head(toL[l])
         rest == [toL EXCEPT ![l] = Tail(@)]
     IN
     CASE m.kind = "recall" ->
            IF Rank(acc[l][m.p]) > Rank(m.to)
              THEN GoDown(l, m.p, m.to, rest) /\ UNCHANGED <<ps, want, up>>
              ELSE /\ toL' = rest      \* it had gone down by itself before
                   /\ UNCHANGED <<halfv, toHome, asks>>
       [] m.kind = "grant" ->
            /\ acc'  = [acc EXCEPT ![l][m.p] = m.to]
            /\ mem'  = [mem EXCEPT ![l][m.p] = m.v]
            /\ want' = [want EXCEPT ![l][m.p] = "N"]
            /\ toL'  = rest
            /\ UNCHANGED <<ps, dirty, up, toHome, asks>>
       [] m.kind = "proc" ->
            /\ ps'  = [ps EXCEPT ![l][m.c] = m.s]
            /\ toL' = rest
            /\ UNCHANGED <<acc, mem, dirty, want, up, toHome, asks>>
       [] m.kind = "answer" ->
            /\ ps'  = IF ps[l][m.c] = None THEN ps ELSE
                      [ps EXCEPT ![l][m.c].wait = FALSE, ![l][m.c].got = m.v,
                                 ![l][m.c].ios = @ + 1]
            /\ toL' = rest
            /\ UNCHANGED <<acc, mem, dirty, want, up, toHome, asks>>
       [] m.kind = "irq" ->             \* c may be on its way home: then
            /\ ps'  = IF ps[l][m.c] = None THEN ps    \* home has it for c
                      ELSE [ps EXCEPT ![l][m.c].arr = @ + 1,
                                      ![l][m.c].view = Join(@, m.s.view)]
            /\ toL' = rest
            /\ UNCHANGED <<acc, mem, dirty, want, up, toHome, asks>>
  /\ UNCHANGED <<homev, ghostv>>

------------------------------------------------------------------------------
(* What home hears.                                                          *)

Laid(memory, lot) == [memory EXCEPT ![Home] =
  [p \in Pages |-> IF p \in DOMAIN lot.pages THEN lot.pages[p] ELSE @[p]]]
KeptFrom(lot) == [c \in Procs |->
  IF c \in DOMAIN lot.procs THEN lot.procs[c] ELSE kept[c]]
NotOf(l, q) == LET other(e) == e[1] # l IN SelectSeq(q, other)

HomeHears(l) ==
  /\ Heard(l) /\ toHome[l] # <<>>
  /\ LET m    == Head(toHome[l])
         rest == [toHome EXCEPT ![l] = Tail(@)]
     IN
     /\ toHome' = rest
     /\ mem'    = Laid(mem, m.lot)
     /\ CASE m.kind \in {"give", "drop"} ->
               /\ kept'  = KeptFrom(m.lot)
               /\ tab'   = [tab EXCEPT ![m.p][l] = m.to]
               /\ rec'   = IF rec[m.p][l] # "-" /\ (On("AnyAnswerServes")
                                  \/ Rank(m.to) <= Rank(rec[m.p][l]))
                             THEN [rec EXCEPT ![m.p][l] = "-"] ELSE rec
               \* An ask that was made before this was said is void.
               /\ queue' = IF On("OldAskKept") THEN queue ELSE
                           [queue EXCEPT ![m.p] = NotOf(l, @)]
               /\ asks'  = [asks EXCEPT ![l] =
                    {a \in @ : a.p # m.p} \cup
                    {[a EXCEPT !.n = @ - 1] : a \in {b \in @ : b.p = m.p /\ b.n > 0}}
                    \cup (IF On("OldAskKept")
                            THEN {b \in @ : b.p = m.p /\ b.n = 0} ELSE {})]
               /\ UNCHANGED <<ps, where, devlog, reg, issued, toL, out>>
          [] m.kind = "lot" ->
               /\ kept' = KeptFrom(m.lot)
               /\ UNCHANGED <<ps, tab, rec, queue, where, devlog, reg, issued,
                              toL, asks, out>>
          [] m.kind = "dev" ->          \* done here, once
               /\ kept'   = KeptFrom(m.lot)
               /\ reg'    = reg + 1
               /\ devlog' = [devlog EXCEPT ![m.c] = Append(@, reg + 1)]
               /\ out'    = Join(out, m.s.view)
               /\ toL'    = Told(l, Val("answer", None, "-", m.c, reg + 1))
               /\ UNCHANGED <<ps, tab, rec, queue, where, issued, asks>>
          [] m.kind = "irq" ->
               /\ kept' = KeptFrom(m.lot)
               /\ Deliver(m.c, ps, m.s)
               /\ out'  = Join(out, m.s.view)
               /\ UNCHANGED <<tab, rec, queue, where, devlog, reg, asks>>
          [] m.kind = "ret" ->
               /\ ps'    = [ps EXCEPT ![Home][m.c] =
                    [m.s EXCEPT !.arr = IF On("CrossedInterrupt") THEN @
                                        ELSE issued[m.c]]]
               /\ kept'  = IF On("ReturnNotNoted") THEN KeptFrom(m.lot)
                           ELSE [KeptFrom(m.lot) EXCEPT ![m.c] = None]
               /\ where' = IF On("ReturnNotNoted") THEN where
                           ELSE [where EXCEPT ![m.c] = Home]
               /\ UNCHANGED <<tab, rec, queue, devlog, reg, issued, toL, asks, out>>
  /\ UNCHANGED <<acc, dirty, want, up, gone, clock, author, knew, hist>>

\* Home takes up an ask once it has heard all that was said of the page before.
HomeHearsAsk(l) ==
  /\ Heard(l)
  /\ \E a \in asks[l] :
       /\ a.n = 0 \/ On("AskNotHeld")
       /\ asks'  = [asks EXCEPT ![l] = @ \ {a}]
       /\ queue' = [queue EXCEPT ![a.p] = Append(@, <<l, a.m>>)]
  /\ UNCHANGED <<halfv, tab, rec, where, kept, gone, devlog, reg, issued,
                 toHome, toL, ghostv>>

------------------------------------------------------------------------------
(* Who gets a page next. Home serves the first that waits.                   *)

InTheWay(p, h, m) ==
  {l \in Lenders \ {h} : IF m = "W" THEN tab[p][l] # "N" ELSE tab[p][l] = "W"}

Recall(p) ==
  /\ queue[p] # <<>>
  /\ LET h == Head(queue[p])[1]  m == Head(queue[p])[2]
         to == IF m = "W" THEN "N" ELSE "R"
     IN \E l \in InTheWay(p, h, m) :
          /\ ~gone[l] /\ rec[p][l] = "-"
          /\ rec' = [rec EXCEPT ![p][l] = to]
          /\ toL' = Told(l, Msg("recall", p, to, None, None, NoLot))
  /\ UNCHANGED <<halfv, tab, queue, where, kept, gone, devlog, reg, issued,
                 toHome, asks, ghostv>>

\* One that had the page to read is told to let go of it, and is not waited for:
\* whatever it hears after that, it hears after that word. Until it has said
\* that it did, it is not given the page anew. Who wrote it has to answer first,
\* as the bytes come with that.
Grant(p) ==
  /\ queue[p] # <<>>
  /\ LET h == Head(queue[p])[1]  m == Head(queue[p])[2]
         way == InTheWay(p, h, m)
     IN
     /\ \A l \in way : tab[p][l] = "R" /\ (rec[p][l] # "-" \/ On("ReadersNotTold"))
     /\ h # Home => (rec[p][h] = "-" \/ On("GrantOverRecall"))
     /\ queue' = [queue EXCEPT ![p] = Tail(@)]
     /\ IF h = Home
          THEN /\ acc' = [acc EXCEPT ![Home][p] = m]
               /\ UNCHANGED <<tab, toL>>
          ELSE /\ acc' = [acc EXCEPT ![Home][p] =
                            IF m = "W" THEN "N" ELSE IF @ = "W" THEN "R" ELSE @]
               /\ tab' = [tab EXCEPT ![p][h] = m]
               /\ toL' = Told(h, Val("grant", p, m, None, mem[Home][p]))
  /\ UNCHANGED <<mem, ps, dirty, want, up, rec, where, kept, gone, devlog, reg,
                 issued, toHome, asks, ghostv>>

------------------------------------------------------------------------------
(* When a server is lost.                                                    *)

Clean(l) ==  \* nothing is left of what l had in it
  /\ acc'   = [acc EXCEPT ![l] = [p \in Pages |-> "N"]]
  /\ ps'    = [ps EXCEPT ![l] = [c \in Procs |-> None]]
  /\ dirty' = [dirty EXCEPT ![l] = {}]
  /\ want'  = [want EXCEPT ![l] = [p \in Pages |-> "N"]]
  /\ toL'   = [toL EXCEPT ![l] = <<>>]

\* The power goes. What was said may still arrive. Home knows of nothing yet.
PowerLost(l) ==
  /\ Silence /\ up[l] /\ ~gone[l]
  /\ up' = [up EXCEPT ![l] = FALSE]
  /\ UNCHANGED <<acc, mem, ps, dirty, want, homev, linev, ghostv>>

\* Home takes l for gone: rightly, or because l was silent for too long. What
\* home has not acted on by now, it never will. The writes that only l knew of
\* have not been. Nothing else is done in this step: a second lender may be
\* lost before the first is dealt with.
TakenForGone(l) ==
  /\ ~gone[l]
  /\ gone' = [gone EXCEPT ![l] = TRUE]
  /\ LET part == On("LotInPart") /\ toHome[l] # <<>>
         m1   == IF part THEN Laid(mem, Head(toHome[l]).lot) ELSE mem
         dies == ~up[l] \/ ~CutOffRuns
     IN
     /\ mem'  = IF dies THEN [m1 EXCEPT ![l] = [p \in Pages |-> 0]] ELSE m1
     /\ hist' = [p \in Pages |-> IF tab[p][l] = "W"
                   THEN {i \in hist[p] : i <= m1[Home][p]} ELSE hist[p]]
     /\ IF dies THEN Clean(l) ELSE UNCHANGED <<acc, ps, dirty, want, toL>>
     /\ up' = IF dies THEN [up EXCEPT ![l] = FALSE] ELSE up
  /\ IF On("LateWords") THEN UNCHANGED <<toHome, asks>>
     ELSE toHome' = [toHome EXCEPT ![l] = <<>>] /\ asks' = [asks EXCEPT ![l] = {}]
  /\ queue' = [p \in Pages |-> NotOf(l, queue[p])]
  /\ rec'   = [p \in Pages |-> [rec[p] EXCEPT ![l] = "-"]]
  /\ UNCHANGED <<tab, where, kept, devlog, reg, issued, clock, author, knew, out>>

\* The mark on a page is taken away.
PageBack(l, p) ==
  /\ gone[l] /\ tab[p][l] # "N"
  /\ tab' = [tab EXCEPT ![p][l] = "N"]
  /\ UNCHANGED <<halfv, rec, queue, where, kept, gone, devlog, reg, issued,
                 linev, ghostv>>

\* A processor goes on at home from the last lot. If the device had been asked,
\* it gets the answer that was given then. Interrupts not taken come again.
ProcBack(l, c) ==
  /\ gone[l] /\ where[c] = l /\ kept[c] # None
  /\ LET s     == kept[c]
         again == s.wait /\ On("DeviceAgain")
         log   == IF again THEN Append(devlog[c], reg + 1) ELSE devlog[c]
         s1    == IF s.wait THEN [s EXCEPT !.wait = FALSE, !.ios = @ + 1,
                                           !.got = log[Len(log)]] ELSE s
     IN
     /\ reg'    = IF again THEN reg + 1 ELSE reg
     /\ devlog' = [devlog EXCEPT ![c] = log]
     /\ ps'     = [ps EXCEPT ![Home][c] =
          [s1 EXCEPT !.arr = IF On("InterruptForgotten") THEN @ ELSE issued[c]]]
  /\ where' = [where EXCEPT ![c] = Home]
  /\ kept'  = [kept EXCEPT ![c] = None]
  /\ UNCHANGED <<acc, mem, dirty, want, up, tab, rec, queue, gone, issued,
                 linev, ghostv>>

------------------------------------------------------------------------------
Next ==
  \/ \E h \in Halves, c \in Procs :
       \/ \E p \in Pages : Read(h, c, p) \/ Write(h, c, p)
       \/ Take(h, c)
  \/ \E p \in Pages, m \in {"R", "W"} : HomeWants(p, m)
  \/ \E c \in Procs : HomeDevice(c) \/ (\E d \in Procs : HomeInterrupts(c, d))
  \/ \E l \in Lenders, c \in Procs :
       \/ SendProc(c, l) \/ ReturnProc(l, c) \/ LenderDevice(l, c)
       \/ \E d \in Procs : LenderInterrupts(l, c, d)
       \/ ProcBack(l, c)
  \/ \E l \in Lenders, p \in Pages :
       \/ \E m \in {"R", "W"} : AskFor(l, p, m)
       \/ \E to \in {"N", "R"} : GiveBack(l, p, to)
       \/ PageBack(l, p)
  \/ \E l \in Lenders : \/ PlainLot(l) \/ LenderHears(l) \/ HomeHears(l)
                        \/ HomeHearsAsk(l) \/ PowerLost(l) \/ TakenForGone(l)
  \/ \E p \in Pages : Recall(p) \/ Grant(p)

Spec == Init /\ [][Next]_vars

\* What must go on by itself. Nothing obliges a program to do anything, a
\* lender to give back unasked, or a server to fail.
Fair ==
  /\ \A l \in Lenders :
       /\ WF_vars(LenderHears(l)) /\ WF_vars(HomeHears(l))
       /\ WF_vars(HomeHearsAsk(l))
       /\ WF_vars(~up[l] /\ TakenForGone(l))
       /\ \A p \in Pages : WF_vars(PageBack(l, p))
       /\ \A c \in Procs : WF_vars(ProcBack(l, c))
  /\ \A p \in Pages : WF_vars(Recall(p)) /\ WF_vars(Grant(p))
LiveSpec == Spec /\ Fair

------------------------------------------------------------------------------
(* What must hold.                                                           *)

Present == {h \in Halves : h = Home \/ ~gone[h]}  \* not taken for gone

\* On its way to l is the word to let go of page p.
IsTold(l, p) == \E i \in 1..Len(toL[l]) :
                  toL[l][i].kind = "recall" /\ toL[l][i].p = p /\ toL[l][i].to = "N"

\* 1. One half may write a page, or any number may read it. Where one may write it,
\* another that reads it still has been told to let go.
OneWriterOrReaders ==
  \A p \in Pages, h, i \in Present :
    (h # i /\ acc[h][p] = "W") =>
      acc[i][p] = "N" \/ (i # Home /\ acc[i][p] = "R" /\ IsTold(i, p))

\* 2. Whoever may read a page reads its last write, or the one before it for as long as
\* it has not heard that it is to let go; and no processor there knows of anything
\* that was made after what it would read was overwritten. "Last" is one order
\* for all: that in which the writes were made, less those that went with a lost server.
ReadsLastWrite ==
  \A p \in Pages, h \in Present : Readable(h, p) =>
    \/ mem[h][p] = Cur(p)
    \/ /\ h # Home /\ acc[h][p] = "R" /\ IsTold(h, p) /\ mem[h][p] \in hist[p]
       /\ \A c \in Procs : ps[h][c] # None => Past(ps[h][c].view)[p] <= mem[h][p]

\* Every place where processor c is or is on its way to, but for lost servers.
Places(c) ==
  {<<h, 0, ps[h][c]>> : h \in {i \in Present : ps[i][c] # None}}
  \cup UNION {{<<l, i, toL[l][i].s>> : i \in {j \in 1..Len(toL[l]) :
                 toL[l][j].kind = "proc" /\ toL[l][j].c = c}} :
              l \in {k \in Lenders : ~gone[k]}}
  \cup UNION {{<<l, 100 + i, toHome[l][i].s>> : i \in {j \in 1..Len(toHome[l]) :
                 toHome[l][j].kind = "ret" /\ toHome[l][j].c = c}} :
              l \in {k \in Lenders : ~gone[k]}}

\* 5. No processor is lost or is in two places. While a loss is dealt with it
\* may be in none, if home has what it will go on from.
OneOfEach ==
  \A c \in Procs :
    /\ Cardinality(Places(c)) <= 1
    /\ Places(c) = {} => where[c] # Home /\ gone[where[c]] /\ kept[c] # None

\* What c goes on from as things stand.
State(c) == IF Places(c) = {} THEN kept[c]
            ELSE (CHOOSE x \in Places(c) : TRUE)[3]

\* 3. Nobody who goes on knows of a write that has been undone, the outside
\* does not either, and each write that stands is known to who made it (so none
\* is made again).
NothingSeenIsUndone ==
  /\ \A p \in Pages : out[p] \in hist[p]
  /\ \A c \in Procs : State(c) # None =>
       \A p \in Pages : /\ State(c).view[p] \in hist[p]
                        /\ \A i \in hist[p] : (i > 0 /\ author[i] = c)
                                                => State(c).view[p] >= i

\* 4. What a processor believes that it did to the device is what the device
\* had from it, and the answers are the same.
DeviceOnce ==
  \A c \in Procs : State(c) # None =>
    LET s == State(c)  n == Len(devlog[c]) IN
    /\ n = s.ios \/ (s.wait /\ n = s.ios + 1)
    /\ s.ios > 0 => s.ios <= n /\ s.got = devlog[c][s.ios]

\* 6. An interrupt that home has for a processor has reached it, or is on its
\* way behind it. Each was sent once by who believes to have sent it.
OnItsWay(c) ==
  LET l == where[c]
      at == {j \in 1..Len(toL[l]) : toL[l][j].kind = "proc" /\ toL[l][j].c = c}
      from == IF at = {} THEN 0 ELSE Max(at)
  IN Cardinality({j \in 1..Len(toL[l]) :
       j > from /\ toL[l][j].kind = "irq" /\ toL[l][j].c = c})
HomeKnows(c) == IF ps[Home][c] # None THEN ps[Home][c] ELSE kept[c]
NoInterruptLost ==
  /\ \A c \in Procs :
       /\ State(c) # None => State(c).took <= issued[c]
       /\ ps[Home][c] # None => ps[Home][c].arr = issued[c]
       /\ \A x \in Places(c) :
            (x[1] # Home /\ x[2] < 100) => x[3].arr + OnItsWay(c) = issued[c]
  /\ (\A c \in Procs : HomeKnows(c) # None) =>
       Sum(issued, Procs) = Sum([c \in Procs |-> HomeKnows(c).ipis], Procs)

\* These two are false, and TLC has to say so: the check does reach a second
\* loss before the first is dealt with, and a loss that takes a write with it.
NeverTwoAtOnce ==
  ~ \A l \in Lenders : gone[l] /\ \E c \in Procs : where[c] = l
NeverUndone == \A i \in 1..clock : \E p \in Pages : i \in hist[p]

\* 7. Who waits for a page gets it, or its half is lost.
Served ==
  /\ \A l \in Lenders, p \in Pages :
       (want[l][p] # "N") ~> (want[l][p] = "N" \/ gone[l])
  /\ \A p \in Pages : InQueue(Home, p) ~> ~InQueue(Home, p)

Alike == Permutations(Lenders) \cup Permutations(Procs) \cup Permutations(Pages)
=============================================================================
