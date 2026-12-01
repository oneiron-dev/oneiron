# Notes of the call (`src/call.rs` and `src/call/`), the Gate's third round

Three numbers (`JOBS=4 tools/crate_seconds.sh core-gate`, other builds on the machine, sixth round): `cargo check -p core-gate`
after a warm one-line edit 0.54 s; `cargo test -p core-gate` 19.42 s (build and run; the run alone about 10 s); lines of
Rust of the crate 26,928 (26,659 before the round; `call.rs` 1,286, was 1,230).

Each line: `id | kind | weight | one line`.

- call-r3-1 | ORDER | heavy | A put's and a rotation's bytes are deposited after the caller is proved and the repeat is answered, before the judgement (card T27); the request's digest (GA-3) is still made over the bytes as sent, so the row of the call keeps a plain digest of a secret's value until the request's mark is keyed (card T21).
- call-r3-2 | CONTRACT-GAP | heavy | A put and a rotation are still never held (`gate.value_never_held`): the sweep of deposits names no held act, so the deposit of a held put would be dropped at the next tick (`TRIAL[join-T27-open-acts]`; `hands::deposit_named_by` is the reader the sweep needs).
- call-r3-3 | CROSS-NOTION | heavy | A rotation owes `secret.retire_keys` and its keys are retired against the commit's witness right after it; the tick's drain of that marker finishes only records that read erased, so a rotation's marker stays owed until the tick calls Secret's `resume_retires` for it.
- call-r3-4 | ORDER | medium | The authority over one mode row or one give is judged inside the body, after the wait. The door runs such a body once more before it opens an ask (`TRIAL[join-reaches-authority]`), so a caller the body refuses is refused and not asked about. A Setting's key is no longer among them (call-r4-1).
- call-r3-5 | CROSS-NOTION | medium | CLOSED in the fourth round (call-r4-1): the stand-in that read "a Grant of the Owner's that names a guard covers another actor" from a body's answer is gone with its mark.
- call-r3-6 | CONTRACT-GAP | medium | A repeat proves the kept answer against the keys on the act's measurement row. An act whose view served no row writes none and its answer is given again; a kept answer written before this round has no record and is given again as before.
- call-r3-7 | SILENT | medium | A withheld kept answer reads as an empty output with the first receipt, the same as a verb whose answer is not kept (C74): the caller cannot tell the two apart.
- call-r3-8 | CONTRACT-GAP | medium | A read's proof spends no nonce (`TRIAL[join-GR11-read]`): a read writes no row of its call and may be asked again under the same id.
- call-r3-9 | TABLE-GAP | medium | Work a hook asks for after the verb (a proposal, an enqueued call) is noted and not composed (`TRIAL[join-hook-owed]`); before the verb, a hook's ask, proposal and enqueued call still refuse with `gate.not_built`.
- call-r3-10 | CONTRACT-GAP | medium | A port call binds the catalogue rows of the packs that take part up to the commit that journals the intent; the send itself still checks the frozen route and not the pin in force then.
- call-r3-11 | CONTRACT-GAP | medium | An act resumed from its own ask that a further outer act waits on is still refused when its body waits (`TRIAL[join-inner-of-held]`, narrowed); an inner act that ends stale after its resume still stays held.
- call-r3-12 | TYPE-GAP | light | `Origin::Job` names the work and not the try that started the firing, so the fence checked at the write is the try open now.

