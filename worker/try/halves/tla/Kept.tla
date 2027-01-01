-------------------------------- MODULE Kept --------------------------------
(* The home of a kept machine dies, or is only taken for dead: HALVES.md,    *)
(* "With its connections open". Who has heard something hears nothing that   *)
(* contradicts it. What the machine is at is a number that grows, and a      *)
(* message has the number of the moment in which it was sent.                *)
EXTENDS Naturals, Sequences, TLC

CONSTANTS
  MaxState,   \* how far the machine computes
  MaxSeq,     \* saves and points that count as one
  MaxPoints,  \* points into the pool
  MaxBreaks,  \* how often the line to the server that follows breaks
  Mistakes    \* the set of planted mistakes; {} is the protocol

On(m) == m \in Mistakes
None  == 1000
Max2(a, b) == IF a > b THEN a ELSE b

VARIABLES
  \* ---- at home
  up,       \* the home has power
  at,       \* what its machine is at
  queue,    \* what it sent and nobody has heard: a sequence of numbers
  seq,      \* the number of the last save, or of the point that counted as one
  line,     \* "none"; "begun": somebody follows it, no point yet; "base": a
            \* point was taken with this row; "live": what is sent waits for
            \* saves, and not for points
  base,     \* the point that this row begins with
  sMark,    \* how much of the queue goes with the save under way; None: none is
  sSeq,     \* that save's number once it was taken, or None
  pMark,    \* how much of the queue goes with the point under way, or None
  pWait,    \* that point, or None
  \* ---- the line between them
  toThere, toHome,
  \* ---- the server that follows it
  last,     \* the last save it took, in its memory
  disk,     \* the saves it has on its disk: a set of <<number, state>>
  late,     \* only with a mistake: answered, and not on the disk yet
  closed,   \* the machine went on here: it takes none any more
  \* ---- the cluster
  points,   \* the points it knows: <<id, number, state, ready>>
  exists,   \* the machine that was has not been removed
  \* ---- whoever keeps it
  chosen,   \* the point it goes on from, or <<>>
  went,     \* the state that it went on from, or None
  refused,  \* it did not go on, as a save was missing
  \* ---- the clients
  heard, breaks

homev  == <<up, at, queue, seq, line, base, sMark, sSeq, pMark, pWait>>
linev  == <<toThere, toHome>>
therev == <<last, disk, late, closed>>
keepv  == <<chosen, went, refused>>
vars   == <<homev, linev, therev, points, exists, keepv, heard, breaks>>

Init ==
  /\ up = TRUE /\ at = 0 /\ queue = <<>> /\ seq = 0 /\ line = "none" /\ base = None
  /\ sMark = None /\ sSeq = None /\ pMark = None /\ pWait = None
  /\ toThere = <<>> /\ toHome = <<>>
  /\ last = None /\ disk = {} /\ late = {} /\ closed = FALSE
  /\ points = {<<1, None, 0, TRUE>>} /\ exists = TRUE
  /\ chosen = <<>> /\ went = None /\ refused = FALSE /\ heard = 0 /\ breaks = 0

\* Where a mark is once so many went.
Less(mark, many) == IF mark = None THEN None ELSE IF mark > many THEN mark - many ELSE 0

Hears(many) ==
  /\ heard' = IF many = 0 THEN heard ELSE Max2(heard, queue[many])
  /\ queue' = SubSeq(queue, many + 1, Len(queue))

----------------------------------------------------------------------------
(* The machine *)
Computes ==
  /\ up /\ at < MaxState /\ at' = at + 1
  /\ UNCHANGED <<up, queue, seq, line, base, sMark, sSeq, pMark, pWait, linev, therev, points, exists, keepv, heard, breaks>>

Sends ==
  /\ up /\ Len(queue) < 2 /\ (IF queue = <<>> THEN TRUE ELSE queue[Len(queue)] < at) /\ at > heard
  /\ queue' = Append(queue, at)
  /\ UNCHANGED <<up, at, seq, line, base, sMark, sSeq, pMark, pWait, linev, therev, points, exists, keepv, heard, breaks>>

----------------------------------------------------------------------------
(* Saves *)
Marks ==
  /\ up /\ line = "live" /\ sMark = None /\ queue # <<>>
  /\ sMark' = Len(queue)
  /\ UNCHANGED <<up, at, queue, seq, line, base, sSeq, pMark, pWait, linev, therev, points, exists, keepv, heard, breaks>>

