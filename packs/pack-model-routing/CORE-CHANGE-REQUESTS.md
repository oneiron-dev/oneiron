# Requests to the core from the model routing pack

`id | the signature or behaviour you need | why, in ten words | which sentence it blocks`

MR-1 | `ActContext` names the machine the act runs on (an `Id`) | cooldown and here rows are one a machine | sentence 2 (the report of every machine), and the design's choice 9
MR-2 | a pack's own job can leave a notice for the Owner (a row he is shown, or a core verb to call) | `model.retire.notify` computes notices and can tell nobody | the brief's job "tells owners at the notice days" (no sentence of the gate)
MR-3 | the core's port `memory.index.embedder` declares an operation a pack's verb can fill (`.filling`) | the pack cannot fill the embedder port as declared | none of the gate; the brief's "ports filled"
MR-4 | a place for a pack's rows that contains every world (the vault's level above the worlds) | a catalogue put once should serve every world | none of the gate; today a catalogue is put in each world
MR-5 | a body can wait on a nested act that itself waits on a held act (a wait two deep): today `gate.nested_act_held` | the walk waits on an attempt that waits on its held filler | none of the nine; any call whose filler's entry is held for an ask
MR-6 | an inner act whose answer is not kept hands its answer once to the act that waited on it, after the hold is decided: today `DoneNotAtHand` | a held filler's answer is lost and its request was sent | none of the nine; sentence 8's "no kept answer" together with a held filler
MR-7 | `PortAnswer::Refused` says whether the filler's entry BEGAN (refused at the door, or by or after its body) | a word alone cannot prove that nothing left | sentence 6: "nothing is sent again" rests on a list of the Gate's words today

Known by their ids and not filed again (the second mend run): G35 (a route the Gate attests: sentence 3, and the hosted
"own server" of sentence 7), G114's rest (a receipt that names the offer served and the one passed over: sentence 1),
G115 (a kept answer bound to the rows a call was served from: sentence 8), G213 (a verb only its own pack calls: the
mark of a probe that is out across acts), MW-1 (a paid request sent and answered inside its act: sentences 5, 6, 9).
Built by the core since and in use: the word a done act's receipt ends in (`Answer::ending_in`, landing 7). Nothing
else of the core's landings 7 and 11 was waited for by a line of this file: MR-1 to MR-6 stand as written.
The third mend run: BUILT by the core and in use: a held fill bound to its row (`BoundEnvelope::of_row`, landing 11,
the packs' need CHAN-R5): every fill of this pack is bound. MR-5 is narrower now: a walk no longer answers
`gate.nested_act_held` (its attempt does not wait and ends its held fill); the need stands for a walk that WAITS on a
filler that asks. G35 now also blocks the whole re-ask half of sentence 7 (no offer is "on this machine" for it).
Nothing of this file waited for `goes_with`, a heard plain row, the writer's class or Memory's claim moves: this
pack's rows are about no person and it calls no move of Memory's.
The fifth mend run (after the Gate's runs five to eight): BUILT by the core and in use: MR-5 (a wait two deep: the walk
waits on its attempt, the attempt on its held fill) and the first half of MR-6 (an answer that is not kept is handed
once to the act that waited, one deep). MR-6 STANDS for the hand-over two deep: `model.generate.unkept` that waited is
told `DoneNotAtHand` and ends `model.not_confirmed` after its one request. G115 is answered: sentence 8 passes. Known
by their ids and not filed again: CHAN-R9 (an envelope of more than one row: a held fill bound to the offer's, the
provider's and the model's rows), TAG-N10 (a caller that was itself held first meets `gate.nested_act_held` below it),
the read of the outcome of a held act (an attempt that waited cannot read its fill's answer before its checks).
MR-8 | `CoreCalls::fill_outcome(&self, call: &PortCall) -> Option<PortAnswer>`: for the operation and filler `call` names, the outcome of the fill THIS act already started (as `call_port` would answer it on a run again: answered, refused, held, done and not at hand), and `None` when this act started none; it starts nothing. (Or, less: `CoreCalls::runs_again(&self) -> bool`.) | an attempt must settle its fill before its own checks | HIGH 4 of the outside reading; sentences 6 and 9 once the paid path is carried (the deadline and the live checks come after the fill's answer, its usage and its cooldown rows)
The seventh run, after landing 44 (the Gate's held acts in depth): ANSWERED and in use: MR-5 (a wait at any depth) and the rest of MR-6 (an answer that is not kept is handed once at every depth: `model.generate.unkept` that waited ends served). TAG-N10 is answered by the same landing (not proved by a door of this pack). MR-7 and MR-8 stand; CHAN-R9 stands (the fill is bound to the offer's one row and needs the provider's and the model's too).
The eighth run (a short mend run): MR-8 is NARROWED. BUILT IN THE PACK, and asked of the core no more: the deadline half. `model.bind` answers a form of its own with the moment of the bind (`Bound`); the Gate keeps it, so a run again is handed the first run's moment. A call past its deadline at that moment ends `model.failure.timeout` (true: no fill was started); a deadline that passed since marks a run again, which asks for its fill FIRST and serves its answer. The lesser form `CoreCalls::runs_again` is asked no more: the pack reads a run again from its kept binding (withheld, or of an earlier moment than the run's own).
MR-8 (what is LEFT) | `CoreCalls::fill_outcome(&self, call: &PortCall) -> Option<PortAnswer>` as written above: the outcome of the fill THIS act already started, `None` when it started none, and it STARTS NOTHING | asking the fill first starts one when none was started | no sentence's word; four places where "the fill asked first" cannot stand in, because the pack cannot tell a fill that was started from one that was not: (1) off the record, the filler's report changed during the hold: asked first, a fill that was never started would go to a filler that keeps its answer, so a run again answers `model.not_confirmed` and the answer of a fill the yes sent is discarded; (2) the model's row lost an ability a raw parameter needs during the hold: the same end; (3) a run again in the SAME millisecond as its bind reads as a first run, and its checks of the rows as they stand answer their first-run words (`model.answer_kept` lets a walk hand on); (4) an attempt that waited on its own held BIND (not on a fill) and runs again past the deadline in a later millisecond asks for a fill it never started: a filler that does not ask is sent a request past the deadline

