# pack-storage-tiers: notes of the first build

Objective 52 (a vault of a million turns), the FIRST HALF of `a-program-names-the-tier-of-a-thing`: who names the
tier. The tier is NAMED and a stand-in mover is TOLD; nothing moves. The second half (the move: packing before the
seal, copies, the merge, the erase through pieces) stacks on this one.

## The row, sentence by sentence
| # | ROW.md says | state | test |
|---|-------------|-------|------|
| 1 | one new pack: one kind (a pin), `storage.pin.put`, `storage.pin.drop`, `storage.pins`, `storage.where`, ONE dry verb `storage.preview`; Settings `storage.tiers`, `storage.cool_after_days` (90), `storage.smallest_bytes` (4 KiB; a pin on one thing goes below it), `storage.early_share`; no approval, no review | built, and ONE Setting more: `storage.policy` (see "Open names") | every test of `tests/who_names_the_tier.rs` |
| 2 | the policy is JavaScript kept as data, run through `codemode.view` as the board asks it; handed each thing and each place's size and fill; the shipped `by_last_use.js`; a policy that fails or never ends names nothing | built | `the_shipped_policy_names_cool_for_large_and_long_things_unused_past_cool_after_days`, `the_policy_is_handed_each_places_size_and_fill_and_runs_early_near_the_end`, `a_full_place_lets_go_of_caches_first_and_stops_before_the_word_index`, `a_policy_that_fails_or_never_ends_names_nothing_and_the_mover_is_told_nothing`, and at a home `the_shipped_policy_runs_through_code_mode_and_names_the_tier_at_a_home` |
| 3 | a pin on a thing or a category, a tier or "at least" or "never" one; it wins over the policy, the narrower over the wider; what must be quick ships as pins | built; "first keys" ships no pin (see "Open names") | `a_pin_wins_over_the_policy_and_the_narrower_pin_over_the_wider`, `with_every_shipped_pin_taken_out_no_answer_changes` |
| 4 | last use held in memory, written in batches; a pass over the whole vault, the mover and a check do not count | built in the core (`core_gate::tier_of::LastUse`); nothing feeds it yet (see "Not done") | `last_use_is_written_in_batches_and_a_walk_does_not_count` |
| 5 | the core offers `store.tier_of` from its Store notion and asks it; told a list of pairs a thing; knows no pack and no tier; nobody answers: nothing moves | built (`core/core-pack-api/src/tier_of.rs`, `core/core-gate/src/tier_of.rs`, the Store's part in `tables.rs`) | every test through `Vault::ask_tier_of` and the stand-in mover `proofs_host::tier_of::Recorder` |
| 6 | `storage.where` asks no second copy of a file whose header says "made from rows" | built (`Tiers::pairs`, and the core tells no memory-alone pair of any other thing) | `where_asks_no_second_copy_of_a_file_made_from_rows` |

## Choices, each said once
- CHOICE[STORAGE-1] `storage.early_share` defaults to 80 (percent): a place is near its end once its fill reaches
  four fifths of its size; the policy then lets go until the fill is under the share again.
- The tiers are one Setting, a list readiest first of `{"name", "pairs"}`; a pair is
  `{"codec": "none"|"zstd", "level", "piece_bytes", "one_unit", "place": "memory"|"folder"}`. A value that does not
  read leaves the shipped tiers in force. The core is told pairs only: a thing's tier is the readiest whose pairs are
  the ones it is kept at (`Tiers::at`); a thing at none (a name taken out, a list changed) is at no tier and goes back
  to warm. A tier with no copy in the folder is kept over warm's copy there (`hot`): nothing is in memory alone. A
  thing made from rows is kept at its tier's first pair alone, and may be in memory alone.
- A pin: one a subject (`PinOn`: a thing, a project, a World, a kind and the kinds under its name); narrowest first
  a thing, a project, a World, a kind (the longer name the narrower). "At least" a tier: the readier of it and the
  policy's; "never" a tier: the one beside it, readier where there is one. A pin naming a tier the Setting no longer
  holds stands for warm; "never" such a tier says nothing. `storage.pin.put` refuses a tier the Setting does not
  hold (`storage.no_such_tier`). Below `storage.smallest_bytes` neither the policy nor a pin on a category reaches
  a thing; a pin on that one thing does.
- A shipped pin is a pin as any other: `storage.pins` shows it, `storage.pin.drop` takes it out (a row with no rule
  on its subject), `storage.pin.put` on its subject replaces it. A pin row stands at the call's place; the core's ask
  (the pack's own act) reads every row, a person's read and a dry run those of the call's place.
- The policy is handed JSON (`policy::Input`) and answers `[[n, tier], ...]` by `finish`. The pack calls
  `codemode.view` with `CoreCalls::call_verb`, the forms spelled as the board spells them
  (`packs/pack-context-board/src/body/view/sources.rs`, `program`): `read_as_viewer`, the board's door (`sources.rs:46`),
  runs only in an act that runs a caller's program (`core/core-gate/src/call/nested/view_read.rs:68`, `program_caller`;
  `core/core-gate/src/call/nested.rs:365`), and the core's ask is the pack's own act with nobody on its way (see
  "Open names"). The pack's Grant asks for `codemode.view`. A policy that is refused, fails,
  is stopped by its fuel, never calls `finish` or answers what does not read names nothing: `storage.where` is
  refused `storage.policy_failed` (the core tells its mover nothing) and `storage.preview` says `failed`.
- The bytes a move frees at a place are the thing's bytes not packed, for each place a copy leaves; a copy packed
  again where it stands frees what only its packing will tell (the second half), and is not counted.
- The shipped policy counts what it lets go of at its bytes not packed, in memory and in the folder alike, and does
  not count what its first rule sends cool. The word index is `memory.index.words.*` and `memory.index.row`.
- The core's ask is a new origin, `Origin::Asked { pack, line }` (`core/core-gate-read/src/types.rs`, the lead's file
  by its header; rows have added origins there before): the pack's own act under its own Grant, admitted only at the
  entry that fills the line (`call.rs`, `callers_admit_at`), never held (a read), proved as the pack
  (`judge.rs`, `prove_actor`). `core_gate::tier_of::ask` finds the one entry in force that fills
  `store.tier_of store.tier_of.page`; none or two: nobody is asked, nothing moves.

