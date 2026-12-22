# pack-experiment-loop: needs of the core

`id | the signature or behaviour needed | why, in ten words | which sentence it blocks`

Filed in the first mend run:

- EXP-N1 | a body reads a row that an inner act or a fill of ITS OWN act just committed (its view is the snapshot of the act's start) | the output of a run is graded from its own row | none (done today by a nested read verb of the pack's own, one more act for each graded run)
- EXP-N2 | a body is told whether an act it left held still waits, was refused, or ended on a changed row | the job's mark cannot tell a "no" from an open ask | none (the mark is ended by a change of a bound row)
- EXP-N3 | an agent's write under a Grant by name opens an ask the Owner is shown (or says whom it asks) | a test cannot have the writer's run answered | sentence 2 (the writer as a run of an agent)
- EXP-N5 (filed in the second mend run) | a fill names SEVERAL rows of the calling pack, each frozen at the ask (`BoundEnvelope::of_row` carries one) | a run's request is made from three rows | none (a run for a candidate marked invalid while held is not made today: proved; a held make of a weave is not proved)
- EXP-N4 (for the pack `tasks`, not the core) | `tasks.ask` takes a caller's key as `tasks.create` does | one ask for a verdict across lost commits | none (the standing ask is found by `tasks.list`) ANSWERED: the keyed form of `tasks.ask` landed and the third mend run uses it (the lookup by the question is removed).

No new need was filed in the first build. The needs the pack's brief lists by their ids, and what each blocks here:

- G76 | "not by the candidate's writer nor its lineage" on `experiment.expose` and `experiment.confirm` | the body knows the writer, the Gate knows the lineage | sentence 2 (the lineage half): PARTIALLY ANSWERED for writer runs and runs descending from the stored candidate writer via `CoreCalls::actor_in_lineage_of` comparing Gate-proved actor chain and bound run ancestry to `CandidateRow.writer` (does not claim all of G76: `CandidateRow` is unchanged, no reverse/sibling attribution or unique-run inference from pre-existing writer id)
- G31 | a run that may read and do less than its agent | the writer's run reads the sources of sealed cases itself | sentence 2 (the sources of a sealed case, outside this pack's read verb): ANSWERED for writer-capable bound runs and their descendants by the Gate-private `case_sources` negative set at `NarrowedView` across `experiment` and actual source holders (`pack-agent-dispatch --test runs -- writer::sealed_sources_are_absent`)
- G149 | a revision of the goal record that a pack can pin and hear | the job cannot close a campaign whose goal changed | the job's "close a campaign whose goal is met or changed"; and the goal's own axes and preferences (the campaign pins the version of the goal's ROW and the axes its caller names)
- G10 | the pack's own one-way act asks a person each time until a mode row exists | measured: one ask for each exposure and each unstated run | none (proved as it stands today)
- MW-1 | a paid request answered inside the act | a model that scores is a paid call | sentences 6 and 7 (second half)
- G56 | child lines with caps of their own | a share of the line for each goal | sentence 6
- G9 | a typed decision a pack can call (`checkin.decide`) | the typed question is a host trait, not a verb | sentence 9 (the typed judgment between the goal's preferences and the ask)
- G2 | the body is called with what it heard | the job runs on its period only | none
- G188 | a mark written once before a nested call | two acts and the row stand in | none
- EXPLOOP-ROUTE-G6 (known as G6) | the Gate binds and checks the route a call that leaves would take (`Route::check_all` at the model verb) | a sealed case reaches the model's filler unchecked | sentence 7 (second half): with the route closed no case leaves; pinned as today's by `model_seat::pinned_today_owed_to_the_core_g6_...`
