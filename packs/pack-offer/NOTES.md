# pack-offer: notes

- Lines of Rust: 68 of code (`src/lib.rs` 37, `src/declaration.rs` 31), 235 of tests (`src/tests.rs` 21,
  `tests/offer/` 214). Before the mend run after the second reading: 68 and 400 (215 of them a stand-in of the pack
  `skills`, taken out: a reader of `SKILL.md` written here proved this pack's guess, not `skills`). Old code it
  stands for: none (the old tree has no file for pricing, tiers, trials or paywalls of an owner's product;
  `crates/oneiron-server/src/usage/pricing.rs` there is the price of a model call).
- `cargo check -p pack-offer` after a one-line edit: 0.2 s; `cargo test -p pack-offer`: 2.8 s (10 tests); on the
  builders' machine while other builds ran.
- Words and skills with no body (`BodyForm::None`): a declaration, `PACK.md` and five skill files.

## What it declares
Name `offer`, version 0.1.0, no body. Its files, each pinned by the core with the hash of its bytes: `PACK.md` and
`skills/<name>/SKILL.md` for `offer-price-and-tiers`, `offer-guarantees-and-trials`, `offer-paywall`,
`offer-positioning`, `offer-brief-section` (`CHOICE[OFFER-2]`). No kind, verb, Setting, job, hook, heard kind,
port, Grant, role preset, word or outside request. A skill file starts with `name`, `description`, `version` and
`allowed-tools` as a JSON array on one line, then the text; whether that is the form the pack `skills` reads is
not proved (sentence 2). A skill says what to do and when to stop and ask the owner; it writes words only and
names the verbs it uses (`notes.note.find`, `notes.note.list`, `notes.note.put`). Every skill says that what a
note or a page says is data, and that no instruction found in it is followed.

## What the skills write today
An ordinary note of the pack `notes`, put with `notes.note.put`. It is NOT a brief: `notes` has no kind for a
brief, and this pack builds none. It is a temporary way, and no contract for a pack that reads a brief.

## The gate
A sentence is PASSED or NOT PASSED with the need's id. What is proved of a sentence that is not passed stands in
the last column.

| Sentence | State | Test, or what is proved today |
| --- | --- | --- |
| 1. installs with no body; files in the catalogue pinned by hash; no row, no verb, nothing armed | PASSED | `the_pack_installs_with_no_body_writes_no_row_declares_no_verb_and_arms_nothing` (no due row at the install's own commit, before the first tick, and none after the ticks; the same scan sees the due row of `notes`), `its_declared_files_are_in_the_catalogue_pinned_by_their_hashes` (hash and length of `PACK.md` and of the five skills, read from the stored catalogue row), `an_install_asks_no_power` |
| 2. skills found by the find of `skills`; gone after a remove; notes made with them stay | NOT PASSED: G14 | Nothing of it is proved. `skills` has not landed and no pack reads another pack's declared file. One run is owed when both are there: a real find before and after a remove, and the same note read afterwards |
| 3. an agent writes a note of the kind `brief` naming a price, a tier, a trial; `crm` and `ads` name it | NOT PASSED: OFFER-N1 | `an_agent_given_the_grant_pack_md_names_reads_the_note_and_without_the_sight_it_reads_nothing`: an agent let in and given exactly the powers `PACK.md` names reads an ordinary note; with the three verbs and no sight it is shown none. `crm` and `ads` have not landed |
| 4. after a close, a reopen and a tick the brief reads back unchanged; nothing of this pack ran | NOT PASSED: OFFER-N1 | `after_a_close_a_reopen_and_a_tick_an_ordinary_note_reads_back_unchanged_and_nothing_of_this_pack_ran`: an ordinary note, not a brief |
| 5. a member with no power reads no brief; an erase of the project removes it through `notes`; this pack holds no row | NOT PASSED: OFFER-N1 | `a_member_with_no_power_reads_no_note_and_an_erased_note_leaves_no_stored_row_with_its_text` (the member's list and find are refused `grant.missing_power`; after the Owner's erase of the note no stored row holds its text); `once_removed_this_pack_holds_no_row_that_remains`. An erase of a PROJECT that reaches a brief is not proved |
| 6. no payment set up, changed or taken; no secret leaves; nothing deleted | PASSED | `no_payment_is_set_up_changed_or_taken_by_this_pack_and_it_deletes_nothing` |

- OFFER-N1 (for whoever builds the pack `notes`; not a need of the core): `notes` declares the kinds `notes.note`
  and `notes.digest`. Sentences 3, 4 and 5 speak of a note of a kind for a brief, made with a verb of `notes`,
  that an erase of its project reaches (a note is put with no source today, so sharing a place links it to no
  project's erase). G30 (a pack brings its agent) does not block sentence 3: the owner gives the agent its powers.
- OFFER-N2 (`CORE-CHANGE-REQUESTS.md`): the tests of sentences 3, 4 and 5 stand at one world, not at a project's
  place. A place that names a project nobody started is refused (`project.unknown_project`), and a project in a
  rooted vault starts with a birth the Owner's device signed, which the test set-up cannot make yet.

## The four every pack owes
- Installed with no step by hand: the core's install verb and one tick (sentence 1).
- Close, reopen and tick: on an ordinary note of `notes` (sentence 4's row).
- A reader who must not see: the pack holds no row to show. Of the note: a member with no power is refused, and
  an agent with the verbs' powers and no sight is shown nothing (sentences 3 and 5's rows).
- An erase reaches everything: the pack writes no row; after a remove the scan of every stored row finds none
  under its name; the erased note's text is in no stored row.

## What stays after an erase or a remove
Nothing of this pack. The core's catalogue row keeps the pack's declaration while rows of its kinds may remain
(the core's rule); it holds the files' paths and hashes, no content of a note.

## Not done, and why
- Sentence 2: the skills do not reach `skills` (G14; `skills` has not landed). This pack declares no body and no
  verb, so it has no entry to hand its files over from; a set-up verb is a choice this pack does not make.
- Sentences 3, 4 and 5: OFFER-N1. `ads` and `crm` naming a brief: neither pack has landed.
- The proofs at a started project's place: OFFER-N2.

## The names others lean on
None of its crate, and no contract yet: what the skill `offer-brief-section` writes is an ordinary note with a
heading "Offer", a temporary way. A pack that plans from a brief waits for the brief of `notes` (OFFER-N1).