## Open names (the row leaves them open; asked of the lead, and the row is paused on them)
- PAUSE[codemode-view], ROW.md's own pause case: ROW.md:17 has the policy run through `codemode.view` as the board
  asks it, `asked(call, &CODEMODE_VIEW, ...)`, which is `read_as_viewer`
  (`packs/pack-context-board/src/body/view/sources.rs:46`). `core/core-gate/src/call/nested/view_read.rs:68` refuses
  that read (`gate.not_caller_program_verb`, from `program_caller`) in an act that runs no caller's program
  (`core/core-gate/src/call/nested.rs:365`), and the core's ask of `storage.where` is one. Built with `call_verb` on
  the same verb and the same forms until the lead says which.
- NAMES[storage-policy]: where the Owner's own policy is kept. ROW.md gives four Settings and one kind, and says the
  Owner's own policy "may go further" and that a policy that fails or never ends moves nothing (the test
  `a_policy_that_fails_or_never_ends_names_nothing_and_the_mover_is_told_nothing` asks it at the core). Built as a
  fifth Setting, `storage.policy` (text; empty: the shipped program), until the lead names it.
- NAMES[first-keys]: ROW.md's shipped pins name "first keys"; no kind of the tree is one. People's first key is a row
  of `people.key_enrolled` (`core/core-people/src/acts.rs:31`), under the shipped pin on `people` already; the Store's
  first keys of its chunks (`core/core-store/src/shared.rs:269`) are no row. No pin ships for it until it is named.

## Not done (the second half, or no feeder yet)
- The move: packing, copies, the merge, large files in pieces, the erase through pieces, a sleeping unit.
- The walk that opens the seal of every page; a tier on another disk or on the home machine.
- LastUse is the core's type and its rule; nothing in the core feeds it or writes its batches yet: the Store's reads
  of an act are the second half's, with the page the Store builds.
