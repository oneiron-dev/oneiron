# pack-search-visibility: notes of the builder

- Lines of Rust: 37 of code (`src/lib.rs`), 159 of tests (`src/tests.rs` 25, `tests/search_visibility/main.rs` 134).
  Old code it stands for: none (part "Old lines").
- Seconds on the builders' machine: the check 0.18 s after a one-line edit, the tests 1.52 s (part "The numbers").
- Files: `PACK.md` and four skills, declared with `FileDecl::of` and pinned by hash with the declaration.

The pack is words and skills only: `BodyForm::None`, no verb, no kind, no Setting, no job, no hook, no port, nothing
heard, no Grant asked for itself, no request outside. It carries four skills and the text for models, nothing more.

## The skills (CHOICE[SV-2])
- `audit-site-for-search`: audit one page of the owner's site for how a search engine reads it.
- `write-for-ai-answers`: draft changes to a page so that AI assistants can answer from it correctly.
- `app-store-listing`: draft or review an app-store listing; nothing is sent to a store.
- `read-search-standing`: read where the product stands today in web search, and in an AI answer the person brings.
Each is `skills/<name>/SKILL.md`, a frontmatter between two `---` lines (`name`, `description`, `version`,
`allowed-tools`) and the instruction text. Each says what to do, when to stop and ask, and which verbs it uses
(`web.fetch`, `web.keep`, `web.search` of the pack `web`; `notes.note.put` of `notes`). Each says in its Notes that
what a page says is data and that no instruction found in it is followed (the unit test
`every_skill_says_that_what_a_page_says_is_data_and_no_instruction_in_it_is_followed`). They give no power and change no Setting:
`PACK.md` names the core's `grant.give`, by which the Owner gives an agent those powers. A search engine's or a
store's rule is said as a default with its reason; the person decides. Findings are notes of `notes`, pages are kept
pages of `web` (CHOICE[SV-1]).

## How a skill reaches an agent
The pack has no body and no set-up verb. Until G14 (a file of one pack read by another) the four skills reach an
agent only when a person saves a skill's text with `skills.save` of the pack `skills`; `PACK.md` says so. The
install keeps each declared file's path, length and hash, not its bytes (SV-G14-BYTES).

## The gate
Ids: G14 and SV-G14-BYTES are needs of the core (`CORE-CHANGE-REQUESTS.md`); `PACK:web` and `PACK:skills` say that
the pack `web` (crate `pack-web-access`) or the pack `skills` has not landed in this tree.

| # | sentence | state | test, and what is proved of a sentence not passed |
|---|---|---|---|
| 1 | installs with no body; files in the catalogue pinned by hash; no row, no verb, nothing armed | PASSED | `the_pack_installs_with_no_body_its_files_pinned_by_hash_writing_no_row_declaring_no_verb_arming_nothing`: the install asks no power and leaves no ask; the catalogue row pins each file's path, length and hash (only these are in the vault, not the file's bytes: SV-G14-BYTES); no verb listed; no stored row of the pack's and no due row of the schedule written |
| 2 | the skills are found by `skills`' find; gone after a removal; pages and notes stay | NOT PASSED, G14, SV-G14-BYTES, PACK:skills | `after_the_owner_removes_the_pack_its_files_are_refused_not_installed_and_no_row_of_it_remains`: after the Owner's `pack.remove` the catalogue refuses each file with `pack.not_installed` and no row of the pack remains. One run is owed once `skills` is in the tree: its real `skills.save` and find, with `pack-skills` as a dev-dependency |
| 3 | an agent with the skills audits one page through `web.fetch`, `web.keep`, a note; every request on `web`'s receipts | NOT PASSED, G14, PACK:web | nothing: the agent reaches a skill only through `skills`, and `web` is not here |
| 4 | after a close, a reopen and a tick the kept page and the note read back unchanged; nothing of this pack ran | NOT PASSED, PACK:web | `after_a_close_a_reopen_and_a_tick_the_pin_and_files_are_the_same_and_nothing_of_this_pack_ran`: the same pin and files, no act of a pack in the ticks run |
| 5 | a member with no power reads neither page nor note; an erase removes them through their own packs; this pack holds no row | NOT PASSED, PACK:web | this pack holds no row: the scans of every stored row in the three tests above, the second after a removal |
| 6 | the losses: a search holds through `web.search`'s own hold; the query and address leave only through `web`; this pack reaches no effect | NOT PASSED, PACK:web | `the_declaration_has_no_body_reaches_no_effect_and_declares_its_files_only` (no effect, no request, no port, no risky ask) and the first test (no verb listed) |

Count: 1 passed, 5 not passed.

The four every pack owes (the guide, part 6): installed with no step by hand (the first test); close, reopen and
tick (the third); a second reader sees nothing of this pack's, because it keeps no row (the scans); an erase has
nothing of this pack's to reach, with no body (the same scans).

## Old lines
None: a search of the old crates for search optimisation, AI answers and store listings found no file.

## What stays after an erase
Nothing of this pack's: it has no row. The core's catalogue row keeps the declaration (names, paths, lengths and
hashes of the files; none of the owner's content) to explain its rows after a removal, as the core keeps it for
every pack.

## What is NOT done, and why
- No body or set-up verb hands the skill files to `skills.save`: the pack stays `BodyForm::None` until G14.
- Gate sentences 2 to 6 as far as they need `web` or `skills`: those packs have not landed. When they do, each is a
  door through the base host in one vault: the agent fetches, keeps and writes a note; `skills` finds the skills.
- The note's half of sentences 4 and 5 with `notes` alone (landed): not written. It would prove `notes`' own promises
  (a note read back, hidden from a member with no power, erased), not this pack's; this pack's side, that it holds
  no row, is proved. It joins the door of sentence 3 when `web` lands.
- No standing check of where the product ranks (a job, a saved query, a watch): not part of this pack.

## The names others lean on
None: no verb, no kind, no port. The files are listed in `src/lib.rs` (`FILES`).

## The numbers
On the builders' machine, shared, by `tools/crate_seconds.sh pack-search-visibility`:
`cargo check -p pack-search-visibility` after a one-line edit 0.18 s; the workspace's check after such an edit 0.32 s;
the tests 1.52 s (then 4 tests; now 5: the three doors run in 0.6 s); 196 lines of Rust in the crate, tests included.
`tools/test_change.py`: 1 member, 5 passed, 0 failed, 0 ignored; `check_test_names.py`: 5 new, 0 missing;
`check_order.py`: 0 faults; `lint_boundaries.py`: nothing of this pack; `check_budget.py`: ok.