Saves ==
  /\ up /\ line = "live" /\ sMark # None /\ sSeq = None /\ seq < MaxSeq
  /\ seq' = seq + 1 /\ sSeq' = seq + 1
  /\ toThere' = Append(toThere, <<seq + 1, at>>)
  /\ UNCHANGED <<up, at, queue, line, base, sMark, pMark, pWait, toHome, therev, points, exists, keepv, heard, breaks>>

\* The mark is made once the machine's state was taken: what it sent in between goes too.
MarkedLate == IF On("MarkAfterTheState") THEN Len(queue) ELSE sMark

ThereTakes ==
  /\ toThere # <<>> /\ toThere' = Tail(toThere)
  /\ LET one == Head(toThere) IN
     IF (closed /\ ~On("NeverClosed")) \/ (last # None /\ one[1] # last + 1)
     THEN UNCHANGED <<toHome, last, disk, late>>
     ELSE /\ last' = one[1] /\ toHome' = Append(toHome, one[1])
          /\ IF On("AnswersBeforeTheDisk") THEN late' = late \cup {one} /\ UNCHANGED disk
             ELSE disk' = disk \cup {one} /\ UNCHANGED late
  /\ UNCHANGED <<homev, closed, points, exists, keepv, heard, breaks>>

WritesLate ==
  /\ late # {} /\ disk' = disk \cup late /\ late' = {}
  /\ UNCHANGED <<homev, linev, last, closed, points, exists, keepv, heard, breaks>>

HomeHears ==
  /\ up /\ toHome # <<>> /\ toHome' = Tail(toHome)
  /\ IF sSeq # None /\ Head(toHome) >= sSeq
     THEN /\ Hears(MarkedLate) /\ sMark' = None /\ sSeq' = None
          /\ pMark' = Less(pMark, MarkedLate)
     ELSE UNCHANGED <<heard, queue, sMark, sSeq, pMark>>
  /\ UNCHANGED <<up, at, seq, line, base, pWait, toThere, therev, points, exists, keepv, breaks>>

(* Nobody follows it any more: the row ends, and what is sent waits for points. *)
Breaks ==
  /\ up /\ line # "none" /\ breaks < MaxBreaks /\ breaks' = breaks + 1
  /\ line' = "none" /\ base' = None /\ sMark' = None /\ sSeq' = None
  /\ toThere' = <<>> /\ toHome' = <<>> /\ last' = None
  /\ UNCHANGED <<up, at, queue, seq, pMark, pWait, disk, late, closed, points, exists, keepv, heard>>

Follows ==
  /\ up /\ line = "none" /\ ~closed /\ line' = "begun" /\ last' = None
  /\ UNCHANGED <<up, at, queue, seq, base, sMark, sSeq, pMark, pWait, linev, disk, late, closed, points, exists, keepv, heard, breaks>>

----------------------------------------------------------------------------
(* Points. One is taken while the machine is held still, as a save is. *)
Id == 1 + (CHOOSE n \in 0..MaxPoints : \E p \in points : p[1] = n /\ \A q \in points : q[1] <= n)

Point ==
  /\ up /\ exists /\ pWait = None /\ sMark = None /\ Id <= MaxPoints
  /\ (line # "none" => seq < MaxSeq)
  /\ LET counts == line # "none"
         place == IF counts THEN seq + 1 ELSE None IN
     /\ seq' = IF counts THEN seq + 1 ELSE seq
     /\ points' = points \cup {<<Id, place, at, FALSE>>}
     /\ pWait' = Id
     /\ pMark' = IF line = "live" THEN None ELSE Len(queue)
     \* A row that goes on has it as a save too. One that begins does so with it.
     /\ toThere' = IF line \in {"base", "live"} THEN Append(toThere, <<seq + 1, at>>) ELSE toThere
     /\ IF line = "begun" THEN line' = "base" /\ base' = Id ELSE UNCHANGED <<line, base>>
  /\ UNCHANGED <<up, at, queue, sMark, sSeq, toHome, therev, exists, keepv, heard, breaks>>

\* The pool has all of it, and the cluster agrees. Not once the machine was removed.
Ready ==
  /\ pWait # None /\ (exists \/ On("ReadyThoughRemoved"))
  /\ points' = {IF p[1] = pWait THEN <<p[1], p[2], p[3], TRUE>> ELSE p : p \in points}
  /\ UNCHANGED <<homev, linev, therev, exists, keepv, heard, breaks>>

IsReady(id) == \E p \in points : p[1] = id /\ p[4]

PointLetsGo ==
  /\ up /\ pWait # None
  /\ IsReady(pWait) \/ On("ByItsOwnWord")
  /\ IF pMark # None /\ (exists \/ On("ReadyThoughRemoved"))
     THEN Hears(pMark) /\ sMark' = Less(sMark, pMark) ELSE UNCHANGED <<heard, queue, sMark>>
  /\ pMark' = None /\ pWait' = None
  /\ UNCHANGED <<up, at, seq, line, base, sSeq, linev, therev, points, exists, keepv, breaks>>

GoesLive ==
  /\ up /\ line = "base" /\ IsReady(base) /\ line' = "live"
  /\ UNCHANGED <<up, at, queue, seq, base, sMark, sSeq, pMark, pWait, linev, therev, points, exists, keepv, heard, breaks>>

----------------------------------------------------------------------------
(* Losses. The server that follows may lose its memory too, and keeps its disk. *)
HomeDies ==
  /\ up /\ up' = FALSE /\ toHome' = <<>>
  /\ UNCHANGED <<at, queue, seq, line, base, sMark, sSeq, pMark, pWait, toThere, therev, points, exists, keepv, heard, breaks>>

AllDie ==
  /\ up /\ up' = FALSE /\ toHome' = <<>> /\ toThere' = <<>> /\ last' = None /\ late' = {}
  /\ UNCHANGED <<at, queue, seq, line, base, sMark, sSeq, pMark, pWait, disk, closed, points, exists, keepv, heard, breaks>>

----------------------------------------------------------------------------
(* It goes on. The home may be dead, or alive and silent: nobody can tell. *)
Newest == CHOOSE p \in points : p[4] /\ \A q \in points : q[4] => q[1] <= p[1]

Chooses ==
  /\ chosen = <<>> /\ went = None /\ chosen' = Newest
  /\ UNCHANGED <<homev, linev, therev, points, exists, went, refused, heard, breaks>>

Removes ==
  /\ chosen # <<>> /\ exists /\ exists' = FALSE
  \* Another may have got ready since, and let something out.
  /\ chosen' = IF On("ThePointFoundFirst") THEN chosen ELSE Newest
  /\ UNCHANGED <<homev, linev, therev, points, went, refused, heard, breaks>>

After(p) == {one \in disk : p[2] # None /\ one[1] > p[2]}
Whole(p) == \A one \in After(p) : \A n \in (p[2] + 1)..one[1] : \E other \in After(p) : other[1] = n
LastOf(p) == IF After(p) = {} THEN p[3] ELSE (CHOOSE one \in After(p) : \A other \in After(p) : other[1] <= one[1])[2]

GoesOn ==
  /\ chosen # <<>> /\ ~exists /\ went = None /\ ~refused /\ closed' = TRUE
  /\ IF On("SavesPassedOver") THEN went' = chosen[3] /\ UNCHANGED refused
     ELSE IF On("PointWithoutANumberRefused") /\ chosen[2] = None /\ disk # {} THEN refused' = TRUE /\ UNCHANGED went
     ELSE IF Whole(chosen) THEN went' = LastOf(chosen) /\ UNCHANGED refused
     ELSE refused' = TRUE /\ UNCHANGED went
  /\ UNCHANGED <<homev, linev, last, disk, late, points, exists, chosen, heard, breaks>>

Next ==
  \/ Computes \/ Sends \/ Marks \/ Saves \/ ThereTakes \/ WritesLate \/ HomeHears \/ Breaks \/ Follows
  \/ Point \/ Ready \/ PointLetsGo \/ GoesLive \/ HomeDies \/ AllDie \/ Chooses \/ Removes \/ GoesOn

Spec == Init /\ [][Next]_vars

----------------------------------------------------------------------------
(* Nobody has heard anything that the machine which went on does not know,   *)
(* then and at any time after: its home may live on, and nobody hears it.    *)
NothingHeardIsUndone == went # None => heard <= went
\* It always goes on: none of these losses leaves it with a save that is missing.
ItGoesOn == ~refused
\* What the check has to be able to reach.
NeverByASave == ~(went # None /\ went > chosen[3] /\ heard = went)
NeverAfterAFalseAlarm == ~(went # None /\ up /\ at > went)
=============================================================================
