# pack-companion-care (`care`): notes of the first build

- SMALL CODE: 132 lines of Rust, tests apart (`src/lib.rs` 71, `src/declaration.rs` 61), against 1,163 old lines
  this pack stands for (the brief's REWRITE rows), and 754 old lines dropped. Tests: 265 lines.
- GOOD FOR CI: `cargo check -p pack-companion-care` after a one-line edit 0.20 / 0.28 / 0.29 s; its tests 3.2 / 3.2 /
  12.7 s (build and run; the third on a loaded machine, load about 50) (`tools/crate_seconds.sh`, three runs, on the
  builders' machine). 7 tests, one test binary (`tests/companion_care/main.rs`). 397 lines in the crate.
- UNTANGLED: the crate names `core-pack-api` alone; `tools/check_order.py` 0 faults.

## What it is
A pack of words and data with NO body (`BodyForm::None`): one kind, `care.profile`, an entity of Memory's whose
document is the long reading, and six keys. No verb, job, hook, port, outside request, Grant asked, role preset,
word or file. The Dreamer makes the profile (its night recipe writes the kind through the core's Memory verbs) and
reads the keys; the recipe's text and the old ranking weights (connectivity 0.40, affect 0.25, recency 0.20, entropy
0.15, half-life 30 days, from old `crates/oneiron/src/context_pack/profile_sources.rs`) are `dreamer`'s.

## The gate (the brief's section 6), sentence by sentence
| # | sentence | result | test or need |
|---|---|---|---|
| 1 | installed with no body; kind and six keys in force; no verb, job or hook of `care` | PASSED | `the_pack_is_installed_with_no_body_its_kind_and_six_keys_are_in_force_and_no_verb_job_or_hook_of_care_exists` |
| 2 | with the key on, the Dreamer's act writes one profile naming its claims; long reading the document, two short readings fields of the same row | NOT PASSED | CORE-WRITES-PACK-ROWS and the Dreamer in the vault. Prototype only: `prototype_of_a_profile_put_and_its_reading_written_in_the_cores_two_memory_verbs` (two acts of the Owner, not one batch of the Dreamer's) |
| 3 | a reader the person gave no power reads no profile, the Owner included; a reader with the power who may not read a source reads nothing | NOT PASSED | G82 (and the Dreamer). Today Memory's read gives the profile to whoever reads its place: the Owner read it in the prototype |
| 4 | the person switches the key off: the profile stays and is not made again; another member cannot switch it | PART: the key's part PASSED; "is not made again" NOT PASSED | `the_person_switches_care_profile_on_at_their_own_place_and_another_member_cannot_nor_the_owner`; the rest: G82 and the Dreamer |
| 5 | after a close and a reopen a tick owes nothing and the profile reads as before; a replay writes the same revision | PART: the pack's own part PASSED; the replay NOT PASSED | `after_a_close_and_a_reopen_a_tick_owes_nothing_of_this_pack_and_every_key_reads_as_before`; the replay: CORE-WRITES-PACK-ROWS and the Dreamer |
| 6 | an erase of a source seals the profile; an erase of the person removes it | NOT PASSED | CORE-WRITES-PACK-ROWS and the Dreamer |
| 7 | no verb and no outside request: none of the four | PASSED | `the_pack_declares_no_verb_and_no_outside_request_and_reaches_none_of_the_four` |

Also proved: CARE-Q1 reading C, `the_owner_sets_his_own_profile_on_once_after_the_install_and_it_is_on_for_him_alone`.
The set-up of the person tests: the Owner gives two members `setting.set` and `memory.read` with the core's own verb
(`Vault::give`), as the core's own proof of G194 does; the member role alone does not give `setting.set` (G82).

The four every pack owes: (1) installed and used with no step by hand: sentence 1; (2) close, reopen, tick: sentence
5; (3) a second reader who must not see: a second member reads the default, never the first's value (sentence 4);
for the profile itself NOT PASSED (G82); (4) an erase reaches everything: the pack has no body and no row of its own;
the prototype shows the Owner's erase of a profile leaves none of its words (fields and document) in any table.

## The old lines
| piece | mark | old lines | here |
|---|---|---|---|
| the declaration: the profile's shape and its keys | REWRITE | `dreamer_consolidation/psych_profile_step.rs` 277; `psych_profile/` 1,020 | `src/lib.rs`, `src/declaration.rs`: 132 |
| which claims a reading starts from | REWRITE | `context_pack/profile_sources.rs` 340 | 0: the recipe's text, `dreamer`'s |
| its sentences in a real vault | REWRITE | none | `tests/companion_care/main.rs` 249 |
| the enqueue and bound run of a profile job | DROP | `dreamer_runner/maintenance/psych_profile.rs` 314; `dreamer_runner/attempt_binding/psych_profile_steps.rs` 232 | 0 |
| the unwired section of the context pack | DROP | `context_pack/psych_mirror.rs` 208 | 0 |

Cases of the old files and where they went: the three token caps 60, 200, 1,200 (`psych_profile_step.rs`) and the
day (`PSYCH_PROFILE_REGENERATE_SECS = 86_400`, `maintenance/psych_profile.rs`) are the keys' defaults. The checks of
the reply (three readings, none empty, compact shorter than text, a reading over its size refused whole and never
cut) and the per-reading confidence in [0, 1] are the writer's: `dreamer` checks them before its write; this pack has
no code to hold them. `sureness` is stored in thousandths (0..=1000): no fraction.

## The keys
All NORMAL (ruling (a)). `care.profile.on`: Bool, off, at the person's place ALONE, rule `NotComparable` (the
narrowest row decides). Under an order (`FalseIsStricter`), the vault's off would meet a person's on and keep it off
for everyone (`core_setting::value_in_force`: every row below the vault meets the vault's); at the vault, an Owner's
on would switch every person on before they said yes. The test proves a set at the vault is refused
(`setting.place_not_admitted`). `care.profile.every`: Int, milliseconds, one day (the brief wrote Text "one day"; a
cadence is a whole number of ms like every other). `dense_at` 50, `size.compact` 60, `size.text` 200,
`size.narrative` 1,200.

## What stays after an erase
Nothing of this pack: it keeps no row of its own. A profile is Memory's entity; its lineage and archive mark go with
it (`erased_with`), and it `goes_with` `people.person`.

## What is NOT done, and why
- CARE-Q1 (`// CHOICE[CARE-Q1]`): the Owner's "on" is not in the declaration (one default per key, no place). The
  Owner sets it once at his own person's place after the install (proved). Offering it once to every other person is
  a word of the companion's, not a key: not built.
- `// CHOICE[care-sealed]`: the pack decides nothing about who opens a sealed profile; no reader rule of its own.
- `goes_with people.person`: an entity's key is Memory's id of (kind, origin) and hangs on no person's key, so the
  profile goes with its person only when its lineage names that person. Whether the Dreamer's write may name it is
  for CORE-WRITES-PACK-ROWS (sentence 6).
- The DROP rows' invariants (one profile per person in the period; a profile whose claims all went is withdrawn and
  not written again; a stale profile is shown stale with its reason) are `dreamer`'s write and Memory's read; no test
  here can reach them before the Dreamer is in the vault.
- No `PACK.md`: the brief declares no file; the recipe text is `dreamer`'s.

## Names others lean on
`dreamer` writes `care.profile` and reads the six keys: the kind (table `memory.entity`, an entity with a text
document), its field names (`pack_companion_care::fields`: person, facet, world, compact, text, scores, sureness,
state, stale_reason; states fresh and stale) and the keys (`pack_companion_care::keys`).