Where a stopwatch or a counter will hang: `call::through_the_door` (deposits per call, time in Secret's deposit); `call::act_facts`
(the one call of `core_body::reaches` per act); `call::body_would_answer` (bodies run twice); `call::kept_answer_now` (rows proved
again per repeat, answers withheld); `call::spent_proof` (nonces spent, replays refused); `nested::GateCalls::route_through`
(catalogue rows read per port call); `hooks::after` (hooks run, failures noted); `call::write` (time from the second judgement to
the commit).

## The fourth round (the door)

- call-r4-1 | ORDER | heavy | Who may change a Setting's key is judged at the door before the wait (`act_facts` asks `judge::may_change_key` for `setting.set` and `setting.clear`): a risky key changed by someone who is no proved Owner and holds no Grant of the Owner's that names it is refused `setting.risky_needs_owner` at the judging stage, in either direction and under any mode, and no ask is opened; under such a Grant the key's guard is handed to Check-in as granted and the act asks nobody for it (card T10). The body judges the same again at the write, where the mark and the Grant are expected as seen.
- call-r4-2 | CONTRACT-GAP | heavy | Check-in's facts are built ONCE with all the act reaches (`judge::wait_facts_reaching`, with the person the act is for). Before, the effects bound to the call were added after the facts were built, so the Owner's exempt act (card T10: "switching off the Owner's own guard" takes no confirm) was never read and his own relaxing of a risky Setting was held.
- call-r4-3 | CROSS-NOTION | heavy | NOT BUILT, a decision of the design: `people.start_way_back` called under the recovery root's key is held for an ask to a ladder whose only person is the asker (the root's proof never counts for owning, card T24; the verb declares the guarded effect of a change of keys). Nobody can settle it in a vault with one Owner. Card T24 gives that key one power, to open a hold; the door has no arm for it and Check-in no basis.
- call-r4-4 | CONTRACT-GAP | medium | SUPERSEDED (rounds 5 and 6): every firing of a pack's own job is judged under the pack's own Grant, whichever power it names, and Check-in decides the wait with the default of a pack's standing Grant (`WaitFacts.standing_grant`); the field `FiringPower.of_the_job` is gone.
- call-r6-1 | CONTRACT-GAP | heavy | Card T12: an outcome hearing is never handed to Check-in and never held (`outcome_is_told`). It runs under the pack's own Grant (a missing power refuses it); no row of the Owner's about asking holds it; an entry that reaches a guarded effect is refused `gate.outcome_entry_guarded`, neither held nor run, and the outcome stays owed. So `held.rs`'s "an outcome told is never held" holds by construction, and no kept call of an outcome ends "held" or "dropped".
- call-r6-2 | CONTRACT-GAP | medium | The sure-model port is called only when the mode in force is "ask when unsure" (`judge::does_it_wait_asking` composes the mode first and takes the port's call as a closure).
- call-r6-3 | CONTRACT-GAP | heavy | Card T21: `Gate::call` hands its caller the receipt as that caller may see it (`as_its_caller_sees`: `commit::receipt_as_seen` with the caller's reader at the act's place, judged on the state the call left), at the first answer, a repeat, a held act and a refusal. Inside the Gate (`run`, the tick's reports, a nested call) a receipt still names every changed key. One place, not one per commit: the caller of a tick's act is the core itself.
- call-r6-4 | CROSS-NOTION | heavy | Card T13: after `sign::sign_drafts` the door calls the bodies' `signed_gives_came_with`, which records each signed give of a catalogue move against the hash its row has chosen, in the same commit (`core_pack::signed_give_came_with`). The give's holder is not read there (Grant offers no reader of a give's payload): it rests on only Pack's moves writing a catalogue row.
- call-r4-5 | CONTRACT-GAP | medium | The routed bodies (`hands::plain`) still hand the audience what the view showed as if every source were proved (`Sources::unaddressed`); the core's and a pack's bodies hand `view.sources()` (SC26).
- call-r4-6 | CROSS-NOTION | medium | The Owner's own export (card T10) is handed to Check-in by the export's two verbs' names (`TRIAL[seam-checkin-export]`): no effect name exists yet for a verb to declare. With it Check-in lets a proved Owner's export go before the mode in force is read, so no policy row holds it back.

## Old-fix properties (the ids of the brief's table that are about the call)

- GA1, GA2, GA3, GA4, GA6, GA9, GA12, GA15, GA16, GA17: named in the doc comments of the tests of `call/tests.rs` that hold them. GA4, GA5, GA7, GA9, GA12: `call/tests_joins.rs`. GA10, GA30: `call/tests_round3.rs` (the repeat). GA21: `tables/joins_bodies.rs` (the risky Setting at the door). GA2, GA30 at the judgement made again: `core-gate-read/src/judge.rs`.
- GA20 | held by the shape, no test of its own: the caller is proved once in `through_the_door`, and `Flight.actor` is the one identity the judgement, the body, the hold and the write read.
- GA8 | fell away at the call: the old "one active producer per scoped invocation" is Run's try and fence; the call checks the try at the write (`served_to_the_try`).
- GA14, GA27 | not held by a test of the call yet: a refusal keeps its typed word through every stage (`refuse`), and the Gate has no preview entry.

