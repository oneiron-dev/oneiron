# Notes of the call (`src/call.rs` and `src/call/`), the Gate's third round

Three numbers, measured with other builds on the machine, 4 jobs: `cargo check -p core-gate --tests` after a one-line edit
of `call.rs` about 1 to 3 s; `cargo test -p core-gate` 20 s with its build, 7 to 10 s of that the 286 tests; lines of Rust of
these files 2,727 without tests (2,393 before the round), the crate 24,784.

Each line: `id | kind | weight | one line`.

- call-r3-1 | ORDER | heavy | A put's and a rotation's bytes are deposited after the caller is proved and the repeat is answered, before the judgement (card T27); the request's digest (GA-3) is still made over the bytes as sent, so the row of the call keeps a plain digest of a secret's value until the request's mark is keyed (card T21).
- call-r3-2 | CONTRACT-GAP | heavy | A put and a rotation are still never held (`gate.value_never_held`): the sweep of deposits names no held act, so the deposit of a held put would be dropped at the next tick (`TRIAL[join-T27-open-acts]`; `hands::deposit_named_by` is the reader the sweep needs).
- call-r3-3 | CROSS-NOTION | heavy | A rotation owes `secret.retire_keys` and its keys are retired against the commit's witness right after it; the tick's drain of that marker finishes only records that read erased, so a rotation's marker stays owed until the tick calls Secret's `resume_retires` for it.
- call-r3-4 | ORDER | medium | The authority over one risky key, one mode row or one give is judged inside the body, after the wait. The door runs such a body once more before it opens an ask (`TRIAL[join-reaches-authority]`), so a caller the body refuses is refused and not asked about.
- call-r3-5 | CROSS-NOTION | medium | "A Grant of the Owner's that names a guard covers another actor" (card T10) is taken from the body's answer for a risky Setting, with the judgement made once more without the guard (`TRIAL[join-checkin-guards]`); Check-in's `decide_with_guards` is the place for it.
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
