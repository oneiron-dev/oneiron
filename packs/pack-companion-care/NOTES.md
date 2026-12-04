# pack-companion-care (`care`): notes of the first build and its mend run

- SMALL CODE: 150 lines of Rust, tests apart (`src/lib.rs` 84, `src/declaration.rs` 66; the mend runs added doc lines
  only), against 1,163 old lines this pack stands for (the brief's REWRITE rows), and 754 old lines dropped. Tests:
  461 lines (`src/tests.rs` 16, `tests/companion_care/main.rs` 445).
- GOOD FOR CI: `cargo check -p pack-companion-care` after a one-line edit about 1.1 s; its tests 1.6 to 2.5 s once
  built (on the builders' machine, loaded). 9 tests in one test binary (`tests/companion_care/main.rs`), 1 unit test.
- UNTANGLED: the crate names `core-pack-api` alone; `tools/check_order.py` 0 faults.

## What it is
A pack of words and data with NO body (`BodyForm::None`): one kind, `care.profile`, an entity of Memory's whose
document is the long reading, and six keys. No verb, job, hook, port, outside request, Grant asked, role preset,
word or file. The Dreamer makes the profile (its night recipe writes the kind through the core's Memory verbs) and
reads the keys; the recipe's text and the old ranking weights (connectivity 0.40, affect 0.25, recency 0.20, entropy
0.15, half-life 30 days, from old `crates/oneiron/src/context_pack/profile_sources.rs`) are `dreamer`'s.

## The rule for the writer of a profile (proved through the base host)
The writer cites the claims about the person that it read in `written_from`, on the entity and on its document (a
derived reading, never `Source::UserStated`), at any place. Then: the erase of a cited claim leaves the profile read
by no one, the Owner included; the erase of the person takes it, at the vault's place or at a content place; a
reader not shown one of the sources reads no profile. A profile that cites no claim about the person (the `person`
field alone) outlives the person's erase. Citing the person's row (Memory's entity under the person's id) adds
nothing to the erase, and away from the vault's place it hides the profile from every reader: the writer does not
cite it. The cases that prove it, one source kind each, at the vault's place and at `home`:
`an_erase_of_the_person_takes_every_profile_citing_a_claim_about_them_at_any_place_and_leaves_the_rest`. Why, in
the core: an erase of a person's entity takes every claim about them as its parts (claims are keyed by their subject,
at any place), and under `DERIVED_ON_ERASE = ErasedWithSource` every row derived from those claims goes with them.

## The gate (the brief's section 6), sentence by sentence
The writer in every test below is the Owner through the core's Memory verbs, not the Dreamer (CORE-WRITES-PACK-ROWS).

| # | sentence | result | test or need |
|---|---|---|---|
| 1 | installed with no body; kind and six keys in force; no verb, job or hook of `care` | PASSED | `the_pack_is_installed_with_no_body_its_kind_and_six_keys_are_in_force_and_no_verb_job_or_hook_of_care_exists` |
| 2 | with the key on, the Dreamer's act writes one profile naming its claims; long reading the document, two short readings fields of the same row | NOT PASSED | CORE-WRITES-PACK-ROWS and the Dreamer in the vault. Prototype only: `prototype_of_a_profile_put_and_its_reading_written_in_the_cores_two_memory_verbs` (two acts of the Owner, not one batch of the Dreamer's) |
| 3 | a reader the person gave no power reads no profile, the Owner included; a reader with the power who may not read a source reads nothing | PART: the second half PASSED; the first half NOT PASSED | `a_member_who_holds_memory_read_at_the_place_and_is_not_shown_one_of_the_sources_reads_no_profile` (a member with `memory.read` by name or by role reads neither the row nor the document of a profile with a source elsewhere; a person without the power: `grant.missing_power`); the first half: G82 (the Owner and a member by role read a profile whose sources they are shown) |
| 4 | the person switches the key off: the profile stays and is not made again; another member cannot switch it | PART: the refusal half PASSED; "the person switches" and "is not made again" NOT PASSED | `with_setting_set_given_by_the_owner_the_persons_value_lands_at_their_own_place_and_another_member_and_the_owner_are_refused` (another member and the Owner are refused at the person's place); "the person switches": G82 (passes only after the Owner gives `setting.set` over the vault and writes "reversible work never asks"); "not made again": G82 and the Dreamer |
| 5 | after a close and a reopen a tick owes nothing and the profile reads as before; a replay writes the same revision | PART: "a tick owes nothing" and "the profile reads as before" PASSED (a profile written through the core's Memory verbs: its row and its document read equal after the reopen and the tick); the replay NOT PASSED | `after_a_close_and_a_reopen_a_tick_owes_nothing_of_this_pack_and_every_key_and_the_profile_read_as_before`; the replay: CORE-WRITES-PACK-ROWS and the Dreamer |
| 6 | an erase of a source seals the profile; an erase of the person removes it | PART: both halves PASSED for a profile written through the core's Memory verbs as the writer owes it (the person half: a profile citing only claims about the person, at the vault's place and at a content place, goes); "the Dreamer writes it" NOT PASSED | `an_erase_of_a_claim_a_profile_was_written_from_leaves_the_profile_read_by_no_one_the_owner_included`; `an_erase_of_the_person_takes_every_profile_citing_a_claim_about_them_at_any_place_and_leaves_the_rest`; the Dreamer as the writer: CORE-WRITES-PACK-ROWS |
| 7 | no verb and no outside request: none of the four; the words of a profile's sources go to a model only by the Dreamer's model call, whose route and hold are that verb's | PART: the pack's part PASSED (no verb, no request, no Grant held); the last clause waits on the Dreamer (its model call), proved by nothing here | `the_pack_declares_no_verb_and_no_outside_request_and_its_install_leaves_it_holding_no_grant` (after the install no row of `grant.grant` is held by the pack); the last clause: the Dreamer |

Also proved: CARE-Q1 reading C, `the_owner_sets_his_own_profile_on_once_after_the_install_and_it_is_on_for_him_alone`
(the Owner's own set leans on no give; the member is given `memory.read` alone, to read their own value).
The set-up of the row-4 test is a stand-in for G82, named in its first doc line: the Owner gives two members
`setting.set` and `memory.read` over the vault with the core's own verb (`Vault::give`) and writes "reversible work
never asks", as the core's own proof of G194 does; the member role alone does not give `setting.set`.

The four every pack owes: (1) installed and used with no step by hand: sentence 1; (2) close, reopen, tick: sentence
5; (3) a second reader who must not see: a second member reads the default, never the first's value (sentence 4);
a reader not shown a source reads no profile (sentence 3, second half); a reader of the place reads every other
profile: NOT PASSED (G82); (4) an erase reaches everything: the erase of a profile, of a cited claim, and of the
person each leave no word of the profile in any stored row (the scan of the guide's part 6); before each erase the
test asserts where the words of all three readings sit (the two short ones in `memory.entity`, the long one in
`memory.document`), so the scan is not blind.

## The old lines
| piece | mark | old lines | here |
|---|---|---|---|
| the declaration: the profile's shape and its keys | REWRITE | `dreamer_consolidation/psych_profile_step.rs` 277; `psych_profile/` 1,020 | `src/lib.rs`, `src/declaration.rs`: 144 |
| which claims a reading starts from | REWRITE | `context_pack/profile_sources.rs` 340 | 0: the recipe's text, `dreamer`'s |
| its sentences in a real vault | REWRITE | none | `tests/companion_care/main.rs` 417 |
| the enqueue and bound run of a profile job | DROP | `dreamer_runner/maintenance/psych_profile.rs` 314; `dreamer_runner/attempt_binding/psych_profile_steps.rs` 232 | 0 |
| the unwired section of the context pack | DROP | `context_pack/psych_mirror.rs` 208 | 0 |

Cases of the old files and where they went: the three token caps 60, 200, 1,200 (`psych_profile_step.rs`:38-42) and
the day (`PSYCH_PROFILE_REGENERATE_SECS = 86_400`, `maintenance/psych_profile.rs`) are the keys' defaults.
`sureness` is stored in thousandths (0..=1000): no fraction.

## What the writer of a profile owes (`dreamer`; no body here, nothing built)
The old reply checks, old `crates/oneiron/src/dreamer_consolidation/psych_profile_step.rs`, before every write:
- each of the three readings non-empty (:131-133, "the profile reply's {name} tier is empty");
- each at or under its size, counted with the context pack's tokenizer; a reading over its size is refused whole,
  never cut (:134-139; the sizes are `care.profile.size.compact`, `.text`, `.narrative`);
- the compact reading strictly shorter than the text one (:142-147, `counts[0] >= counts[1]` refused). The keys add no
  bound across keys: `size.compact` may be set at or above `size.text`, and then no reply passes this check.
- the per-reading confidence in [0, 1]; and the rule for the writer above.
- the model call's input: the old code ranked at most 500 claims into one profile prompt
  (`PSYCH_PROFILE_CANDIDATE_LIMIT = 500`, old `crates/oneiron/src/psych_profile/sources.rs` lines 28 and 177). The
  brief drops the cap on what a reading CITES (`care.profile.dense_at` is no cap), so the Dreamer's model call needs a
  bound on its input that is a key of the Dreamer's, with today's number 500; this pack declares none (it has no
  call).

## The keys
All NORMAL (ruling (a)). `care.profile.on`: Bool, off, at the person's place ALONE, rule `NotComparable` (the
narrowest row decides). Under an order (`FalseIsStricter`), the vault's off would meet a person's on and keep it off
for everyone (`core_setting::value_in_force`: every row below the vault meets the vault's); at the vault, an Owner's
on would switch every person on before they said yes. The test proves a set at the vault is refused
(`setting.place_not_admitted`). `care.profile.every`: Int, milliseconds, one day (the lead's ruling: the brief's
Text is older than the rule that a value is a whole number; `dreamer` reads an Int). `dense_at` 50, `size.compact`
60, `size.text` 200, `size.narrative` 1,200. The five Int keys: a reader treats a value at or below 0 as the default.
`KeyDecl` carries no lower bound a pack can declare (`supplied_rule` names a rule the key's owning core notion
supplies; a pack with no body supplies none), so the bound stays in words.

## What stays after an erase
Nothing of this pack: it keeps no row of its own. A profile is Memory's entity; its lineage and archive mark go with
it (`erased_with`). It goes with its person's erase when its writer cited a claim about the person (proved at the
vault's place and at a content place); a profile that names the person in its `person` field alone outlives the
erase (proved in the same test). The `goes_with people.person` line acts on a DELETE of the person's row alone (it
takes a profile written from that row; by reading `core-memory` `lineage.rs`, `declared_with`); an erase takes the
profile by lineage, not by that line.

## What is NOT done, and why
- NO READER RULE ON THE KIND (CARE-NO-WRITER-BEFORE-G82): an Entity takes no reader rule today (only a table does).
  Until G82, whoever holds `memory.read` at a profile's place reads it, the Owner included, and a member's role at
  the place carries that read. No writer of `care.profile` is switched on before G82. Citing the sources narrows
  nothing for the Owner or for a member by role who is shown them: both read the profile whose every source they
  are shown (proved: `a_member_who_holds_memory_read_at_the_place_and_is_not_shown_one_of_the_sources_reads_no_profile`).
- CARE-Q1 (`// CHOICE[CARE-Q1]`): the Owner's "on" is not in the declaration (one default per key, no place). The
  Owner sets it once at his own person's place after the install (proved). Offering it once to every other person is
  a word of the companion's, not a key: not built.
- `// CHOICE[care-sealed]`: the pack decides nothing about who opens a sealed profile; no reader rule of its own.
- The DROP rows' invariants (one profile per person in the period; a profile whose claims all went is withdrawn and
  not written again; a stale profile is shown stale with its reason) are `dreamer`'s write and Memory's read; no test
  here can reach them before the Dreamer is in the vault.
- No `PACK.md`: the brief declares no file; the recipe text is `dreamer`'s.

## Names others lean on
`dreamer` writes `care.profile` and reads the six keys: the kind (table `memory.entity`, an entity with a text
document), its field names (`pack_companion_care::fields`: person, facet, world, compact, text, scores, sureness,
state, stale_reason; states fresh and stale), the keys (`pack_companion_care::keys`), the rule for the writer and
what the writer owes (above).
