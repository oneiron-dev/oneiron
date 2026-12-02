# pack-search-visibility: notes of the builder

- Lines of Rust: 51 of code (`src/lib.rs`), 333 of tests (`src/tests.rs` 16, `tests/search_visibility/` 317, of
  which 169 are the stand-in of `skills`). Old code it stands for: none (the brief, section 3).
- Seconds on the builders' machine: the check 0.19 s after a one-line edit, the tests 1.73 s (part "The numbers").
- Files: `PACK.md` and four skills, declared with `FileDecl::of` and pinned by hash with the declaration.

The pack is words and skills only (the pack brief `search-visibility`, sections 1 and 2): `BodyForm::None`, no verb,
no kind, no Setting, no job, no hook, no port, nothing heard, no Grant asked for itself, no request outside. Its design
was never written; it carries what the brief's sections 1 to 6 carry and nothing it marks as open.

## The skills (CHOICE[SV-2]: the brief's cut of the lineup's sentence)
- `audit-site-for-search`: audit one page of the owner's site for how a search engine reads it.
- `write-for-ai-answers`: draft changes to a page so that AI assistants can answer from it correctly.
- `app-store-listing`: draft or review an app-store listing; nothing is sent to a store.
- `read-search-standing`: read where the product stands today in web search.
Each is `skills/<name>/SKILL.md` in the form the pack `skills` publishes (its names file, part 1). Each says what to
do, when to stop and ask, and which verbs it uses (`web.fetch`, `web.keep`, `web.search` of `web-access`;
`notes.note.put` of `notes`). They give no power and change no Setting: `PACK.md` names the core's `grant.give`, by
which the Owner gives an agent those powers. A search engine's or a store's rule is said as a default with its
reason (ruling (b)). Findings are notes of `notes`, pages are kept pages of `web-access` (CHOICE[SV-1]).

## The gate (the brief, section 6)
| # | sentence | state | test, or the need |
|---|---|---|---|
| 1 | installs with no body; files in the catalogue pinned by hash; no row, no verb, nothing armed | PASSED | `the_pack_installs_with_no_body_its_files_pinned_by_hash_writing_no_row_declaring_no_verb_arming_nothing` (also: the install asks no power, nothing is left for the Owner to answer) |
| 2 | the skills are found by `skills`' find; gone after a removal; pages and notes stay | PART | `the_skills_have_the_form_skills_publishes_read_from_the_pinned_bytes`: each file reads by the published form, read by a STAND-IN of `skills` (not landed) through the Gate, and the hash it keeps is the hash the core pinned. The find, and the find after a removal: NOT PASSED, G14 (and `skills` has not landed) |
| 3 | an agent with the skills audits one page through `web.fetch`, `web.keep`, a note; every request on `web-access`' receipts | NOT PASSED | `web-access` has not landed; the agent reaches the skill only through `skills` (G14) |
| 4 | after a close, a reopen and a tick the kept page and the note read back unchanged; nothing of this pack ran | PART | `after_a_close_a_reopen_and_a_tick_the_pin_and_files_are_the_same_and_nothing_of_this_pack_ran`: the pin, the files, no act of a pack. The page and the note: NOT PASSED, `web-access` has not landed |
| 5 | a member with no power reads neither page nor note; an erase removes them through their own packs; this pack holds no row | PART | this pack holds no row: the scans of every stored row in tests 1 and 4. The page and the note: NOT PASSED, `web-access` has not landed |
| 6 | the losses: a search holds through `web.search`' own hold; the query and address leave only through `web-access`; this pack reaches no effect | PART | `the_declaration_has_no_body_reaches_no_effect_and_declares_its_files_only` (no effect, no request, no port, no risky ask) and test 1 (no verb listed). The hold and the guards are `web-access`' own sentences: NOT PASSED here, `web-access` has not landed |

The four every pack owes (the guide, part 6): installed with no step by hand (test 1); close, reopen and tick (test 4);
a second reader sees nothing of this pack's, because it keeps no row (tests 1 and 4); an erase has nothing of this
pack's to reach, with no body (the same scans).

## The stand-in of `skills`
`tests/search_visibility/skills_stand_in.rs`: a test pack named `skills` with one write verb, `skills.save`, in the
published forms (`SaveArgs`, `Saved`). It reads a `SKILL.md` by the published rules (the frontmatter between two
`---` lines, the listed keys only, a key named once, bare scalars without the signs of complex YAML, the bounds of
`name`, `description`, `version`, `role` and of the lists, the ceilings of 1 MiB, 64 KiB and 4,096 lines, instruction
text not empty) and refuses with `skills.file_unreadable`; it keeps one row per file, keyed by the file's hash. It has
no find, no fit step, no states (it answers `Candidate`), and refuses a `call:` block by name. When `skills` lands,
the test names that pack as a dev-dependency instead (the guide, part 9, mistake 15).

## Old lines
None: the brief found no old code for search optimisation, AI answers or store listings (section 3).

## What stays after an erase
Nothing of this pack's: it has no row. The core's catalogue row keeps the declaration (names, paths and hashes of the
files; none of the owner's content) to explain its rows after a removal, as the core keeps it for every pack.

## What is NOT done, and why
- No body hands the skill files to `skills.save` before G14. The brief declares `BodyForm::None`; a body only for
  that call would be a way round G14, and the smaller choice is none. Until G14 a person saves a skill with
  `skills.save`, handing it the file's text (that is what the stand-in's test does).
- Gate sentences 2 (second half), 3, 4, 5 and 6 as far as they need `web-access` or `skills`: those packs have not
  landed. When they do, each is a door through the base host in one vault: the agent fetches, keeps and writes a note.
- The note's half of sentences 4 and 5 with `notes` alone (landed): not written. It would prove `notes`' own promises
  (a note read back, hidden from a member with no power, erased), not this pack's; this pack's side, that it holds
  no row, is proved. It joins the door of sentence 3 when `web-access` lands.
- No standing check of where the product ranks (a job, a saved query, a watch): the brief leaves it to a design
  (section 9).

## The names others lean on
None: no verb, no kind, no port. The files are listed in the job's `NAMES.md` and in `src/lib.rs` (`FILES`).

## The numbers
On the builders' machine, shared, by `tools/crate_seconds.sh pack-search-visibility` (three check runs, the median):
`cargo check -p pack-search-visibility` after a one-line edit 0.19 s; the workspace's check after such an edit 0.41 s;
the tests 1.73 s (4 tests: the three doors run in 0.6 s); 384 lines of Rust in the crate, tests included.
`tools/test_change.py`: 1 member, 4 passed, 0 failed, 0 ignored; `check_test_names.py`: 4 new, 0 missing;
`check_order.py`: 0 faults; `lint_boundaries.py`: nothing of this pack; `check_budget.py`: ok.
