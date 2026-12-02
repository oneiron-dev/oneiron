# pack-owner-ops: notes of the first build

- Lines of Rust: 59 of code (`src/lib.rs`, `src/declaration.rs`), 408 of tests; the old code it stands for: 0 lines
  (the brief found none). Budget: 467 lines in all.
- `cargo check -p pack-owner-ops` after a one-line edit: 0.17 s; its tests: 1.7 s (on the builders' machine, shared).
- Gate: 1 sentence passed, 4 in part, 2 not passed (G14, G30); the table below.

## What it is
A pack of words and skills with no body (`BodyForm::None`): a declaration, `PACK.md` and five skill files. It
advises the Owner on delegation, authority and Grants, guard rails as risky and normal Settings, cash runway and
hiring, and gives nothing: no verb, kind, Setting, job, hook, port, heard kind, outside request, role preset or Grant
asked. Each skill says what to do, where to stop and ask, and names the core's verb through which the Owner acts
(`grant.give`, `grant.take_back`, `grant.show`, `setting.set`, `line.open`, `line.read`, `pack.list_verbs`; the
Setting `line.cap`). What a skill proposes is written as a note of the pack `notes` (`notes.note.put`; CHOICE OPS-1).
The skills (CHOICE OPS-2, the five topics of the brief's section 2): `owner-delegation`, `owner-authority`,
`owner-guard-rails`, `owner-cash-runway`, `owner-hiring`. Each is `skills/<name>/SKILL.md`, in the form the pack
`skills` publishes (frontmatter `name` and `description`; role `knowledge` by default; no version, so it is named by
its content hash). The declared files are in path order, the order the catalogue keeps.

## The gate (brief section 6), sentence by sentence
| # | sentence | result | test (in `tests/owner_ops/`) |
|---|---|---|---|
| 1 | installs with no body; files in the catalogue pinned by hash; no row, verb, power or arming | PASSED | `gate::the_pack_installs_with_no_body_its_files_pinned_by_hash_and_it_writes_no_row_declares_no_verb_asks_no_power_arms_nothing` |
| 2 | the skills are found by `skills`' find; gone after removal; notes made with them stay | PART: each file has the published form and the hash the catalogue pins (stand-in for `skills`); found and gone: NOT PASSED, G14 | `gate::each_skill_file_has_the_form_skills_publishes_and_the_hash_it_records_is_the_one_the_catalogue_pins` |
| 3 | an agent with the skills prepares one delegation as a note; the Grant exists only after the Owner gives it | NOT PASSED, G14 and G30 | none |
| 4 | the agent proposes to relax a risky Setting; refused for the agent and a member, made by the Owner | NOT PASSED, G14 and G30 (the mark the brief listed as MARK is built: `KeyDecl::risky()`) | none |
| 5 | after a close, a reopen and a tick the note and the Grant read back unchanged; nothing of the pack ran | PART: the pack's half; the note and the Grant: G14, G30 | `gate::after_a_close_a_reopen_and_a_tick_the_pack_reads_back_unchanged_and_nothing_of_it_ran` |
| 6 | a member with no power reads no note the agent wrote; an erase removes it; the pack holds no row that remains | PART: no row of the pack's remains, before or after its removal; the note: G14, G30 | `gate::this_pack_holds_no_row_that_remains_after_its_removal` |
| 7 | the losses: no skill removes an Owner or takes a Grant back; a runway is advice; a cap is Line's | PART: the declaration in force reaches nothing and no skill names a tool; an agent trying: G14, G30 | `gate::no_skill_of_this_pack_can_remove_an_owner_take_a_grant_back_or_move_money_it_only_proposes` |

Also proved: every verb a file of the pack names is a verb in force in a vault with the core alone
(`skill_words::every_core_verb_a_file_of_the_pack_names_is_a_verb_in_force`); no file holds a link or an address
(`src/tests.rs`).

The four every pack owes: installed with no step by hand (sentence 1); close, reopen and tick (sentence 5); a second
reader who must not see: the pack has no row, and its files are served by no door yet (G14), so there is nothing to
show or hide; an erase: the pack has no body and no row (sentence 6).

## The stand-in for `skills`
`skills` has not landed. `tests/owner_ops/skills_stand_in.rs` is a test pack named `skills` with one verb,
`skills.save`, whose input and output forms are those of `skills`' published names (`SaveArgs`, `Saved`, field order
as published). It reads `SKILL.md` by the rules that names file states (the `---` lines, one `key: value` a line, the
keys, a key named twice, the bounds, a bare value with a sign of complex YAML, an empty text, the ceilings of 1 MiB,
64 KiB and 4,096 lines) and refuses `skills.file_unreadable` or `skills.past_ceiling`. It does NOT read the list keys
(`allowed-tools`, `requires-*`) or the `call:` block: it refuses them by name, and no file of this pack names one. It
answers `InUse` for a person's save, as the names say for a fit file saved in an act a person started; it models no
fit step, origin or admit. What only the core's G14 can prove (a skill found by `skills.find`, gone after removal) has
no stand-in.

## Old lines
None. The brief's section 3: no old code names runway, hiring or delegation advice; nothing is carried or left.

## What stays after an erase or a removal
Nothing of this pack's: it writes no row. The core's catalogue row keeps the pinned declaration (with the files'
hashes and lengths, no words of a file) after a removal, as the core keeps every pack's.

## What is NOT done
- Sentences 2 (second half), 3, 4 and the note halves of 5, 6, 7: they need G14 (a file of one pack read by another;
  today no door serves a declared file, and the vault is handed the pins, not the bytes) and G30 (a pack brings its
  agent). No stand-in for the core.
- The interim path of `skills`' names (a pack's own set-up verb that hands the bytes to `skills.save`) needs a body and
  the power `skills.save`; this pack has no body by its brief, so it is not built. Until G14, a person saves a skill
  by hand with `skills.save`.

## Names others lean on
The pack `owner-ops`; its files `PACK.md` and `skills/<name>/SKILL.md` for the five skills above. No verb, kind, port
or form.
