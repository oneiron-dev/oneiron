# pack-offer: notes

- Lines of Rust: 68 of code (`src/lib.rs` 37, `src/declaration.rs` 31), 400 of tests (`src/tests.rs` 21,
  `tests/offer/` 379, of which 215 are the stand-in of the pack `skills`). Old code it stands for: none (brief
  section 3: the old tree has no file for pricing, tiers, trials or paywalls of an owner's product).
- `cargo check -p pack-offer` after a one-line edit: 0.20 to 0.23 s; `cargo test -p pack-offer`: 2.3 to 6.5 s
  (9 tests); `tools/crate_seconds.sh pack-offer`, three runs on the builders' machine while other builds ran.
- Words and skills with no body (`BodyForm::None`): a declaration, `PACK.md` and five skill files.

## What it declares
Name `offer`, version 0.1.0, no body. Its files, each pinned by the core with the hash of its bytes: `PACK.md` and
`skills/<name>/SKILL.md` for `offer-price-and-tiers`, `offer-guarantees-and-trials`, `offer-paywall`,
`offer-positioning`, `offer-brief-section` (brief section 2, `CHOICE[OFFER-2]`). No kind, verb, Setting, job, hook,
heard kind, port, Grant, role preset, word or outside request. The skill files have the form the pack `skills`
publishes: `name`, `description`, `version`, `allowed-tools` as a JSON array on one line, then the text. A skill
says what to do and when to stop and ask the owner; it writes words only and names the verbs it uses
(`notes.note.find`, `notes.note.list`, `notes.note.put`).

## The gate (brief section 6)

| Sentence | State | Test or need |
| --- | --- | --- |
| 1. installs with no body; files in the catalogue pinned by hash; no row, no verb, nothing armed | PASSED | `the_pack_installs_with_no_body_writes_no_row_declares_no_verb_and_arms_nothing`, `its_declared_files_are_in_the_catalogue_pinned_by_their_hashes`, `an_install_asks_no_power` |
| 2. skills found by the find of `skills`; gone after a remove; notes made with them stay | PART | `each_skill_file_has_the_form_skills_publishes` (read by a stand-in of `skills` in `tests/offer/skills_stand_in.rs`); the find and its change after a remove: NOT PASSED, G14 |
| 3. an agent writes a note of the kind `brief` naming a price, a tier, a trial; `crm` and `ads` name it | NOT PASSED | the pack `notes` has no kind `brief` (lead line OFFER-N1); `crm` and `ads` have not landed; G30 for the agent |
| 4. after a close, a reopen and a tick the brief reads back unchanged; nothing of this pack ran | PART | `after_a_close_a_reopen_and_a_tick_the_brief_reads_back_unchanged_and_nothing_of_this_pack_ran`, on a note of the kind `notes.note` |
| 5. a member with no power reads no brief; an erase removes it through `notes`; this pack holds no row | PART | `once_removed_this_pack_holds_no_row_that_remains`; the member's read and the erase of the brief wait for `notes`' kind `brief` (OFFER-N1) |
| 6. no payment set up, changed or taken; no secret leaves; nothing deleted | PASSED | `no_payment_is_set_up_changed_or_taken_by_this_pack_and_it_deletes_nothing` |

The stand-in of `skills` reads a `SKILL.md` as the names file of `skills` says (part 1, "The file": the first and
closing `---`, one `key: value` per line, a key named twice or not listed refused, `metadata:` refused by name, the
bounds of each key, the scalar's three forms and its refused characters, a list as a JSON array or split at spaces
and commas outside parentheses, the ceilings of 1 MiB, 64 KiB and 4,096 lines). It answers `Saved` in the names
file's form; it holds no fit step, no admit, no find and no archive (its save names no undo). The test first shows
it refusing a file with a key named twice.

## The four every pack owes
- Installed with no step by hand: the core's install verb and one tick (sentence 1).
- Close, reopen and tick: sentence 4, on a note of `notes`.
- A reader who must not see: the pack holds no row to show; the brief's reader is `notes`' (sentence 5, not done).
- An erase reaches everything: the pack writes no row; after a remove the scan of every stored row finds none
  under its name.

## What stays after an erase or a remove
Nothing of this pack. The core's catalogue row keeps the pack's declaration while rows of its kinds may remain
(the core's rule); it holds the files' paths and hashes, no content of a brief.

## Not done, and why
- The skills do not reach `skills` yet. The names file of `skills` gives a road until G14: a body of the pack hands
  the bytes to `skills.save` in a nested call. This pack's brief declares no body and no verb; adding a set-up verb
  is a choice the brief does not make. The smaller choice is kept: G14 is the road.
- Sentence 3 and the brief's half of sentences 4 and 5: the kind `brief` of `notes` is not built.
- `ads` and `crm` naming the brief: neither pack has landed.

## The names others lean on
None of its crate. `ads` and `crm` read the brief, a note of `notes` written with `notes.note.put` at the project's
place, with a section headed "Offer"; they read it through `notes`' read verbs.
